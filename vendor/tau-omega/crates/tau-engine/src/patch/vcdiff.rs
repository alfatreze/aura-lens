//! Pure-Rust full RFC 3284 VCDIFF & xdelta3 decoder (`.xdelta`, `.delta`, `.vcdiff`).
//!
//! Implements:
//! - File header flags: `VCD_DECOMPRESS` (`id=1` DJW, `id=2` LZMA2, `id=16` FGK),
//!   `VCD_CODETABLE` (1536B planar delta-encoded custom code table), `VCD_APPHEADER`
//! - Window header flags: `VCD_SOURCE`, `VCD_TARGET`, `VCD_ADLER32` (exact xdelta3 placement
//!   after `addr_len` in 4 big-endian bytes, verified per-window)
//! - Persistent per-section secondary compressor streams across windows
//! - Full 256-entry default code table + paired instructions + `AddressCache` (`s_near=4, s_same=3`)

use super::vcdiff_djw::decode_djw_section;
use super::vcdiff_fgk::FgkStream;
use super::vcdiff_lzma::Lzma2Stream;
use super::{MAX_PATCH_OUTPUT_BYTES, PatchError};

const VCD_DECOMPRESS: u8 = 0x01;
const VCD_CODETABLE: u8 = 0x02;
const VCD_APPHEADER: u8 = 0x04;

const VCD_SOURCE: u8 = 0x01;
const VCD_TARGET: u8 = 0x02;
const VCD_ADLER32: u8 = 0x04;

const VCD_DATACOMP: u8 = 0x01;
const VCD_INSTCOMP: u8 = 0x02;
const VCD_ADDRCOMP: u8 = 0x04;

const VCD_DJW_ID: u8 = 1;
const VCD_LZMA_ID: u8 = 2;
const VCD_FGK_ID: u8 = 16;

const NOOP: u8 = 0;
const ADD: u8 = 1;
const RUN: u8 = 2;
const COPY: u8 = 3;

#[derive(Clone, Copy)]
struct HalfInst {
    op: u8,
    size: u8,
    mode: u8,
}

#[derive(Clone, Copy)]
struct CodeEntry {
    inst1: HalfInst,
    inst2: HalfInst,
}

#[derive(Clone)]
struct CodeTable {
    s_near: usize,
    s_same: usize,
    entries: Vec<CodeEntry>, // len 256
}

impl CodeTable {
    #[allow(clippy::needless_range_loop)]
    fn default_rfc3284() -> Self {
        let empty = HalfInst {
            op: NOOP,
            size: 0,
            mode: 0,
        };
        let mut entries = vec![
            CodeEntry {
                inst1: empty,
                inst2: empty,
            };
            256
        ];

        // 0: RUN size=0
        entries[0].inst1 = HalfInst {
            op: RUN,
            size: 0,
            mode: 0,
        };

        // 1..=18: ADD size 0..=17
        for i in 1..=18 {
            entries[i].inst1 = HalfInst {
                op: ADD,
                size: (i - 1) as u8,
                mode: 0,
            };
        }

        // 19..=162: COPY sizes [0, 4..=18] for modes 0..=8
        let mut idx = 19usize;
        for mode in 0..=8u8 {
            entries[idx].inst1 = HalfInst {
                op: COPY,
                size: 0,
                mode,
            };
            idx += 1;
            for size in 4..=18u8 {
                entries[idx].inst1 = HalfInst {
                    op: COPY,
                    size,
                    mode,
                };
                idx += 1;
            }
        }

        // 163..=234: ADD(1..=4) + COPY(4..=6, mode 0..=5)
        for mode in 0..=5u8 {
            for add_sz in 1..=4u8 {
                for copy_sz in 4..=6u8 {
                    entries[idx] = CodeEntry {
                        inst1: HalfInst {
                            op: ADD,
                            size: add_sz,
                            mode: 0,
                        },
                        inst2: HalfInst {
                            op: COPY,
                            size: copy_sz,
                            mode,
                        },
                    };
                    idx += 1;
                }
            }
        }

        // 235..=246: ADD(1..=4) + COPY(4, mode 6..=8)
        for mode in 6..=8u8 {
            for add_sz in 1..=4u8 {
                entries[idx] = CodeEntry {
                    inst1: HalfInst {
                        op: ADD,
                        size: add_sz,
                        mode: 0,
                    },
                    inst2: HalfInst {
                        op: COPY,
                        size: 4,
                        mode,
                    },
                };
                idx += 1;
            }
        }

        // 247..=255: COPY(4, mode 0..=8) + ADD(1)
        for mode in 0..=8u8 {
            entries[idx] = CodeEntry {
                inst1: HalfInst {
                    op: COPY,
                    size: 4,
                    mode,
                },
                inst2: HalfInst {
                    op: ADD,
                    size: 1,
                    mode: 0,
                },
            };
            idx += 1;
        }

        Self {
            s_near: 4,
            s_same: 3,
            entries,
        }
    }

