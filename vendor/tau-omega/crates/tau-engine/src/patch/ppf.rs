//! PPF (`PPF10`, `PPF20`, `PPF30`) disc/ROM patch decoder (with optional undo).
//!
//! Matches Paradox's `applyppf3` specification:
//! - PPF 1.0: 56-byte header, 32-bit LE offsets
//! - PPF 2.0: 1084-byte header (`u32 LE` size + 1024B blockcheck at `0x9320`) + `FILE_ID.DIZ`
//! - PPF 3.0: 60 or 1084-byte header (`BIN` `0x9320` or `GI` `0x80A0` blockcheck, `undo` flag),
//!   64-bit LE offsets, and both official 2-byte and RomPatcher.js 4-byte `FILE_ID.DIZ` tails.

use super::{MAX_PATCH_OUTPUT_BYTES, PatchError};

#[derive(Debug, Clone, Copy)]
struct PpfHeader {
    version: u8,
    records_start: usize,
    records_end: usize,
    orig_size_ppf2: Option<usize>,
    blockcheck_offset: Option<usize>,
    undo_enabled: bool,
}

fn check_diz_tail(patch: &[u8], header_len: usize, tail_bytes: usize) -> Option<usize> {
    let min_footer = 18 + 16 + tail_bytes; // @BEGIN_FILE_ID.DIZ (18) + @END_FILE_ID.DIZ (16) + tail
    if patch.len() < header_len + min_footer {
        return None;
    }
    let end_tag_pos = patch.len() - tail_bytes - 16;
    if &patch[end_tag_pos..end_tag_pos + 16] != b"@END_FILE_ID.DIZ" {
        return None;
    }
    let diz_len = if tail_bytes == 4 {
        u32::from_le_bytes([
            patch[patch.len() - 4],
            patch[patch.len() - 3],
            patch[patch.len() - 2],
            patch[patch.len() - 1],
        ]) as usize
    } else {
        u16::from_le_bytes([patch[patch.len() - 2], patch[patch.len() - 1]]) as usize
    };
    let footer_len = min_footer.checked_add(diz_len)?;
    if footer_len > patch.len() - header_len {
        return None;
    }
    let begin_pos = patch.len() - footer_len;
    if &patch[begin_pos..begin_pos + 18] == b"@BEGIN_FILE_ID.DIZ" {
        Some(begin_pos)
    } else {
        None
    }
}

fn parse_ppf_header(base: &[u8], patch: &[u8], verify_base: bool) -> Result<PpfHeader, PatchError> {
    if patch.len() < 56 {
        return Err(PatchError("truncated PPF header".into()));
    }
    let (version, records_start, orig_size_ppf2, blockcheck_offset, undo_enabled, records_end) =
        if patch.starts_with(b"PPF10") {
            (1u8, 56usize, None, None, false, patch.len())
        } else if patch.starts_with(b"PPF20") {
            if patch.len() < 1084 {
                return Err(PatchError("truncated PPF 2.0 header".into()));
            }
            let size = u32::from_le_bytes([patch[56], patch[57], patch[58], patch[59]]) as usize;
            let end = check_diz_tail(patch, 1084, 4).unwrap_or(patch.len());
            (2u8, 1084usize, Some(size), Some(0x9320usize), false, end)
        } else if patch.starts_with(b"PPF30") {
            if patch.len() < 60 {
                return Err(PatchError("truncated PPF 3.0 header".into()));
            }
            let image_type = patch[56];
            let blockcheck_flag = patch[57] != 0;
            let undo_flag = patch[58] != 0;
            let records_start = if blockcheck_flag { 1084usize } else { 60usize };
            if patch.len() < records_start {
                return Err(PatchError("truncated PPF 3.0 blockcheck header".into()));
            }
            let bc_off = if blockcheck_flag {
                Some(match image_type {
                    0 => 0x9320usize,
                    1 => 0x80A0usize,
                    other => {
                        return Err(PatchError(format!(
                            "unsupported PPF 3.0 image type ({other})"
                        )));
                    }
                })
            } else {
                None
            };
            // Official MakePPF3 uses a 2-byte tail; RomPatcher.js writes a 4-byte tail.
            let end = check_diz_tail(patch, records_start, 2)
                .or_else(|| check_diz_tail(patch, records_start, 4))
                .unwrap_or(patch.len());
            (3u8, records_start, None, bc_off, undo_flag, end)
        } else {
            return Err(PatchError("not a valid PPF10/PPF20/PPF30 patch".into()));
        };

    if verify_base {
        if let Some(expected_sz) = orig_size_ppf2
            && base.len() != expected_sz
        {
            return Err(PatchError(format!(
                "PPF 2.0 expected base ROM size ({expected_sz} bytes), got {} bytes",
                base.len()
            )));
        }
        if let Some(off) = blockcheck_offset {
            let sample = &patch[60..1084];
            if base.len() < off + 1024 {
                return Err(PatchError(
                    "base ROM is too small for PPF blockcheck verification".into(),
                ));
            }
            if &base[off..off + 1024] != sample {
                return Err(PatchError(
                    "selected base ROM failed PPF blockcheck verification (wrong disc/region/dump)"
                        .into(),
                ));
            }
        }
    }

    Ok(PpfHeader {
        version,
        records_start,
        records_end,
        orig_size_ppf2,
        blockcheck_offset,
        undo_enabled,
    })
}

