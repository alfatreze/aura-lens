//! IPS (`PATCH`) and IPS32 (`IPS32`) ROM patch decoders.

use super::{MAX_PATCH_OUTPUT_BYTES, PatchError};

fn parse_ips_common(
    base_len: usize,
    patch: &[u8],
    is_32bit: bool,
    mut out: Option<&mut Vec<u8>>,
) -> Result<usize, PatchError> {
    let (magic, off_bytes, eof_magic) = if is_32bit {
        (b"IPS32".as_slice(), 4usize, 0x4545_4F46u32)
    } else {
        (b"PATCH".as_slice(), 3usize, 0x0045_4F46u32)
    };
    if !patch.starts_with(magic) {
        return Err(PatchError(format!(
            "not a valid {} patch (missing header)",
            if is_32bit { "IPS32" } else { "IPS" }
        )));
    }

    let mut pos = magic.len();
    let mut max_end = base_len;

    while pos + off_bytes <= patch.len() {
        let raw_off = if is_32bit {
            u32::from_be_bytes([patch[pos], patch[pos + 1], patch[pos + 2], patch[pos + 3]])
        } else {
            ((patch[pos] as u32) << 16) | ((patch[pos + 1] as u32) << 8) | (patch[pos + 2] as u32)
        };
        let after_off = pos + off_bytes;

        // Disambiguate EOF/EEOF sentinel from a legitimate ROM record at offset 0x454F46 / 0x45454F46.
        let is_ebp_json = !is_32bit && patch.get(after_off) == Some(&b'{');
        let has_trunc_tail = after_off + off_bytes == patch.len();
        let at_eof = after_off == patch.len();
        if raw_off == eof_magic && (at_eof || has_trunc_tail || is_ebp_json) {
            if has_trunc_tail {
                let trunc_len = if is_32bit {
                    u32::from_be_bytes([
                        patch[after_off],
                        patch[after_off + 1],
                        patch[after_off + 2],
                        patch[after_off + 3],
                    ]) as usize
                } else {
                    ((patch[after_off] as usize) << 16)
                        | ((patch[after_off + 1] as usize) << 8)
                        | (patch[after_off + 2] as usize)
                };
                if trunc_len > MAX_PATCH_OUTPUT_BYTES {
                    return Err(PatchError(
                        "IPS truncated length exceeds maximum allowed ROM size".into(),
                    ));
                }
                if let Some(buf) = out.as_deref_mut() {
                    if trunc_len < buf.len() {
                        buf.truncate(trunc_len);
                    } else if trunc_len > buf.len() {
                        buf.resize(trunc_len, 0);
                    }
                }
                return Ok(trunc_len);
            }
            return Ok(out.as_ref().map_or(max_end, |b| b.len()));
        }

        pos = after_off;
        if pos + 2 > patch.len() {
            return Err(PatchError("truncated IPS record header".into()));
        }
        let offset = raw_off as usize;
        let size = u16::from_be_bytes([patch[pos], patch[pos + 1]]) as usize;
        pos += 2;

        if size == 0 {
            if pos + 3 > patch.len() {
                return Err(PatchError("truncated IPS RLE record".into()));
            }
            let rle_len = u16::from_be_bytes([patch[pos], patch[pos + 1]]) as usize;
            let value = patch[pos + 2];
            pos += 3;
            let end = offset
                .checked_add(rle_len)
                .ok_or_else(|| PatchError("IPS RLE offset overflow".into()))?;
            if end > MAX_PATCH_OUTPUT_BYTES {
                return Err(PatchError("IPS output exceeds max ROM size".into()));
            }
            max_end = max_end.max(end);
            if let Some(buf) = out.as_deref_mut() {
                if end > buf.len() {
                    buf.resize(end, 0);
                }
                buf[offset..end].fill(value);
            }
        } else {
            if pos + size > patch.len() {
                return Err(PatchError("truncated IPS payload".into()));
            }
            let end = offset
                .checked_add(size)
                .ok_or_else(|| PatchError("IPS offset overflow".into()))?;
            if end > MAX_PATCH_OUTPUT_BYTES {
                return Err(PatchError("IPS output exceeds max ROM size".into()));
            }
            max_end = max_end.max(end);
            if let Some(buf) = out.as_deref_mut() {
                if end > buf.len() {
                    buf.resize(end, 0);
                }
                buf[offset..end].copy_from_slice(&patch[pos..pos + size]);
            }
            pos += size;
        }
    }

    Err(PatchError(if is_32bit {
        "IPS32 patch ended without EEOF marker".into()
    } else {
        "IPS patch ended without EOF marker".into()
    }))
}

pub(crate) fn preview_ips(base_len: usize, patch: &[u8]) -> Result<usize, PatchError> {
    parse_ips_common(base_len, patch, false, None)
}

pub(crate) fn preview_ips32(base_len: usize, patch: &[u8]) -> Result<usize, PatchError> {
    parse_ips_common(base_len, patch, true, None)
}

/// Applies a standard IPS patch (including RLE, EBP JSON tail ignore, `0x454F46` offset safety,
/// and optional 3-byte post-EOF truncation/expansion).
pub fn apply_ips(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let mut out = base.to_vec();
    parse_ips_common(base.len(), patch, false, Some(&mut out))?;
    Ok(out)
}

/// Applies an IPS32 patch (`IPS32` header, 32-bit BE offsets, `EEOF` marker + optional 4B length).
pub fn apply_ips32(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let mut out = base.to_vec();
    parse_ips32_compat(base.len(), patch, &mut out)?;
    Ok(out)
}

fn parse_ips32_compat(base_len: usize, patch: &[u8], out: &mut Vec<u8>) -> Result<(), PatchError> {
    parse_ips_common(base_len, patch, true, Some(out))?;
    Ok(())
}