    fn serialize_planar_1536(&self) -> Vec<u8> {
        let mut buf = vec![0u8; 1536];
        for (i, e) in self.entries.iter().enumerate() {
            buf[i] = e.inst1.op;
            buf[256 + i] = e.inst2.op;
            buf[512 + i] = e.inst1.size;
            buf[768 + i] = e.inst2.size;
            buf[1024 + i] = e.inst1.mode;
            buf[1280 + i] = e.inst2.mode;
        }
        buf
    }

    fn from_planar_1536(s_near: usize, s_same: usize, raw: &[u8]) -> Result<Self, PatchError> {
        if raw.len() != 1536 {
            return Err(PatchError(
                "VCDIFF custom code table did not decode to 1536 bytes".into(),
            ));
        }
        let max_mode = 2 + s_near + s_same;
        let mut entries = Vec::with_capacity(256);
        for i in 0..256 {
            let op1 = raw[i];
            let op2 = raw[256 + i];
            let size1 = raw[512 + i];
            let size2 = raw[768 + i];
            let mode1 = raw[1024 + i];
            let mode2 = raw[1280 + i];
            if op1 > COPY || op2 > COPY {
                return Err(PatchError(
                    "VCDIFF custom code table contains invalid instruction".into(),
                ));
            }
            if op1 == COPY && (mode1 as usize) >= max_mode {
                return Err(PatchError(
                    "VCDIFF custom code table mode1 out of range".into(),
                ));
            }
            if op2 == COPY && (mode2 as usize) >= max_mode {
                return Err(PatchError(
                    "VCDIFF custom code table mode2 out of range".into(),
                ));
            }
            entries.push(CodeEntry {
                inst1: HalfInst {
                    op: op1,
                    size: size1,
                    mode: mode1,
                },
                inst2: HalfInst {
                    op: op2,
                    size: size2,
                    mode: mode2,
                },
            });
        }
        Ok(Self {
            s_near,
            s_same,
            entries,
        })
    }
}

struct AddressCache {
    s_near: usize,
    s_same: usize,
    near: Vec<usize>,
    next_slot: usize,
    same: Vec<usize>,
}

impl AddressCache {
    fn new(s_near: usize, s_same: usize) -> Self {
        Self {
            s_near,
            s_same,
            near: vec![0; s_near],
            next_slot: 0,
            same: vec![0; s_same * 256],
        }
    }

    fn reset(&mut self) {
        self.near.fill(0);
        self.next_slot = 0;
        self.same.fill(0);
    }

    fn update(&mut self, addr: usize) {
        if self.s_near > 0 {
            self.near[self.next_slot] = addr;
            self.next_slot = (self.next_slot + 1) % self.s_near;
        }
        if self.s_same > 0 {
            self.same[addr % (self.s_same * 256)] = addr;
        }
    }

