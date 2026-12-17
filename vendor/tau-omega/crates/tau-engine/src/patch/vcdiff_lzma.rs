//! Pure-Rust VCDIFF / xdelta3 LZMA2 secondary compressor (`id = 2`, `xdelta3-lzma.h`).
//!
//! Decodes XZ-wrapped LZMA2 streams (`LZMA_CHECK_NONE` + `LZMA_SYNC_FLUSH`) across windows,
//! preserving the sliding dictionary and LZMA1 range/probability state across sections of the
//! same kind (`data`, `inst`, `addr`).

use super::PatchError;

const K_NUM_STATES: usize = 12;
const K_NUM_POS_BITS_MAX: usize = 4;
const K_NUM_POS_STATES_MAX: usize = 1 << K_NUM_POS_BITS_MAX;
const K_NUM_LEN_TO_POS_STATES: usize = 4;
const K_NUM_ALIGN_BITS: usize = 4;
const K_START_POS_MODEL_INDEX: usize = 4;
const K_END_POS_MODEL_INDEX: usize = 14;
const K_NUM_FULL_DISTANCES: usize = 1 << (K_END_POS_MODEL_INDEX >> 1);
const K_LEN_NUM_LOW_BITS: usize = 3;
const K_LEN_NUM_MID_BITS: usize = 3;
const K_LEN_NUM_HIGH_BITS: usize = 8;
const K_MATCH_MIN_LEN: usize = 2;
const K_INIT_PROB: u16 = 1024;
const K_BIT_MODEL_TOTAL: u32 = 2048;
const K_NUM_MOVE_BITS: u32 = 5;
const K_TOP_VALUE: u32 = 1 << 24;

struct RangeDecoder<'a> {
    data: &'a [u8],
    pos: usize,
    range: u32,
    code: u32,
}

impl<'a> RangeDecoder<'a> {
    fn new(data: &'a [u8]) -> Result<Self, PatchError> {
        if data.len() < 5 || data[0] != 0 {
            return Err(PatchError("LZMA1 invalid range coder init header".into()));
        }
        let code = u32::from_be_bytes([data[1], data[2], data[3], data[4]]);
        Ok(Self {
            data,
            pos: 5,
            range: 0xFFFF_FFFF,
            code,
        })
    }

    #[inline]
    fn normalize(&mut self) -> Result<(), PatchError> {
        if self.range < K_TOP_VALUE {
            let b = *self
                .data
                .get(self.pos)
                .ok_or_else(|| PatchError("LZMA1 unexpected end of compressed chunk".into()))?;
            self.pos += 1;
            self.range <<= 8;
            self.code = (self.code << 8) | u32::from(b);
        }
        Ok(())
    }

    #[inline]
    fn decode_bit(&mut self, prob: &mut u16) -> Result<u32, PatchError> {
        self.normalize()?;
        let p = u32::from(*prob);
        let bound = (self.range >> 11) * p;
        if self.code < bound {
            self.range = bound;
            *prob = (p + ((K_BIT_MODEL_TOTAL - p) >> K_NUM_MOVE_BITS)) as u16;
            Ok(0)
        } else {
            self.range -= bound;
            self.code -= bound;
            *prob = (p - (p >> K_NUM_MOVE_BITS)) as u16;
            Ok(1)
        }
    }

    #[inline]
    fn decode_direct_bits(&mut self, num_bits: usize) -> Result<u32, PatchError> {
        let mut res = 0u32;
        for _ in 0..num_bits {
            self.normalize()?;
            self.range >>= 1;
            self.code = self.code.wrapping_sub(self.range);
            let t = 0u32.wrapping_sub(self.code >> 31);
            self.code = self.code.wrapping_add(self.range & t);
            res = (res << 1) | t.wrapping_add(1);
        }
        Ok(res)
    }

    fn decode_bit_tree(
        &mut self,
        probs: &mut [u16],
        base: usize,
        num_bits: usize,
    ) -> Result<u32, PatchError> {
        let mut m = 1usize;
        for _ in 0..num_bits {
            let b = self.decode_bit(&mut probs[base + m])?;
            m = (m << 1) | (b as usize);
        }
        Ok((m - (1 << num_bits)) as u32)
    }

    fn decode_reverse_bit_tree(
        &mut self,
        probs: &mut [u16],
        base: usize,
        num_bits: usize,
    ) -> Result<u32, PatchError> {
        let mut m = 1usize;
        let mut symbol = 0u32;
        for i in 0..num_bits {
            let b = self.decode_bit(&mut probs[base + m])?;
            m = (m << 1) | (b as usize);
            symbol |= b << i;
        }
        Ok(symbol)
    }
}

