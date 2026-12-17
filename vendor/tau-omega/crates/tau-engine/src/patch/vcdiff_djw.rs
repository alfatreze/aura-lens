//! Pure-Rust VCDIFF / xdelta3 DJW secondary compressor (`id = 1`, David J. Wheeler).
//!
//! Bit-accurate port of `xdelta3-djw.h`: LSB-first byte bitstream, MSB-first integer &
//! Huffman prefix decoding, MTF-based code-length table with `skip_offset = 256` zero-skip
//! across groups, and configurable `groups` (1..=8) + `sector_size` (5..=160).

use super::PatchError;

const DJW_TOTAL_CODES: usize = 22;
const DJW_MAX_ABS_CLEN: usize = 20;

struct DjwBitReader<'a> {
    bytes: &'a [u8],
    pos: usize,
    cur_byte: u8,
    cur_mask: u16,
}

impl<'a> DjwBitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            cur_byte: 0,
            cur_mask: 0x100,
        }
    }

    #[inline]
    fn read_bit(&mut self) -> Result<u32, PatchError> {
        if self.cur_mask == 0x100 {
            self.cur_byte = *self
                .bytes
                .get(self.pos)
                .ok_or_else(|| PatchError("DJW unexpected end of bitstream".into()))?;
            self.pos += 1;
            self.cur_mask = 0x01;
        }
        let bit = u32::from((self.cur_byte & (self.cur_mask as u8)) != 0);
        self.cur_mask <<= 1;
        Ok(bit)
    }

    fn read_bits(&mut self, n: usize) -> Result<u32, PatchError> {
        let mut val = 0u32;
        for _ in 0..n {
            val = (val << 1) | self.read_bit()?;
        }
        Ok(val)
    }
}

struct CanonicalHuffman {
    first_code: [u32; DJW_MAX_ABS_CLEN + 1],
    first_index: [usize; DJW_MAX_ABS_CLEN + 1],
    count: [u32; DJW_MAX_ABS_CLEN + 1],
    inorder: Vec<u16>,
    min_len: usize,
    max_len: usize,
}

impl CanonicalHuffman {
    fn build(clen: &[u8], abs_max: usize) -> Result<Self, PatchError> {
        let mut nr = [0u32; DJW_MAX_ABS_CLEN + 1];
        let mut min_len = abs_max + 1;
        let mut max_len = 0usize;
        for &l in clen {
            let lu = l as usize;
            if lu > abs_max {
                return Err(PatchError("DJW Huffman code length exceeds maximum".into()));
            }
            nr[lu] += 1;
            if lu > 0 {
                if lu < min_len {
                    min_len = lu;
                }
                if lu > max_len {
                    max_len = lu;
                }
            }
        }
        if max_len == 0 {
            return Err(PatchError("DJW Huffman table is empty".into()));
        }

        let mut first_code = [0u32; DJW_MAX_ABS_CLEN + 1];
        let mut first_index = [0usize; DJW_MAX_ABS_CLEN + 1];
        let mut write_idx = [0usize; DJW_MAX_ABS_CLEN + 1];
        let mut code = 0u32;
        let mut idx = 0usize;
        for l in 1..=max_len {
            first_code[l] = code;
            first_index[l] = idx;
            write_idx[l] = idx;
            idx += nr[l] as usize;
            code = (code + nr[l]) << 1;
        }

        let mut inorder = vec![0u16; idx];
        for (sym, &l) in clen.iter().enumerate() {
            let lu = l as usize;
            if lu > 0 {
                let slot = write_idx[lu];
                write_idx[lu] += 1;
                inorder[slot] = sym as u16;
            }
        }

        Ok(Self {
            first_code,
            first_index,
            count: nr,
            inorder,
            min_len,
            max_len,
        })
    }

    fn decode(&self, bits: &mut DjwBitReader<'_>) -> Result<usize, PatchError> {
        let mut code = bits.read_bits(self.min_len)?;
        for len in self.min_len..=self.max_len {
            let cnt = self.count[len];
            if cnt > 0 && code >= self.first_code[len] {
                let offset = code - self.first_code[len];
                if offset < cnt {
                    return Ok(self.inorder[self.first_index[len] + offset as usize] as usize);
                }
            }
            if len < self.max_len {
                code = (code << 1) | bits.read_bit()?;
            }
        }
        Err(PatchError("DJW invalid Huffman symbol".into()))
    }
}