    fn decode(
        &mut self,
        addr_sect: &[u8],
        addr_pos: &mut usize,
        here: usize,
        mode: u8,
    ) -> Result<usize, PatchError> {
        let m = mode as usize;
        let addr = if m == 0 {
            read_be_varint_usize(addr_sect, addr_pos)?
        } else if m == 1 {
            let delta = read_be_varint_usize(addr_sect, addr_pos)?;
            here.checked_sub(delta)
                .ok_or_else(|| PatchError("VCDIFF VCD_HERE address underflow".into()))?
        } else if m < 2 + self.s_near {
            let delta = read_be_varint_usize(addr_sect, addr_pos)?;
            self.near[m - 2]
                .checked_add(delta)
                .ok_or_else(|| PatchError("VCDIFF NEAR address overflow".into()))?
        } else if m < 2 + self.s_near + self.s_same {
            let idx = *addr_sect
                .get(*addr_pos)
                .ok_or_else(|| PatchError("VCDIFF SAME address out of bounds".into()))?
                as usize;
            *addr_pos += 1;
            self.same[(m - 2 - self.s_near) * 256 + idx]
        } else {
            return Err(PatchError(format!(
                "VCDIFF invalid copy address mode ({m})"
            )));
        };

        if addr >= here {
            return Err(PatchError("VCDIFF decoded COPY address >= here".into()));
        }
        self.update(addr);
        Ok(addr)
    }
}

#[derive(Default)]
struct SecondarySet {
    secondary_id: Option<u8>,
    lzma_data: Option<Lzma2Stream>,
    lzma_inst: Option<Lzma2Stream>,
    lzma_addr: Option<Lzma2Stream>,
    fgk_data: Option<FgkStream>,
    fgk_inst: Option<FgkStream>,
    fgk_addr: Option<FgkStream>,
}

enum SectionKind {
    Data,
    Inst,
    Addr,
}

impl SecondarySet {
    fn new(secondary_id: Option<u8>) -> Result<Self, PatchError> {
        if let Some(id) = secondary_id
            && !matches!(id, VCD_DJW_ID | VCD_LZMA_ID | VCD_FGK_ID)
        {
            return Err(PatchError(format!(
                "unsupported VCDIFF secondary compressor id ({id})"
            )));
        }
        Ok(Self {
            secondary_id,
            lzma_data: (secondary_id == Some(VCD_LZMA_ID)).then(Lzma2Stream::new),
            lzma_inst: (secondary_id == Some(VCD_LZMA_ID)).then(Lzma2Stream::new),
            lzma_addr: (secondary_id == Some(VCD_LZMA_ID)).then(Lzma2Stream::new),
            fgk_data: (secondary_id == Some(VCD_FGK_ID)).then(FgkStream::new),
            fgk_inst: (secondary_id == Some(VCD_FGK_ID)).then(FgkStream::new),
            fgk_addr: (secondary_id == Some(VCD_FGK_ID)).then(FgkStream::new),
        })
    }

    fn decompress(&mut self, kind: SectionKind, raw: &[u8]) -> Result<Vec<u8>, PatchError> {
        let Some(id) = self.secondary_id else {
            return Err(PatchError(
                "VCDIFF section compression flag set without VCD_DECOMPRESS header".into(),
            ));
        };
        let mut pos = 0usize;
        let out_size = read_be_varint_usize(raw, &mut pos)?;
        if out_size == 0 || out_size > MAX_PATCH_OUTPUT_BYTES {
            return Err(PatchError(
                "VCDIFF invalid secondary uncompressed size".into(),
            ));
        }
        let compressed = &raw[pos..];
        match id {
            VCD_DJW_ID => decode_djw_section(compressed, out_size),
            VCD_LZMA_ID => {
                let stream = match kind {
                    SectionKind::Data => self.lzma_data.as_mut().unwrap(),
                    SectionKind::Inst => self.lzma_inst.as_mut().unwrap(),
                    SectionKind::Addr => self.lzma_addr.as_mut().unwrap(),
                };
                stream.decode_section(compressed, out_size)
            }
            VCD_FGK_ID => {
                let stream = match kind {
                    SectionKind::Data => self.fgk_data.as_mut().unwrap(),
                    SectionKind::Inst => self.fgk_inst.as_mut().unwrap(),
                    SectionKind::Addr => self.fgk_addr.as_mut().unwrap(),
                };
                stream.decode_section(compressed, out_size)
            }
            other => Err(PatchError(format!(
                "unsupported VCDIFF secondary compressor id ({other})"
            ))),
        }
    }
}