struct LenDecoder {
    choice: u16,
    choice2: u16,
    low: Vec<u16>,
    mid: Vec<u16>,
    high: Vec<u16>,
}

impl LenDecoder {
    fn new() -> Self {
        Self {
            choice: K_INIT_PROB,
            choice2: K_INIT_PROB,
            low: vec![K_INIT_PROB; K_NUM_POS_STATES_MAX << K_LEN_NUM_LOW_BITS],
            mid: vec![K_INIT_PROB; K_NUM_POS_STATES_MAX << K_LEN_NUM_MID_BITS],
            high: vec![K_INIT_PROB; 1 << K_LEN_NUM_HIGH_BITS],
        }
    }

    fn reset(&mut self) {
        self.choice = K_INIT_PROB;
        self.choice2 = K_INIT_PROB;
        self.low.fill(K_INIT_PROB);
        self.mid.fill(K_INIT_PROB);
        self.high.fill(K_INIT_PROB);
    }

    fn decode(&mut self, rc: &mut RangeDecoder<'_>, pos_state: usize) -> Result<usize, PatchError> {
        if rc.decode_bit(&mut self.choice)? == 0 {
            let base = pos_state << K_LEN_NUM_LOW_BITS;
            return Ok(rc.decode_bit_tree(&mut self.low, base, K_LEN_NUM_LOW_BITS)? as usize);
        }
        if rc.decode_bit(&mut self.choice2)? == 0 {
            let base = pos_state << K_LEN_NUM_MID_BITS;
            return Ok(8 + rc.decode_bit_tree(&mut self.mid, base, K_LEN_NUM_MID_BITS)? as usize);
        }
        Ok(16 + rc.decode_bit_tree(&mut self.high, 0, K_LEN_NUM_HIGH_BITS)? as usize)
    }
}

struct Lzma1State {
    lc: usize,
    lp: usize,
    pb: usize,
    props_set: bool,
    state: usize,
    rep: [usize; 4],
    is_match: [u16; K_NUM_STATES << K_NUM_POS_BITS_MAX],
    is_rep: [u16; K_NUM_STATES],
    is_rep_g0: [u16; K_NUM_STATES],
    is_rep_g1: [u16; K_NUM_STATES],
    is_rep_g2: [u16; K_NUM_STATES],
    is_rep0_long: [u16; K_NUM_STATES << K_NUM_POS_BITS_MAX],
    pos_slot: [[u16; 1 << 6]; K_NUM_LEN_TO_POS_STATES],
    pos_decoders: [u16; 1 + K_NUM_FULL_DISTANCES - K_END_POS_MODEL_INDEX],
    pos_align: [u16; 1 << K_NUM_ALIGN_BITS],
    len_dec: LenDecoder,
    rep_len_dec: LenDecoder,
    lit_probs: Vec<u16>,
}

impl Lzma1State {
    fn new() -> Self {
        Self {
            lc: 3,
            lp: 0,
            pb: 2,
            props_set: false,
            state: 0,
            rep: [0; 4],
            is_match: [K_INIT_PROB; K_NUM_STATES << K_NUM_POS_BITS_MAX],
            is_rep: [K_INIT_PROB; K_NUM_STATES],
            is_rep_g0: [K_INIT_PROB; K_NUM_STATES],
            is_rep_g1: [K_INIT_PROB; K_NUM_STATES],
            is_rep_g2: [K_INIT_PROB; K_NUM_STATES],
            is_rep0_long: [K_INIT_PROB; K_NUM_STATES << K_NUM_POS_BITS_MAX],
            pos_slot: [[K_INIT_PROB; 1 << 6]; K_NUM_LEN_TO_POS_STATES],
            pos_decoders: [K_INIT_PROB; 1 + K_NUM_FULL_DISTANCES - K_END_POS_MODEL_INDEX],
            pos_align: [K_INIT_PROB; 1 << K_NUM_ALIGN_BITS],
            len_dec: LenDecoder::new(),
            rep_len_dec: LenDecoder::new(),
            lit_probs: vec![K_INIT_PROB; 0x300 << 3],
        }
    }

