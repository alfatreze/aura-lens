//! BPS (`BPS1`) and UPS (`UPS1`) ROM patch decoders.

use super::{MAX_PATCH_OUTPUT_BYTES, PatchError};
use crc32fast::hash as crc32;

pub(crate) fn read_vlq(bytes: &[u8], cursor: &mut usize) -> Result<u64, PatchError> {
    let mut data: u64 = 0;
    let mut shift: u64 = 1;
    loop {
        let b = *bytes
            .get(*cursor)
            .ok_or_else(|| PatchError("unexpected end of VLQ integer".into()))?;
        *cursor += 1;
        data = data
            .checked_add(u64::from(b & 0x7F).saturating_mul(shift))
            .ok_or_else(|| PatchError("VLQ integer overflow".into()))?;
        if (b & 0x80) != 0 {
            break;
        }
        shift = shift
            .checked_shl(7)
            .ok_or_else(|| PatchError("VLQ shift overflow".into()))?;
        data = data
            .checked_add(shift)
            .ok_or_else(|| PatchError("VLQ offset overflow".into()))?;
    }
    Ok(data)
}

fn read_vlq_usize(bytes: &[u8], cursor: &mut usize) -> Result<usize, PatchError> {
    let v = read_vlq(bytes, cursor)?;
    usize::try_from(v).map_err(|_| PatchError("VLQ exceeds addressable size".into()))
}

fn read_u32_le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn parse_bps_header(patch: &[u8]) -> Result<(usize, usize, usize), PatchError> {
    if patch.len() < 16 || !patch.starts_with(b"BPS1") {
        return Err(PatchError("not a valid BPS1 patch".into()));
    }
    let mut cursor = 4usize;
    let source_size = read_vlq_usize(patch, &mut cursor)?;
    let target_size = read_vlq_usize(patch, &mut cursor)?;
    let meta_size = read_vlq_usize(patch, &mut cursor)?;
    let body_start = cursor
        .checked_add(meta_size)
        .ok_or_else(|| PatchError("BPS metadata size overflow".into()))?;
    if body_start + 12 > patch.len() {
        return Err(PatchError("truncated BPS patch body".into()));
    }
    if target_size > MAX_PATCH_OUTPUT_BYTES {
        return Err(PatchError("BPS target ROM exceeds max size".into()));
    }
    Ok((source_size, target_size, body_start))
}

fn validate_bps_header_and_source(
    base: &[u8],
    patch: &[u8],
) -> Result<(usize, usize, usize), PatchError> {
    let (source_size, target_size, body_start) = parse_bps_header(patch)?;
    let footer = &patch[patch.len() - 12..];
    let expected_src_crc = read_u32_le(&footer[0..4]);
    let expected_patch_crc = read_u32_le(&footer[8..12]);
    let actual_patch_crc = crc32(&patch[..patch.len() - 4]);
    if actual_patch_crc != expected_patch_crc {
        return Err(PatchError(
            "BPS patch file checksum mismatch (file is corrupted)".into(),
        ));
    }
    if base.len() != source_size || crc32(base) != expected_src_crc {
        return Err(PatchError(
            "selected base ROM does not match the ROM expected by this BPS patch".into(),
        ));
    }
    Ok((source_size, target_size, body_start))
}

pub(crate) fn preview_bps(base: &[u8], patch: &[u8]) -> Result<usize, PatchError> {
    let (_, target_size, _) = validate_bps_header_and_source(base, patch)?;
    Ok(target_size)
}

/// Applies a BPS1 binary patch with strict patch, source, and target CRC32 verification.
pub fn apply_bps(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let (_, target_size, mut cursor) = validate_bps_header_and_source(base, patch)?;

    let body_end = patch.len() - 12;
    let footer = &patch[body_end..];
    let expected_target_crc = read_u32_le(&footer[4..8]);

    let mut target = Vec::with_capacity(target_size);
    let mut source_rel: i64 = 0;
    let mut target_rel: i64 = 0;

    while cursor < body_end {
        let cmd = read_vlq(patch, &mut cursor)?;
        let action = (cmd & 3) as u8;
        let length = usize::try_from((cmd >> 2) + 1)
            .map_err(|_| PatchError("BPS command length exceeds addressable size".into()))?;
        if target.len() + length > target_size {
            return Err(PatchError(
                "BPS command writes past declared target size".into(),
            ));
        }
        match action {
            0 => {
                // SourceRead
                let start = target.len();
                let end = start + length;
                let slice = base
                    .get(start..end)
                    .ok_or_else(|| PatchError("BPS SourceRead out of bounds".into()))?;
                target.extend_from_slice(slice);
            }
            1 => {
                // TargetRead
                let end = cursor + length;
                if end > body_end {
                    return Err(PatchError("BPS TargetRead out of bounds".into()));
                }
                target.extend_from_slice(&patch[cursor..end]);
                cursor = end;
            }
            2 => {
                // SourceCopy
                let raw_off = read_vlq(patch, &mut cursor)?;
                let mag = i64::try_from(raw_off >> 1)
                    .map_err(|_| PatchError("BPS SourceCopy offset overflow".into()))?;
                let delta = if (raw_off & 1) != 0 { -mag } else { mag };
                source_rel = source_rel
                    .checked_add(delta)
                    .ok_or_else(|| PatchError("BPS SourceCopy relative offset overflow".into()))?;
                if source_rel < 0 {
                    return Err(PatchError("BPS SourceCopy negative offset".into()));
                }
                let start = usize::try_from(source_rel).map_err(|_| {
                    PatchError("BPS SourceCopy offset exceeds platform size".into())
                })?;
                let end = start
                    .checked_add(length)
                    .ok_or_else(|| PatchError("BPS SourceCopy end overflow".into()))?;
                let slice = base
                    .get(start..end)
                    .ok_or_else(|| PatchError("BPS SourceCopy out of bounds".into()))?;
                target.extend_from_slice(slice);
                source_rel += length as i64;
            }
            3 => {
                // TargetCopy (must copy byte-by-byte to support overlapping runs)
                let raw_off = read_vlq(patch, &mut cursor)?;
                let mag = i64::try_from(raw_off >> 1)
                    .map_err(|_| PatchError("BPS TargetCopy offset overflow".into()))?;
                let delta = if (raw_off & 1) != 0 { -mag } else { mag };
                target_rel = target_rel
                    .checked_add(delta)
                    .ok_or_else(|| PatchError("BPS TargetCopy relative offset overflow".into()))?;
                for _ in 0..length {
                    if target_rel < 0 {
                        return Err(PatchError("BPS TargetCopy negative offset".into()));
                    }
                    let idx = usize::try_from(target_rel)
                        .map_err(|_| PatchError("BPS TargetCopy out of bounds".into()))?;
                    let b = *target
                        .get(idx)
                        .ok_or_else(|| PatchError("BPS TargetCopy out of bounds".into()))?;
                    target.push(b);
                    target_rel += 1;
                }
            }
            _ => unreachable!(),
        }
    }

    if target.len() != target_size {
        return Err(PatchError("BPS patched output size mismatch".into()));
    }
    if crc32(&target) != expected_target_crc {
        return Err(PatchError("BPS patched output checksum mismatch".into()));
    }
    Ok(target)
}