pub(crate) fn adler32(bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for chunk in bytes.chunks(5552) {
        for &b in chunk {
            s1 += u32::from(b);
            s2 += s1;
        }
        s1 %= MOD_ADLER;
        s2 %= MOD_ADLER;
    }
    (s2 << 16) | s1
}

fn read_be_varint(bytes: &[u8], pos: &mut usize) -> Result<u64, PatchError> {
    let mut val = 0u64;
    let mut count = 0usize;
    loop {
        let b = *bytes
            .get(*pos)
            .ok_or_else(|| PatchError("VCDIFF unexpected end of varint".into()))?;
        *pos += 1;
        count += 1;
        if count > 10 || (val >> 57) != 0 {
            return Err(PatchError("VCDIFF varint overflow".into()));
        }
        val = (val << 7) | u64::from(b & 0x7F);
        if (b & 0x80) == 0 {
            return Ok(val);
        }
    }
}

fn read_be_varint_usize(bytes: &[u8], pos: &mut usize) -> Result<usize, PatchError> {
    let v = read_be_varint(bytes, pos)?;
    usize::try_from(v).map_err(|_| PatchError("VCDIFF size exceeds platform limit".into()))
}

struct FileHeader {
    secondary_id: Option<u8>,
    code_table: CodeTable,
    pos: usize,
}

fn parse_file_header(patch: &[u8]) -> Result<FileHeader, PatchError> {
    if patch.len() < 5 || patch[0..4] != [0xD6, 0xC3, 0xC4, 0x00] {
        return Err(PatchError(
            "not a valid xdelta3/VCDIFF patch (invalid magic bytes)".into(),
        ));
    }
    let hdr_ind = patch[4];
    if (hdr_ind & !0x07) != 0 {
        return Err(PatchError("VCDIFF invalid Hdr_Indicator bits".into()));
    }
    let mut pos = 5usize;

    let secondary_id = if (hdr_ind & VCD_DECOMPRESS) != 0 {
        let id = *patch
            .get(pos)
            .ok_or_else(|| PatchError("VCDIFF missing secondary compressor ID".into()))?;
        pos += 1;
        if !matches!(id, VCD_DJW_ID | VCD_LZMA_ID | VCD_FGK_ID) {
            return Err(PatchError(format!(
                "unsupported VCDIFF secondary compressor id ({id})"
            )));
        }
        Some(id)
    } else {
        None
    };

    let mut code_table = CodeTable::default_rfc3284();
    if (hdr_ind & VCD_CODETABLE) != 0 {
        let tbl_len = read_be_varint_usize(patch, &mut pos)?;
        if tbl_len > 0 {
            if tbl_len < 3 || pos + tbl_len > patch.len() {
                return Err(PatchError("VCDIFF invalid custom code table block".into()));
            }
            let s_near = patch[pos] as usize;
            let s_same = patch[pos + 1] as usize;
            let delta_slice = &patch[pos + 2..pos + tbl_len];
            pos += tbl_len;

            let default_tbl = CodeTable::default_rfc3284();
            let default_src = default_tbl.serialize_planar_1536();
            let mut dpos = 0usize;
            let mut sec = SecondarySet::new(secondary_id)?;
            let mut decoded = Vec::with_capacity(1536);
            let mut cache = AddressCache::new(default_tbl.s_near, default_tbl.s_same);
            decode_window_delta(
                delta_slice,
                &mut dpos,
                Some(&default_src),
                1536,
                0,
                secondary_id.is_some(),
                false,
                &default_tbl,
                &mut cache,
                &mut sec,
                &mut decoded,
            )?;
            if dpos != delta_slice.len() {
                return Err(PatchError("VCDIFF custom code table trailing bytes".into()));
            }
            code_table = CodeTable::from_planar_1536(s_near, s_same, &decoded)?;
        }
    }

    if (hdr_ind & VCD_APPHEADER) != 0 {
        let app_len = read_be_varint_usize(patch, &mut pos)?;
        if pos + app_len > patch.len() {
            return Err(PatchError("VCDIFF truncated application header".into()));
        }
        pos += app_len;
    }

    Ok(FileHeader {
        secondary_id,
        code_table,
        pos,
    })
}