    fn set_props(&mut self, prop_byte: u8) -> Result<(), PatchError> {
        if prop_byte >= 225 {
            return Err(PatchError("LZMA2 invalid properties byte".into()));
        }
        let lc = (prop_byte % 9) as usize;
        let rem = prop_byte / 9;
        let lp = (rem % 5) as usize;
        let pb = (rem / 5) as usize;
        if lc + lp > 12 {
            return Err(PatchError("LZMA2 literal context exceeds max bits".into()));
        }
        self.lc = lc;
        self.lp = lp;
        self.pb = pb;
        self.props_set = true;
        self.lit_probs.resize(0x300usize << (lc + lp), K_INIT_PROB);
        Ok(())
    }

    fn reset_probs(&mut self) {
        self.state = 0;
        self.rep = [0; 4];
        self.is_match.fill(K_INIT_PROB);
        self.is_rep.fill(K_INIT_PROB);
        self.is_rep_g0.fill(K_INIT_PROB);
        self.is_rep_g1.fill(K_INIT_PROB);
        self.is_rep_g2.fill(K_INIT_PROB);
        self.is_rep0_long.fill(K_INIT_PROB);
        for slot in &mut self.pos_slot {
            slot.fill(K_INIT_PROB);
        }
        self.pos_decoders.fill(K_INIT_PROB);
        self.pos_align.fill(K_INIT_PROB);
        self.len_dec.reset();
        self.rep_len_dec.reset();
        self.lit_probs.fill(K_INIT_PROB);
    }

    fn decode_literal(
        &mut self,
        rc: &mut RangeDecoder<'_>,
        prev_byte: u8,
        total_pos: usize,
        match_byte: u8,
    ) -> Result<u8, PatchError> {
        let ctx = ((total_pos & ((1 << self.lp) - 1)) << self.lc)
            | ((prev_byte as usize) >> (8 - self.lc));
        let base = ctx * 0x300;
        let mut sym = 1usize;

        if self.state >= 7 {
            let mut m = match_byte as usize;
            let mut offset = 0x100usize;
            while sym < 0x100 {
                let match_bit = (m >> 7) & 1;
                m <<= 1;
                let bit =
                    rc.decode_bit(&mut self.lit_probs[base + offset + (match_bit << 8) + sym])?;
                sym = (sym << 1) | (bit as usize);
                if match_bit != (bit as usize) {
                    offset = 0;
                    break;
                }
            }
            let _ = offset;
        }
        while sym < 0x100 {
            let bit = rc.decode_bit(&mut self.lit_probs[base + sym])?;
            sym = (sym << 1) | (bit as usize);
        }
        Ok((sym - 0x100) as u8)
    }

    fn decode_distance(
        &mut self,
        rc: &mut RangeDecoder<'_>,
        len: usize,
    ) -> Result<usize, PatchError> {
        let len_state = (len - K_MATCH_MIN_LEN).min(K_NUM_LEN_TO_POS_STATES - 1);
        let pos_slot = rc.decode_bit_tree(&mut self.pos_slot[len_state], 0, 6)? as usize;
        if pos_slot < K_START_POS_MODEL_INDEX {
            return Ok(pos_slot);
        }
        let num_direct = (pos_slot >> 1) - 1;
        let mut dist = (2 | (pos_slot & 1)) << num_direct;
        if pos_slot < K_END_POS_MODEL_INDEX {
            let base = dist - pos_slot;
            dist += rc.decode_reverse_bit_tree(&mut self.pos_decoders, base, num_direct)? as usize;
        } else {
            dist += (rc.decode_direct_bits(num_direct - K_NUM_ALIGN_BITS)? as usize)
                << K_NUM_ALIGN_BITS;
            dist += rc.decode_reverse_bit_tree(&mut self.pos_align, 0, K_NUM_ALIGN_BITS)? as usize;
        }
        Ok(dist)
    }
}

/// Persistent XZ-wrapped LZMA2 stream state for one xdelta3 secondary section kind.
pub(crate) struct Lzma2Stream {
    header_parsed: bool,
    dict: Vec<u8>,
    dict_cap: usize,
    lzma: Lzma1State,
}

impl Default for Lzma2Stream {
    fn default() -> Self {
        Self::new()
    }
}

impl Lzma2Stream {
    pub(crate) fn new() -> Self {
        Self {
            header_parsed: false,
            dict: Vec::new(),
            dict_cap: 8 * 1024 * 1024,
            lzma: Lzma1State::new(),
        }
    }

    #[inline]
    fn last_byte(&self) -> u8 {
        self.dict.last().copied().unwrap_or(0)
    }