fn djw_decode_1_2(
    bits: &mut DjwBitReader<'_>,
    table: &CanonicalHuffman,
    elts: usize,
    mtfvals: &mut [u8],
    skip_offset: usize,
) -> Result<Vec<u8>, PatchError> {
    let mut values = vec![0u8; elts];
    let mut n = 0usize;
    let mut rep = 0usize;
    let mut mtf = 0usize;
    let mut s = 0u32;

    while n < elts {
        if skip_offset != 0 && n >= skip_offset && values[n - skip_offset] == 0 {
            values[n] = 0;
            n += 1;
            continue;
        }
        if rep != 0 {
            values[n] = mtfvals[0];
            n += 1;
            rep -= 1;
            continue;
        }
        if mtf != 0 {
            if mtf >= mtfvals.len() {
                return Err(PatchError("DJW MTF index out of bounds".into()));
            }
            let sym = mtfvals[mtf];
            mtfvals.copy_within(0..mtf, 1);
            mtfvals[0] = sym;
            values[n] = sym;
            n += 1;
            mtf = 0;
            continue;
        }
        let sym = table.decode(bits)?;
        if sym <= 1 {
            // RUN_0 (sym=0 -> 1<<s) or RUN_1 (sym=1 -> 2<<s)
            if s >= 24 {
                return Err(PatchError("DJW run-length overflow".into()));
            }
            rep = (sym + 1) << s;
            mtf = 0;
            s += 1;
        } else {
            mtf = sym - 1;
            s = 0;
        }
    }

    if rep != 0 {
        return Err(PatchError("DJW invalid trailing repeat count".into()));
    }
    Ok(values)
}

#[allow(clippy::needless_range_loop)]
pub(crate) fn decode_djw_section(
    compressed: &[u8],
    uncompressed_size: usize,
) -> Result<Vec<u8>, PatchError> {
    if uncompressed_size == 0 {
        return Ok(Vec::new());
    }
    let mut bits = DjwBitReader::new(compressed);

    let groups = (bits.read_bits(3)? as usize) + 1;
    let sector_size = if groups > 1 {
        ((bits.read_bits(5)? as usize) + 1) * 5
    } else {
        uncompressed_size
    };
    let sectors = 1 + (uncompressed_size - 1) / sector_size;

    // Step 1: Decode code-length-of-code-lengths table (size 22)
    let num_codes = (bits.read_bits(4)? as usize) + 7;
    if num_codes > DJW_TOTAL_CODES {
        return Err(PatchError("DJW num_codes out of bounds".into()));
    }
    let mut cl_clen = [0u8; DJW_TOTAL_CODES];
    for slot in cl_clen.iter_mut().take(num_codes) {
        *slot = bits.read_bits(4)? as u8;
    }
    let cl_huff = CanonicalHuffman::build(&cl_clen, 15)?;

    // Step 2: Decode per-group symbol code lengths (with skip_offset = 256)
    let mut cl_mtf: [u8; 21] = [
        0, 4, 5, 6, 7, 8, 9, 10, 3, 11, 2, 12, 13, 1, 14, 15, 16, 17, 18, 19, 20,
    ];
    let flat_clen = djw_decode_1_2(&mut bits, &cl_huff, groups * 256, &mut cl_mtf, 256)?;

    let mut group_tables = Vec::with_capacity(groups);
    for gp in 0..groups {
        group_tables.push(CanonicalHuffman::build(
            &flat_clen[gp * 256..(gp + 1) * 256],
            DJW_MAX_ABS_CLEN,
        )?);
    }

    // Step 3: Decode sector group selectors if groups > 1
    let sel_group = if groups > 1 {
        let mut sel_clen = vec![0u8; groups + 1];
        let mut sel_mtf = Vec::with_capacity(groups + 1);
        for gp in 0..=groups {
            sel_clen[gp] = bits.read_bits(3)? as u8;
            sel_mtf.push(gp as u8);
        }
        let sel_huff = CanonicalHuffman::build(&sel_clen, 7)?;
        djw_decode_1_2(&mut bits, &sel_huff, sectors, &mut sel_mtf, 0)?
    } else {
        Vec::new()
    };

    // Step 4: Decode payload symbols sector by sector
    let mut out = Vec::with_capacity(uncompressed_size);
    for c in 0..sectors {
        let gp = if groups > 1 {
            let g = sel_group[c] as usize;
            if g >= groups {
                return Err(PatchError("DJW sector selector out of range".into()));
            }
            g
        } else {
            0
        };
        let n = sector_size.min(uncompressed_size - out.len());
        let table = &group_tables[gp];
        for _ in 0..n {
            out.push(table.decode(&mut bits)? as u8);
        }
    }

    if bits.pos != compressed.len() {
        return Err(PatchError(
            "DJW section did not consume exact compressed input".into(),
        ));
    }
    Ok(out)
}