#[allow(clippy::too_many_arguments)]
fn decode_window_delta(
    bytes: &[u8],
    pos: &mut usize,
    source_seg: Option<&[u8]>,
    source_len: usize,
    source_pos: usize,
    allow_secondary: bool,
    has_adler32: bool,
    table: &CodeTable,
    cache: &mut AddressCache,
    sec: &mut SecondarySet,
    target_out: &mut Vec<u8>,
) -> Result<(), PatchError> {
    let delta_len = read_be_varint_usize(bytes, pos)?;
    let delta_start = *pos;
    let delta_end = delta_start
        .checked_add(delta_len)
        .ok_or_else(|| PatchError("VCDIFF delta_len overflow".into()))?;
    if delta_end > bytes.len() {
        return Err(PatchError("VCDIFF window delta extends past EOF".into()));
    }

    let tgt_win_len = read_be_varint_usize(bytes, pos)?;
    if target_out.len().saturating_add(tgt_win_len) > MAX_PATCH_OUTPUT_BYTES {
        return Err(PatchError(
            "VCDIFF output exceeds max allowed ROM size".into(),
        ));
    }

    let delta_ind = *bytes
        .get(*pos)
        .ok_or_else(|| PatchError("VCDIFF missing delta indicator".into()))?;
    *pos += 1;
    if (delta_ind & !0x07) != 0 {
        return Err(PatchError("VCDIFF invalid Delta_Indicator bits".into()));
    }
    if delta_ind != 0 && !allow_secondary {
        return Err(PatchError(
            "VCDIFF compressed section without VCD_DECOMPRESS in file header".into(),
        ));
    }

    let data_len = read_be_varint_usize(bytes, pos)?;
    let inst_len = read_be_varint_usize(bytes, pos)?;
    let addr_len = read_be_varint_usize(bytes, pos)?;

    let expected_adler = if has_adler32 {
        if *pos + 4 > delta_end {
            return Err(PatchError("VCDIFF truncated Adler-32 checksum".into()));
        }
        let val = u32::from_be_bytes(bytes[*pos..*pos + 4].try_into().unwrap());
        *pos += 4;
        Some(val)
    } else {
        None
    };

    let sects_total = data_len
        .checked_add(inst_len)
        .and_then(|s| s.checked_add(addr_len))
        .ok_or_else(|| PatchError("VCDIFF section lengths overflow".into()))?;
    if *pos + sects_total != delta_end {
        return Err(PatchError(
            "VCDIFF window header + section lengths do not match delta_len".into(),
        ));
    }

    let raw_data = &bytes[*pos..*pos + data_len];
    *pos += data_len;
    let raw_inst = &bytes[*pos..*pos + inst_len];
    *pos += inst_len;
    let raw_addr = &bytes[*pos..*pos + addr_len];
    *pos += addr_len;

    let data_buf;
    let data_sect: &[u8] = if (delta_ind & VCD_DATACOMP) != 0 {
        data_buf = sec.decompress(SectionKind::Data, raw_data)?;
        &data_buf
    } else {
        raw_data
    };

    let inst_buf;
    let inst_sect: &[u8] = if (delta_ind & VCD_INSTCOMP) != 0 {
        inst_buf = sec.decompress(SectionKind::Inst, raw_inst)?;
        &inst_buf
    } else {
        raw_inst
    };

    let addr_buf;
    let addr_sect: &[u8] = if (delta_ind & VCD_ADDRCOMP) != 0 {
        addr_buf = sec.decompress(SectionKind::Addr, raw_addr)?;
        &addr_buf
    } else {
        raw_addr
    };

    cache.reset();
    let win_start = target_out.len();
    let win_end = win_start + tgt_win_len;
    let mut data_pos = 0usize;
    let mut inst_pos = 0usize;
    let mut addr_pos = 0usize;

    while inst_pos < inst_sect.len() {
        let opcode = inst_sect[inst_pos] as usize;
        inst_pos += 1;
        let entry = table.entries[opcode];

        for half in [entry.inst1, entry.inst2] {
            if half.op == NOOP {
                continue;
            }
            let size = if half.size == 0 {
                read_be_varint_usize(inst_sect, &mut inst_pos)?
            } else {
                half.size as usize
            };
            let written_in_win = target_out.len() - win_start;
            if written_in_win + size > tgt_win_len {
                return Err(PatchError(
                    "VCDIFF instruction writes past target window end".into(),
                ));
            }

            match half.op {
                ADD => {
                    if data_pos + size > data_sect.len() {
                        return Err(PatchError("VCDIFF ADD reads past data section".into()));
                    }
                    target_out.extend_from_slice(&data_sect[data_pos..data_pos + size]);
                    data_pos += size;
                }
                RUN => {
                    if data_pos >= data_sect.len() {
                        return Err(PatchError("VCDIFF RUN reads past data section".into()));
                    }
                    let val = data_sect[data_pos];
                    data_pos += 1;
                    target_out.resize(target_out.len() + size, val);
                }
                COPY => {
                    let here = source_len + written_in_win;
                    let addr = cache.decode(addr_sect, &mut addr_pos, here, half.mode)?;
                    if addr < source_len {
                        let seg = source_seg.ok_or_else(|| {
                            PatchError("VCDIFF source COPY without source segment".into())
                        })?;
                        if addr + size > source_len {
                            return Err(PatchError(
                                "VCDIFF COPY cannot cross source segment boundary".into(),
                            ));
                        }
                        let src_abs = source_pos + addr;
                        target_out.extend_from_slice(&seg[src_abs..src_abs + size]);
                    } else {
                        let win_off = addr - source_len;
                        // Intra-window COPY may overlap `here` (RLE/repeat): must copy byte-by-byte forward.
                        for step in 0..size {
                            let b = target_out[win_start + win_off + step];
                            target_out.push(b);
                        }
                    }
                }
                _ => return Err(PatchError("VCDIFF invalid opcode operation".into())),
            }
        }
    }

    if target_out.len() != win_end {
        return Err(PatchError(
            "VCDIFF window ended with incomplete target bytes".into(),
        ));
    }
    if let Some(expected) = expected_adler {
        let actual = adler32(&target_out[win_start..win_end]);
        if actual != expected {
            return Err(PatchError(format!(
                "VCDIFF window Adler-32 checksum mismatch (expected {expected:#010x}, got {actual:#010x})"
            )));
        }
    }
    Ok(())
}