fn run_ppf(
    base: &[u8],
    patch: &[u8],
    undo: bool,
    mut out: Option<&mut Vec<u8>>,
) -> Result<usize, PatchError> {
    let hdr = parse_ppf_header(base, patch, !undo)?;
    if undo && !hdr.undo_enabled {
        return Err(PatchError(
            "this PPF patch does not contain undo data".into(),
        ));
    }

    let mut pos = hdr.records_start;
    let mut max_end = base.len();
    let _ = (hdr.orig_size_ppf2, hdr.blockcheck_offset);

    while pos < hdr.records_end {
        let offset_u64 = if hdr.version == 3 {
            if pos + 8 > hdr.records_end {
                return Err(PatchError("truncated PPF 3.0 record offset".into()));
            }
            let v = u64::from_le_bytes(patch[pos..pos + 8].try_into().unwrap());
            pos += 8;
            v
        } else {
            if pos + 4 > hdr.records_end {
                return Err(PatchError("truncated PPF record offset".into()));
            }
            let v = u32::from_le_bytes(patch[pos..pos + 4].try_into().unwrap()) as u64;
            pos += 4;
            v
        };
        let offset = usize::try_from(offset_u64)
            .map_err(|_| PatchError("PPF record offset exceeds addressable memory".into()))?;

        if pos >= hdr.records_end {
            return Err(PatchError("truncated PPF record length byte".into()));
        }
        let len = patch[pos] as usize;
        pos += 1;

        let needed = if hdr.undo_enabled { len * 2 } else { len };
        if pos + needed > hdr.records_end {
            return Err(PatchError("truncated PPF record payload".into()));
        }
        let end = offset
            .checked_add(len)
            .ok_or_else(|| PatchError("PPF record end overflow".into()))?;
        if end > MAX_PATCH_OUTPUT_BYTES {
            return Err(PatchError("PPF output exceeds max allowed ROM size".into()));
        }
        max_end = max_end.max(end);

        let write_slice = if undo {
            &patch[pos + len..pos + 2 * len]
        } else {
            &patch[pos..pos + len]
        };
        if let Some(buf) = out.as_deref_mut() {
            if end > buf.len() {
                buf.resize(end, 0);
            }
            buf[offset..end].copy_from_slice(write_slice);
        }
        pos += needed;
    }

    Ok(out.as_ref().map_or(max_end, |b| b.len()))
}

pub(crate) fn preview_ppf(base: &[u8], patch: &[u8]) -> Result<usize, PatchError> {
    run_ppf(base, patch, false, None)
}

/// Returns true when `patch` is a PPF 3.0 file containing undo records (`undo_flag != 0`).
pub fn ppf_has_undo(patch: &[u8]) -> bool {
    patch.len() >= 60 && patch.starts_with(b"PPF30") && patch[58] != 0
}

/// Applies a PPF 1.0, 2.0, or 3.0 patch cleanly, enforcing blockcheck/size checks and
/// ignoring trailing `FILE_ID.DIZ` blocks.
pub fn apply_ppf(base: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let mut out = base.to_vec();
    run_ppf(base, patch, false, Some(&mut out))?;
    Ok(out)
}

/// Reverts a PPF 3.0 patch that contains undo records (`undo_flag != 0`).
pub fn apply_ppf_undo(patched: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    let mut out = patched.to_vec();
    run_ppf(patched, patch, true, Some(&mut out))?;
    Ok(out)
}