    #[inline]
    fn get_dist(&self, dist: usize) -> Result<u8, PatchError> {
        if dist >= self.dict.len() {
            return Err(PatchError(
                "LZMA2 match distance exceeds dictionary window".into(),
            ));
        }
        Ok(self.dict[self.dict.len() - 1 - dist])
    }

    #[inline]
    fn push_byte(&mut self, b: u8, out: &mut Vec<u8>) {
        self.dict.push(b);
        out.push(b);
    }

    fn trim_dict_if_needed(&mut self) {
        if self.dict.len() > self.dict_cap * 2 {
            let excess = self.dict.len() - self.dict_cap;
            self.dict.drain(..excess);
        }
    }

    pub(crate) fn decode_section(
        &mut self,
        compressed: &[u8],
        uncompressed_size: usize,
    ) -> Result<Vec<u8>, PatchError> {
        let mut pos = 0usize;
        if !self.header_parsed {
            // 12-byte XZ Stream Header: magic + flags + CRC32
            if compressed.len() < 14 || compressed[0..6] != [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00] {
                return Err(PatchError(
                    "invalid XZ stream header in xdelta3 LZMA section".into(),
                ));
            }
            pos = 12;
            // XZ Block Header: byte 0 encodes (block_header_size / 4) - 1
            let b0 = *compressed
                .get(pos)
                .ok_or_else(|| PatchError("truncated XZ block header".into()))?;
            if b0 == 0 {
                return Err(PatchError(
                    "unexpected XZ index where block header expected".into(),
                ));
            }
            let blk_hdr_len = ((b0 as usize) + 1) * 4;
            if pos + blk_hdr_len > compressed.len() {
                return Err(PatchError("truncated XZ block header payload".into()));
            }
            pos += blk_hdr_len;
            self.header_parsed = true;
        }

        let mut out = Vec::with_capacity(uncompressed_size);
        while out.len() < uncompressed_size {
            let ctrl = *compressed.get(pos).ok_or_else(|| {
                PatchError("LZMA2 unexpected end of section before uncompressed size".into())
            })?;
            pos += 1;

            if ctrl == 0x00 {
                return Err(PatchError("LZMA2 premature end-of-stream marker".into()));
            } else if ctrl == 0x01 || ctrl == 0x02 {
                if ctrl == 0x01 {
                    self.dict.clear();
                }
                if pos + 2 > compressed.len() {
                    return Err(PatchError(
                        "LZMA2 truncated uncompressed chunk header".into(),
                    ));
                }
                let len = (u16::from_be_bytes([compressed[pos], compressed[pos + 1]]) as usize) + 1;
                pos += 2;
                if pos + len > compressed.len() {
                    return Err(PatchError("LZMA2 truncated uncompressed payload".into()));
                }
                if out.len() + len > uncompressed_size {
                    return Err(PatchError(
                        "LZMA2 uncompressed chunk exceeds section size".into(),
                    ));
                }
                let slice = &compressed[pos..pos + len];
                self.dict.extend_from_slice(slice);
                out.extend_from_slice(slice);
                pos += len;
            } else if ctrl >= 0x80 {
                let reset_mode = (ctrl >> 5) & 0x03;
                if pos + 4 > compressed.len() {
                    return Err(PatchError("LZMA2 truncated compressed chunk header".into()));
                }
                let uncomp_len = ((((ctrl & 0x1F) as usize) << 16)
                    | (u16::from_be_bytes([compressed[pos], compressed[pos + 1]]) as usize))
                    + 1;
                let comp_len =
                    (u16::from_be_bytes([compressed[pos + 2], compressed[pos + 3]]) as usize) + 1;
                pos += 4;

                if out.len() + uncomp_len > uncompressed_size {
                    return Err(PatchError(
                        "LZMA2 chunk exceeds declared section size".into(),
                    ));
                }
                if reset_mode == 3 {
                    self.dict.clear();
                }
                if reset_mode >= 2 {
                    let prop = *compressed
                        .get(pos)
                        .ok_or_else(|| PatchError("LZMA2 missing properties byte".into()))?;
                    pos += 1;
                    self.lzma.set_props(prop)?;
                } else if !self.lzma.props_set {
                    return Err(PatchError("LZMA2 chunk before properties were set".into()));
                }
                if reset_mode >= 1 {
                    self.lzma.reset_probs();
                }

                if pos + comp_len > compressed.len() {
                    return Err(PatchError("LZMA2 compressed chunk extends past EOF".into()));
                }
                let chunk_bytes = &compressed[pos..pos + comp_len];
                pos += comp_len;

                self.decode_lzma1_chunk(chunk_bytes, uncomp_len, &mut out)?;
            } else {
                return Err(PatchError(format!(
                    "LZMA2 invalid control byte ({ctrl:#04x})"
                )));
            }
        }

        // Ignore optional trailing XZ end-of-stream padding/index only if exact flush wasn't last;
        // xdelta3 LZMA_SYNC_FLUSH normally consumes exact bytes.
        self.trim_dict_if_needed();
        Ok(out)
    }

