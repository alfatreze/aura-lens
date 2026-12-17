//! APS (`APS10` N64 + `APS1` GBA) and RUP (`NINJA2`) ROM patch decoders.

use super::{MAX_PATCH_OUTPUT_BYTES, PatchError};

pub(crate) fn crc16_ccitt_false(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in bytes {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Pure-Rust RFC 1321 MD5 digest (zero dependencies, WASM-portable).
pub(crate) fn md5_digest(input: &[u8]) -> [u8; 16] {
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = input.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in padded.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

fn parse_aps_n64_header(
    base: &[u8],
    patch: &[u8],
    verify_base: bool,
) -> Result<(usize, usize), PatchError> {
    if patch.len() < 61 || !patch.starts_with(b"APS10") {
        return Err(PatchError("not a valid APS10 (N64) patch".into()));
    }
    let header_type = patch[5];
    let size_off = match header_type {
        0x00 => 57usize,
        0x01 => {
            if patch.len() < 78 {
                return Err(PatchError("truncated APS N64 header".into()));
            }
            if verify_base {
                let expected_fmt = patch[57];
                let cart_id = &patch[58..61];
                let expected_crc = &patch[61..69];
                if base.len() < 0x40 {
                    return Err(PatchError(
                        "base ROM too small for APS N64 header check".into(),
                    ));
                }
                let actual_fmt = if base[0..4] == [0x80, 0x37, 0x12, 0x40] {
                    1u8 // .z64 big-endian
                } else {
                    0u8 // .v64 byte-swapped
                };
                if (expected_fmt == 0 || expected_fmt == 1) && actual_fmt != expected_fmt {
                    return Err(PatchError(
                        "APS patch expects a different N64 byte order (.z64 vs .v64)".into(),
                    ));
                }
                if &base[0x3C..0x3F] != cart_id || &base[0x10..0x18] != expected_crc {
                    return Err(PatchError(
                        "selected base ROM does not match APS N64 cartridge ID or boot CRC".into(),
                    ));
                }
            }
            74usize
        }
        other => {
            return Err(PatchError(format!(
                "unsupported APS10 header type ({other})"
            )));
        }
    };

    let output_size =
        u32::from_le_bytes(patch[size_off..size_off + 4].try_into().unwrap()) as usize;
    if output_size > MAX_PATCH_OUTPUT_BYTES {
        return Err(PatchError(
            "APS N64 output size exceeds max allowed limit".into(),
        ));
    }
    Ok((size_off + 4, output_size))
}

fn run_aps_n64(
    base: &[u8],
    patch: &[u8],
    mut out: Option<&mut Vec<u8>>,
) -> Result<usize, PatchError> {
    let (mut pos, output_size) = parse_aps_n64_header(base, patch, out.is_some())?;
    let mut final_len = output_size.max(base.len());
    if let Some(buf) = out.as_deref_mut() {
        buf.resize(output_size, 0);
        final_len = buf.len();
    }

    while pos < patch.len() {
        if pos + 5 > patch.len() {
            return Err(PatchError("truncated APS N64 record header".into()));
        }
        let offset = u32::from_le_bytes(patch[pos..pos + 4].try_into().unwrap()) as usize;
        let len = patch[pos + 4] as usize;
        pos += 5;

        if len == 0 {
            if pos + 2 > patch.len() {
                return Err(PatchError("truncated APS N64 RLE record".into()));
            }
            let val = patch[pos];
            let count = patch[pos + 1] as usize;
            pos += 2;
            let end = offset
                .checked_add(count)
                .ok_or_else(|| PatchError("APS N64 RLE offset overflow".into()))?;
            if end > MAX_PATCH_OUTPUT_BYTES {
                return Err(PatchError("APS N64 write exceeds max ROM size".into()));
            }
            if let Some(buf) = out.as_deref_mut() {
                if end > buf.len() {
                    buf.resize(end, 0);
                }
                buf[offset..end].fill(val);
            }
            final_len = final_len.max(end);
        } else {
            if pos + len > patch.len() {
                return Err(PatchError("truncated APS N64 payload".into()));
            }
            let end = offset
                .checked_add(len)
                .ok_or_else(|| PatchError("APS N64 offset overflow".into()))?;
            if end > MAX_PATCH_OUTPUT_BYTES {
                return Err(PatchError("APS N64 write exceeds max ROM size".into()));
            }
            if let Some(buf) = out.as_deref_mut() {
                if end > buf.len() {
                    buf.resize(end, 0);
                }
                buf[offset..end].copy_from_slice(&patch[pos..pos + len]);
            }
            pos += len;
            final_len = final_len.max(end);
        }
    }

    Ok(if out.is_some() {
        final_len
    } else {
        output_size
    })
}

pub(crate) fn preview_aps_n64(base: &[u8], patch: &[u8]) -> Result<usize, PatchError> {
    run_aps_n64(base, patch, None)
}

/// Applies an `APS10` (N64) patch.
pub fn apply_aps_n64(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let mut out = base.to_vec();
    run_aps_n64(base, patch, Some(&mut out))?;
    Ok(out)
}

fn parse_aps_gba_header(base: &[u8], patch: &[u8]) -> Result<(usize, usize), PatchError> {
    if patch.len() < 12 || !patch.starts_with(b"APS1") || patch.starts_with(b"APS10") {
        return Err(PatchError("not a valid APS1 (GBA) patch".into()));
    }
    let src_size = u32::from_le_bytes(patch[4..8].try_into().unwrap()) as usize;
    let tgt_size = u32::from_le_bytes(patch[8..12].try_into().unwrap()) as usize;
    if src_size > MAX_PATCH_OUTPUT_BYTES || tgt_size > MAX_PATCH_OUTPUT_BYTES {
        return Err(PatchError(
            "APS GBA size exceeds max allowed ROM size".into(),
        ));
    }
    if !(patch.len() - 12).is_multiple_of(8 + 65536) {
        return Err(PatchError("truncated APS GBA 64 KiB block table".into()));
    }
    if base.len() != src_size {
        return Err(PatchError(format!(
            "APS GBA expected base ROM size ({src_size} bytes), got {} bytes",
            base.len()
        )));
    }
    Ok((src_size, tgt_size))
}

pub(crate) fn preview_aps_gba(base: &[u8], patch: &[u8]) -> Result<usize, PatchError> {
    let (_, tgt_size) = parse_aps_gba_header(base, patch)?;
    Ok(tgt_size)
}

/// Applies an `APS1` (GBA) 64 KiB block XOR patch with per-block CRC-16/CCITT-FALSE verification.
pub fn apply_aps_gba(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let (_, tgt_size) = parse_aps_gba_header(base, patch)?;
    let mut out = vec![0u8; tgt_size];
    let copy_len = base.len().min(tgt_size);
    out[..copy_len].copy_from_slice(&base[..copy_len]);

    let mut pos = 12usize;
    while pos < patch.len() {
        let offset = u32::from_le_bytes(patch[pos..pos + 4].try_into().unwrap()) as usize;
        let expected_src_crc16 = u16::from_le_bytes([patch[pos + 4], patch[pos + 5]]);
        let expected_tgt_crc16 = u16::from_le_bytes([patch[pos + 6], patch[pos + 7]]);
        let xor_block = &patch[pos + 8..pos + 8 + 65536];
        pos += 8 + 65536;

        let mut src_blk = [0u8; 65536];
        if offset < base.len() {
            let avail = (base.len() - offset).min(65536);
            src_blk[..avail].copy_from_slice(&base[offset..offset + avail]);
        }
        if crc16_ccitt_false(&src_blk) != expected_src_crc16 {
            return Err(PatchError(
                "base ROM block CRC-16 mismatch in APS GBA patch".into(),
            ));
        }

        let mut tgt_blk = [0u8; 65536];
        for i in 0..65536 {
            tgt_blk[i] = src_blk[i] ^ xor_block[i];
        }
        if crc16_ccitt_false(&tgt_blk) != expected_tgt_crc16 {
            return Err(PatchError(
                "patched block CRC-16 verification failed in APS GBA patch".into(),
            ));
        }
        if offset < tgt_size {
            let write_len = (tgt_size - offset).min(65536);
            out[offset..offset + write_len].copy_from_slice(&tgt_blk[..write_len]);
        }
    }

    Ok(out)
}

fn read_vlv(bytes: &[u8], pos: &mut usize) -> Result<u64, PatchError> {
    let len = *bytes
        .get(*pos)
        .ok_or_else(|| PatchError("unexpected end of RUP VLV integer".into()))?
        as usize;
    *pos += 1;
    if len > 8 || *pos + len > bytes.len() {
        return Err(PatchError("invalid RUP VLV integer length".into()));
    }
    let mut val = 0u64;
    for i in 0..len {
        val |= (bytes[*pos + i] as u64) << (i * 8);
    }
    *pos += len;
    Ok(val)
}

struct RupEntry {
    source_size: usize,
    target_size: usize,
    source_md5: [u8; 16],
    target_md5: [u8; 16],
    overflow_mode: Option<u8>,
    overflow_data: Vec<u8>,
    xor_records: Vec<(usize, Vec<u8>)>,
}

fn parse_rup_entries(patch: &[u8]) -> Result<Vec<RupEntry>, PatchError> {
    if patch.len() < 2049 || !patch.starts_with(b"NINJA2") {
        return Err(PatchError("not a valid NINJA2 (.rup) patch".into()));
    }
    let mut pos = 2048usize;
    let mut entries = Vec::new();
    let mut current: Option<RupEntry> = None;

    while pos < patch.len() {
        let cmd = patch[pos];
        pos += 1;
        match cmd {
            0x00 => {
                if let Some(e) = current.take() {
                    entries.push(e);
                }
                break;
            }
            0x01 => {
                if let Some(e) = current.take() {
                    entries.push(e);
                }
                let fname_len = usize::try_from(read_vlv(patch, &mut pos)?)
                    .map_err(|_| PatchError("RUP filename too large".into()))?;
                if pos + fname_len + 1 > patch.len() {
                    return Err(PatchError("truncated RUP file header".into()));
                }
                pos += fname_len + 1; // filename + rom_type
                let source_size = usize::try_from(read_vlv(patch, &mut pos)?)
                    .map_err(|_| PatchError("RUP source size overflow".into()))?;
                let target_size = usize::try_from(read_vlv(patch, &mut pos)?)
                    .map_err(|_| PatchError("RUP target size overflow".into()))?;
                if source_size > MAX_PATCH_OUTPUT_BYTES || target_size > MAX_PATCH_OUTPUT_BYTES {
                    return Err(PatchError(
                        "RUP file size exceeds max allowed ROM size".into(),
                    ));
                }
                if pos + 32 > patch.len() {
                    return Err(PatchError("truncated RUP MD5 digests".into()));
                }
                let mut source_md5 = [0u8; 16];
                let mut target_md5 = [0u8; 16];
                source_md5.copy_from_slice(&patch[pos..pos + 16]);
                target_md5.copy_from_slice(&patch[pos + 16..pos + 32]);
                pos += 32;

                let mut overflow_mode = None;
                let mut overflow_data = Vec::new();
                if source_size != target_size {
                    if pos >= patch.len() {
                        return Err(PatchError("truncated RUP overflow header".into()));
                    }
                    let mode = patch[pos];
                    pos += 1;
                    let ov_len = usize::try_from(read_vlv(patch, &mut pos)?)
                        .map_err(|_| PatchError("RUP overflow length overflow".into()))?;
                    if pos + ov_len > patch.len() {
                        return Err(PatchError("truncated RUP overflow data".into()));
                    }
                    overflow_data = patch[pos..pos + ov_len].iter().map(|&b| b ^ 0xFF).collect();
                    pos += ov_len;
                    overflow_mode = Some(mode);
                }

                current = Some(RupEntry {
                    source_size,
                    target_size,
                    source_md5,
                    target_md5,
                    overflow_mode,
                    overflow_data,
                    xor_records: Vec::new(),
                });
            }
            0x02 => {
                let entry = current
                    .as_mut()
                    .ok_or_else(|| PatchError("RUP XOR record before OPEN_NEW_FILE".into()))?;
                let offset = usize::try_from(read_vlv(patch, &mut pos)?)
                    .map_err(|_| PatchError("RUP XOR offset overflow".into()))?;
                let len = usize::try_from(read_vlv(patch, &mut pos)?)
                    .map_err(|_| PatchError("RUP XOR length overflow".into()))?;
                if pos + len > patch.len() {
                    return Err(PatchError("truncated RUP XOR payload".into()));
                }
                entry
                    .xor_records
                    .push((offset, patch[pos..pos + len].to_vec()));
                pos += len;
            }
            other => {
                return Err(PatchError(format!("unknown RUP opcode ({other:#04x})")));
            }
        }
    }

    if let Some(e) = current.take() {
        entries.push(e);
    }
    if entries.is_empty() {
        return Err(PatchError("RUP patch contains no file records".into()));
    }
    Ok(entries)
}

pub(crate) fn preview_rup(base: &[u8], patch: &[u8]) -> Result<usize, PatchError> {
    let entries = parse_rup_entries(patch)?;
    let base_md5 = md5_digest(base);
    if let Some(e) = entries
        .iter()
        .find(|e| base.len() == e.source_size && base_md5 == e.source_md5)
    {
        return Ok(e.target_size);
    }
    if let Some(e) = entries
        .iter()
        .find(|e| base.len() == e.target_size && base_md5 == e.target_md5)
    {
        return Ok(e.source_size);
    }
    Err(PatchError(
        "selected base ROM MD5 does not match any entry in this NINJA2 (.rup) patch".into(),
    ))
}

/// Applies a NINJA2 (`.rup`) patch, matching by MD5 and verifying output MD5 (supports revert).
pub fn apply_rup(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let entries = parse_rup_entries(patch)?;
    let base_md5 = md5_digest(base);

    let (entry, is_undo) = if let Some(e) = entries
        .iter()
        .find(|e| base.len() == e.source_size && base_md5 == e.source_md5)
    {
        (e, false)
    } else if let Some(e) = entries
        .iter()
        .find(|e| base.len() == e.target_size && base_md5 == e.target_md5)
    {
        (e, true)
    } else {
        return Err(PatchError(
            "selected base ROM MD5 does not match any entry in this NINJA2 (.rup) patch".into(),
        ));
    };

    let out_len = if is_undo {
        entry.source_size
    } else {
        entry.target_size
    };
    let mut out = vec![0u8; out_len];
    let copy_len = base.len().min(out_len);
    out[..copy_len].copy_from_slice(&base[..copy_len]);

    for (offset, xors) in &entry.xor_records {
        for (i, &xb) in xors.iter().enumerate() {
            let p = offset
                .checked_add(i)
                .ok_or_else(|| PatchError("RUP XOR offset overflow".into()))?;
            if p < out_len {
                out[p] = base.get(p).copied().unwrap_or(0) ^ xb;
            }
        }
    }

    match (is_undo, entry.overflow_mode) {
        (false, Some(b'A')) => {
            let start = entry.source_size;
            let write_len = entry.overflow_data.len().min(out_len.saturating_sub(start));
            out[start..start + write_len].copy_from_slice(&entry.overflow_data[..write_len]);
        }
        (true, Some(b'M')) => {
            let start = entry.target_size;
            let write_len = entry.overflow_data.len().min(out_len.saturating_sub(start));
            out[start..start + write_len].copy_from_slice(&entry.overflow_data[..write_len]);
        }
        _ => {}
    }

    let expected_md5 = if is_undo {
        entry.source_md5
    } else {
        entry.target_md5
    };
    if md5_digest(&out) != expected_md5 {
        return Err(PatchError("RUP output MD5 verification failed".into()));
    }
    Ok(out)
}