pub(crate) fn preview_vcdiff(base: &[u8], patch: &[u8]) -> Result<usize, PatchError> {
    let hdr = parse_file_header(patch)?;
    let mut pos = hdr.pos;
    let mut total_target_len = 0usize;

    while pos < patch.len() {
        let win_ind = patch[pos];
        pos += 1;
        if (win_ind & !0x07) != 0 {
            return Err(PatchError("VCDIFF invalid Win_Indicator bits".into()));
        }
        if (win_ind & (VCD_SOURCE | VCD_TARGET)) == (VCD_SOURCE | VCD_TARGET) {
            return Err(PatchError(
                "VCDIFF window cannot specify both VCD_SOURCE and VCD_TARGET".into(),
            ));
        }

        if (win_ind & (VCD_SOURCE | VCD_TARGET)) != 0 {
            let src_len = read_be_varint_usize(patch, &mut pos)?;
            let src_pos = read_be_varint_usize(patch, &mut pos)?;
            if (win_ind & VCD_SOURCE) != 0
                && src_pos
                    .checked_add(src_len)
                    .is_none_or(|end| end > base.len())
            {
                return Err(PatchError(
                    "VCDIFF window expects a larger base ROM (source segment out of bounds)".into(),
                ));
            }
            if (win_ind & VCD_TARGET) != 0
                && src_pos
                    .checked_add(src_len)
                    .is_none_or(|end| end > total_target_len)
            {
                return Err(PatchError(
                    "VCDIFF VCD_TARGET segment references undecoded target bytes".into(),
                ));
            }
        }

        let delta_len = read_be_varint_usize(patch, &mut pos)?;
        let delta_end = pos
            .checked_add(delta_len)
            .ok_or_else(|| PatchError("VCDIFF delta_len overflow".into()))?;
        if delta_end > patch.len() {
            return Err(PatchError("VCDIFF window extends past EOF".into()));
        }
        let tgt_win_len = read_be_varint_usize(patch, &mut pos)?;
        let delta_ind = *patch
            .get(pos)
            .ok_or_else(|| PatchError("VCDIFF truncated window header".into()))?;
        pos += 1;
        if (delta_ind & !0x07) != 0 || (delta_ind != 0 && hdr.secondary_id.is_none()) {
            return Err(PatchError(
                "VCDIFF invalid delta compression indicator".into(),
            ));
        }
        let data_len = read_be_varint_usize(patch, &mut pos)?;
        let inst_len = read_be_varint_usize(patch, &mut pos)?;
        let addr_len = read_be_varint_usize(patch, &mut pos)?;
        let extra_adler = if (win_ind & VCD_ADLER32) != 0 { 4 } else { 0 };
        if pos + extra_adler + data_len + inst_len + addr_len != delta_end {
            return Err(PatchError("VCDIFF window section layout mismatch".into()));
        }

        total_target_len = total_target_len
            .checked_add(tgt_win_len)
            .ok_or_else(|| PatchError("VCDIFF total output size overflow".into()))?;
        if total_target_len > MAX_PATCH_OUTPUT_BYTES {
            return Err(PatchError(
                "VCDIFF output exceeds max allowed ROM size".into(),
            ));
        }
        pos = delta_end;
    }

    Ok(total_target_len)
}