    fn decode_lzma1_chunk(
        &mut self,
        chunk: &[u8],
        uncomp_len: usize,
        out: &mut Vec<u8>,
    ) -> Result<(), PatchError> {
        let mut rc = RangeDecoder::new(chunk)?;
        let pos_mask = (1usize << self.lzma.pb) - 1;
        let end_out = out.len() + uncomp_len;

        while out.len() < end_out {
            let total_pos = self.dict.len();
            let pos_state = total_pos & pos_mask;
            let match_idx = (self.lzma.state << K_NUM_POS_BITS_MAX) + pos_state;

            if rc.decode_bit(&mut self.lzma.is_match[match_idx])? == 0 {
                let prev = self.last_byte();
                let match_byte = if self.lzma.state >= 7 {
                    self.get_dist(self.lzma.rep[0])?
                } else {
                    0
                };
                let b = self
                    .lzma
                    .decode_literal(&mut rc, prev, total_pos, match_byte)?;
                self.lzma.state = if self.lzma.state < 4 {
                    0
                } else if self.lzma.state < 10 {
                    self.lzma.state - 3
                } else {
                    self.lzma.state - 6
                };
                self.push_byte(b, out);
                continue;
            }

            let len: usize;
            if rc.decode_bit(&mut self.lzma.is_rep[self.lzma.state])? == 1 {
                if rc.decode_bit(&mut self.lzma.is_rep_g0[self.lzma.state])? == 0 {
                    if rc.decode_bit(&mut self.lzma.is_rep0_long[match_idx])? == 0 {
                        let b = self.get_dist(self.lzma.rep[0])?;
                        self.lzma.state = if self.lzma.state < 7 { 9 } else { 11 };
                        self.push_byte(b, out);
                        continue;
                    }
                } else {
                    let dist = if rc.decode_bit(&mut self.lzma.is_rep_g1[self.lzma.state])? == 0 {
                        self.lzma.rep[1]
                    } else {
                        let d = if rc.decode_bit(&mut self.lzma.is_rep_g2[self.lzma.state])? == 0 {
                            self.lzma.rep[2]
                        } else {
                            let d3 = self.lzma.rep[3];
                            self.lzma.rep[3] = self.lzma.rep[2];
                            d3
                        };
                        self.lzma.rep[2] = self.lzma.rep[1];
                        d
                    };
                    self.lzma.rep[1] = self.lzma.rep[0];
                    self.lzma.rep[0] = dist;
                }
                len = self.lzma.rep_len_dec.decode(&mut rc, pos_state)? + K_MATCH_MIN_LEN;
                self.lzma.state = if self.lzma.state < 7 { 8 } else { 11 };
            } else {
                self.lzma.rep[3] = self.lzma.rep[2];
                self.lzma.rep[2] = self.lzma.rep[1];
                self.lzma.rep[1] = self.lzma.rep[0];
                len = self.lzma.len_dec.decode(&mut rc, pos_state)? + K_MATCH_MIN_LEN;
                let dist = self.lzma.decode_distance(&mut rc, len)?;
                if dist == 0xFFFF_FFFF {
                    return Err(PatchError(
                        "LZMA2 unexpected end marker inside chunk".into(),
                    ));
                }
                self.lzma.rep[0] = dist;
                self.lzma.state = if self.lzma.state < 7 { 7 } else { 10 };
            }

            if out.len() + len > end_out {
                return Err(PatchError(
                    "LZMA1 match overflows uncompressed chunk length".into(),
                ));
            }
            for _ in 0..len {
                let b = self.get_dist(self.lzma.rep[0])?;
                self.push_byte(b, out);
            }
        }

        rc.normalize()?;
        if rc.pos != chunk.len() {
            return Err(PatchError(
                "LZMA1 chunk size mismatch after range decoding".into(),
            ));
        }
        Ok(())
    }
}