fn parse_ups_header(patch: &[u8]) -> Result<(usize, usize, usize), PatchError> {
    if patch.len() < 18 || !patch.starts_with(b"UPS1") {
        return Err(PatchError("not a valid UPS1 patch".into()));
    }
    let mut cursor = 4usize;
    let in_size = read_vlq_usize(patch, &mut cursor)?;
    let out_size = read_vlq_usize(patch, &mut cursor)?;
    if in_size > MAX_PATCH_OUTPUT_BYTES || out_size > MAX_PATCH_OUTPUT_BYTES {
        return Err(PatchError("UPS ROM size exceeds max allowed limit".into()));
    }
    if cursor + 12 > patch.len() {
        return Err(PatchError("truncated UPS patch body".into()));
    }
    Ok((in_size, out_size, cursor))
}

fn validate_ups_crcs(base: &[u8], patch: &[u8]) -> Result<(usize, usize, usize), PatchError> {
    let (in_size, out_size, cursor) = parse_ups_header(patch)?;
    let footer = &patch[patch.len() - 12..];
    let expected_src_crc = read_u32_le(&footer[0..4]);
    let expected_target_crc = read_u32_le(&footer[4..8]);
    let expected_patch_crc = read_u32_le(&footer[8..12]);
    if crc32(&patch[..patch.len() - 4]) != expected_patch_crc {
        return Err(PatchError("UPS patch checksum mismatch".into()));
    }
    let base_crc = crc32(base);
    if base.len() != in_size || base_crc != expected_src_crc {
        if base.len() == out_size && base_crc == expected_target_crc {
            return Err(PatchError(
                "selected ROM matches the already-patched target rather than the clean base ROM"
                    .into(),
            ));
        }
        return Err(PatchError(
            "selected base ROM does not match the ROM expected by this UPS patch".into(),
        ));
    }
    Ok((in_size, out_size, cursor))
}

pub(crate) fn preview_ups(base: &[u8], patch: &[u8]) -> Result<usize, PatchError> {
    let (_, out_size, _) = validate_ups_crcs(base, patch)?;
    Ok(out_size)
}

/// Applies a UPS1 binary patch with strict patch, source, and target CRC32 verification,
/// supporting grow and shrink target sizes cleanly.
pub fn apply_ups(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let (in_size, out_size, mut cursor) = validate_ups_crcs(base, patch)?;
    let body_end = patch.len() - 12;
    let expected_target_crc = read_u32_le(&patch[body_end + 4..body_end + 8]);
    let max_span = in_size.max(out_size);

    let mut out = vec![0u8; out_size];
    let copy_len = base.len().min(out_size);
    out[..copy_len].copy_from_slice(&base[..copy_len]);

    let mut offset = 0usize;
    while cursor < body_end {
        let skip = read_vlq_usize(patch, &mut cursor)?;
        offset = offset
            .checked_add(skip)
            .ok_or_else(|| PatchError("UPS offset overflow".into()))?;
        loop {
            let xor_byte = *patch
                .get(cursor)
                .ok_or_else(|| PatchError("unexpected end of UPS XOR block".into()))?;
            if cursor >= body_end {
                return Err(PatchError("unexpected end of UPS XOR block".into()));
            }
            cursor += 1;
            if xor_byte == 0 {
                offset = offset
                    .checked_add(1)
                    .ok_or_else(|| PatchError("UPS offset overflow".into()))?;
                break;
            }
            if offset >= max_span {
                return Err(PatchError("UPS XOR write out of bounds".into()));
            }
            if offset < out_size {
                let src_byte = base.get(offset).copied().unwrap_or(0);
                out[offset] = src_byte ^ xor_byte;
            }
            offset += 1;
        }
    }

    if crc32(&out) != expected_target_crc {
        return Err(PatchError("UPS patched output checksum mismatch".into()));
    }
    Ok(out)
}