/// Applies an xdelta3 / RFC 3284 VCDIFF patch (`.xdelta`, `.delta`, `.vcdiff`) non-destructively,
/// including `VCD_ADLER32`, `VCD_SOURCE`/`VCD_TARGET`, `VCD_CODETABLE`, and DJW/LZMA2/FGK streams.
pub fn apply_xdelta(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let hdr = parse_file_header(patch)?;
    let mut pos = hdr.pos;
    let mut sec = SecondarySet::new(hdr.secondary_id)?;
    let mut cache = AddressCache::new(hdr.code_table.s_near, hdr.code_table.s_same);
    let mut target_out = Vec::new();

    while pos < patch.len() {
        let win_ind = patch[pos];
        pos += 1;
        if (win_ind & !0x07) != 0 {
            return Err(PatchError("VCDIFF invalid Win_Indicator bits".into()));
        }
        let is_src = (win_ind & VCD_SOURCE) != 0;
        let is_tgt = (win_ind & VCD_TARGET) != 0;
        if is_src && is_tgt {
            return Err(PatchError(
                "VCDIFF window cannot set both VCD_SOURCE and VCD_TARGET".into(),
            ));
        }

        let (src_len, src_pos) = if is_src || is_tgt {
            (
                read_be_varint_usize(patch, &mut pos)?,
                read_be_varint_usize(patch, &mut pos)?,
            )
        } else {
            (0usize, 0usize)
        };

        let tgt_copy_snapshot: Vec<u8>;
        let source_slice: Option<&[u8]> = if is_src {
            if src_pos.checked_add(src_len).is_none_or(|e| e > base.len()) {
                return Err(PatchError(
                    "VCDIFF source window out of base ROM bounds".into(),
                ));
            }
            Some(base)
        } else if is_tgt {
            if src_pos
                .checked_add(src_len)
                .is_none_or(|e| e > target_out.len())
            {
                return Err(PatchError(
                    "VCDIFF target segment out of bounds of decoded target".into(),
                ));
            }
            tgt_copy_snapshot = target_out[src_pos..src_pos + src_len].to_vec();
            Some(tgt_copy_snapshot.as_slice())
        } else {
            None
        };

        let effective_src_pos = if is_tgt { 0 } else { src_pos };
        decode_window_delta(
            patch,
            &mut pos,
            source_slice,
            src_len,
            effective_src_pos,
            hdr.secondary_id.is_some(),
            (win_ind & VCD_ADLER32) != 0,
            &hdr.code_table,
            &mut cache,
            &mut sec,
            &mut target_out,
        )?;
    }

    Ok(target_out)
}
