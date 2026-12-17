//! Non-destructive binary ROM patching (`D-027`).
//!
//! Supports first-party pure-Rust decoding for IPS, IPS32, BPS, UPS, xdelta3/VCDIFF
//! (including DJW, LZMA2, and FGK secondary compressors), PPF (v1/v2/v3), APS (N64 + GBA),
//! and RUP (NINJA2). Original clean ROM bytes are never mutated in place.

mod aps_rup;
mod bps_ups;
mod ips;
mod ppf;
mod vcdiff;
mod vcdiff_djw;
mod vcdiff_fgk;
mod vcdiff_lzma;

#[cfg(test)]
mod tests;

pub use aps_rup::{apply_aps_gba, apply_aps_n64, apply_rup};
pub use bps_ups::{apply_bps, apply_ups};
pub use ips::{apply_ips, apply_ips32};
pub use ppf::{apply_ppf, apply_ppf_undo, ppf_has_undo};
pub use vcdiff::apply_xdelta;

use crc32fast::hash as crc32;
use sha2::{Digest, Sha256};
use std::fmt;

pub(crate) const MAX_PATCH_OUTPUT_BYTES: usize = 1024 * 1024 * 1024; // 1 GiB

/// SNES 512-byte SMC copier header handling mode during preview and patching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum HeaderMode {
    #[default]
    Auto,
    None,
    StripSmc512,
    AddSmc512,
}

/// Supported patch container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum PatchFormat {
    Ips,
    Ips32,
    Bps,
    Ups,
    Xdelta,
    Ppf,
    ApsN64,
    ApsGba,
    Rup,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchError(pub String);

impl fmt::Display for PatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PatchError {}

/// Read-only inspection summary returned before creating a derived patched ROM.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PatchPreview {
    pub format: PatchFormat,
    pub supported: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub base_bytes: u64,
    pub base_crc32: String,
    pub base_sha256: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub patch_bytes: u64,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub expected_output_bytes: Option<u64>,
    pub suggested_output_name: String,
    pub warning: Option<String>,
    pub base_has_smc_header: bool,
    pub applied_header_mode: HeaderMode,
    pub header_note: Option<String>,
    pub can_undo: bool,
}

/// Preview metadata for one step inside a sequential multi-patch chain.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PatchChainStepPreview {
    pub patch_name: String,
    pub format: PatchFormat,
    pub supported: bool,
    pub applied_header_mode: HeaderMode,
    pub header_note: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub expected_output_bytes: Option<u64>,
    pub warning: Option<String>,
    pub can_undo: bool,
}

/// Combined read-only preview for a multi-patch stack (`step_1 -> step_2 -> ...`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PatchChainPreview {
    pub steps: Vec<PatchChainStepPreview>,
    pub all_supported: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub base_bytes: u64,
    pub base_crc32: String,
    pub base_sha256: String,
    pub base_has_smc_header: bool,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub expected_output_bytes: Option<u64>,
    pub suggested_output_name: String,
    pub warning: Option<String>,
}

/// Persisted provenance linking a non-destructive patched output back to its clean base ROM.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct DerivationRecipe {
    pub id: String,
    pub base_rel: String,
    pub base_sha256: String,
    pub patch_name: String,
    pub patch_format: PatchFormat,
    pub output_rel: String,
    pub output_sha256: String,
    pub output_crc32: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub output_bytes: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at_unix: i64,
}

/// Detects patch container format strictly by header magic bytes.
pub fn detect_patch_format(bytes: &[u8]) -> PatchFormat {
    if bytes.starts_with(b"PATCH") {
        PatchFormat::Ips
    } else if bytes.starts_with(b"IPS32") {
        PatchFormat::Ips32
    } else if bytes.starts_with(b"BPS1") {
        PatchFormat::Bps
    } else if bytes.starts_with(b"UPS1") {
        PatchFormat::Ups
    } else if bytes.len() >= 4 && bytes[0..4] == [0xD6, 0xC3, 0xC4, 0x00] {
        PatchFormat::Xdelta
    } else if bytes.starts_with(b"PPF10")
        || bytes.starts_with(b"PPF20")
        || bytes.starts_with(b"PPF30")
    {
        PatchFormat::Ppf
    } else if bytes.starts_with(b"APS10") {
        PatchFormat::ApsN64
    } else if bytes.starts_with(b"APS1") {
        PatchFormat::ApsGba
    } else if bytes.starts_with(b"NINJA2") {
        PatchFormat::Rup
    } else {
        PatchFormat::Unknown
    }
}

pub(crate) fn hex_crc32(bytes: &[u8]) -> String {
    format!("{:08x}", crc32(bytes))
}

pub(crate) fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn suggest_output_filename(base_filename: &str, patch_filename: &str) -> String {
    let base_ext = base_filename
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or("bin");
    let patch_stem = patch_filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(patch_filename)
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or("patched");
    let clean_patch = patch_stem.trim();
    if clean_patch.is_empty() {
        format!("patched.{base_ext}")
    } else {
        format!("{clean_patch}.{base_ext}")
    }
}

/// Returns true when `bytes` appears to include a 512-byte SNES SMC copier header.
pub fn has_snes_smc_header(bytes: &[u8]) -> bool {
    bytes.len() >= 0x8200 && bytes.len() % 1024 == 512
}

fn is_snes_filename(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "sfc" | "smc" | "fig" | "swc" | "bs"
            )
        })
        .unwrap_or(false)
}

fn prepend_smc512(base: &[u8]) -> Vec<u8> {
    let mut padded = Vec::with_capacity(512 + base.len());
    padded.resize(512, 0);
    padded.extend_from_slice(base);
    padded
}

fn trim_smc512_output_len(out_len: usize) -> usize {
    if out_len > 512 && out_len % 1024 == 512 {
        out_len - 512
    } else {
        out_len
    }
}

fn validate_patch_for_base(
    base_bytes: &[u8],
    patch_bytes: &[u8],
) -> (PatchFormat, Option<usize>, Option<String>) {
    let format = detect_patch_format(patch_bytes);
    let mut warning = None;
    let mut expected_output_bytes = None;

    match format {
        PatchFormat::Ips => match ips::preview_ips(base_bytes.len(), patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::Ips32 => match ips::preview_ips32(base_bytes.len(), patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::Bps => match bps_ups::preview_bps(base_bytes, patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::Ups => match bps_ups::preview_ups(base_bytes, patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::Xdelta => match vcdiff::preview_vcdiff(base_bytes, patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::Ppf => match ppf::preview_ppf(base_bytes, patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::ApsN64 => match aps_rup::preview_aps_n64(base_bytes, patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::ApsGba => match aps_rup::preview_aps_gba(base_bytes, patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::Rup => match aps_rup::preview_rup(base_bytes, patch_bytes) {
            Ok(n) => expected_output_bytes = Some(n),
            Err(e) => warning = Some(e.0),
        },
        PatchFormat::Unknown => {
            if patch_bytes.starts_with(b"%XDZ") {
                warning = Some(
                    "Legacy xdelta1 (%XDZ) format is not supported; use xdelta3 (VCDIFF).".into(),
                );
            } else {
                warning = Some(
                    "Unrecognized patch format (expected IPS, IPS32, BPS, UPS, xdelta3, PPF, APS, or RUP)."
                        .into(),
                );
            }
        }
    }

    (format, expected_output_bytes, warning)
}

fn resolve_preview_outcome(
    base_bytes: &[u8],
    base_filename: &str,
    patch_bytes: &[u8],
    requested_mode: HeaderMode,
) -> (
    PatchFormat,
    Option<usize>,
    Option<String>,
    HeaderMode,
    Option<String>,
) {
    let base_has_smc = has_snes_smc_header(base_bytes);
    match requested_mode {
        HeaderMode::None => {
            let (fmt, out_len, warn) = validate_patch_for_base(base_bytes, patch_bytes);
            (fmt, out_len, warn, HeaderMode::None, None)
        }
        HeaderMode::StripSmc512 => {
            if base_bytes.len() <= 512 {
                let fmt = detect_patch_format(patch_bytes);
                return (
                    fmt,
                    None,
                    Some("ROM is too small to strip a 512-byte SMC header.".into()),
                    HeaderMode::StripSmc512,
                    None,
                );
            }
            let (fmt, out_len, warn) = validate_patch_for_base(&base_bytes[512..], patch_bytes);
            let note = Some("Stripping 512-byte SNES SMC copier header before patching.".into());
            (fmt, out_len, warn, HeaderMode::StripSmc512, note)
        }
        HeaderMode::AddSmc512 => {
            let padded = prepend_smc512(base_bytes);
            let (fmt, out_len, warn) = validate_patch_for_base(&padded, patch_bytes);
            let clean_len = out_len.map(trim_smc512_output_len);
            let note = Some(
                "Adding temporary 512-byte SNES SMC header during patching and stripping it from the output."
                    .into(),
            );
            (fmt, clean_len, warn, HeaderMode::AddSmc512, note)
        }
        HeaderMode::Auto => {
            let (fmt, out_len, warn) = validate_patch_for_base(base_bytes, patch_bytes);
            if warn.is_none() && fmt != PatchFormat::Unknown {
                let note = if base_has_smc && matches!(fmt, PatchFormat::Ips | PatchFormat::Ips32) {
                    Some(
                        "ROM has a 512-byte SNES SMC copier header. IPS has no checksum — switch to Strip 512B if the patch expects a headerless ROM."
                            .into(),
                    )
                } else {
                    None
                };
                return (fmt, out_len, None, HeaderMode::None, note);
            }

            if fmt == PatchFormat::Unknown {
                return (fmt, out_len, warn, HeaderMode::None, None);
            }

            if base_has_smc {
                let (_, s_len, s_warn) = validate_patch_for_base(&base_bytes[512..], patch_bytes);
                if s_warn.is_none() {
                    return (
                        fmt,
                        s_len,
                        None,
                        HeaderMode::StripSmc512,
                        Some("Auto-detected 512-byte SNES SMC copier header — stripping header to match patch.".into()),
                    );
                }
            } else if is_snes_filename(base_filename)
                || (base_bytes.len() >= 0x8000 && base_bytes.len().is_multiple_of(1024))
            {
                let padded = prepend_smc512(base_bytes);
                let (_, a_len, a_warn) = validate_patch_for_base(&padded, patch_bytes);
                if a_warn.is_none() {
                    return (
                        fmt,
                        a_len.map(trim_smc512_output_len),
                        None,
                        HeaderMode::AddSmc512,
                        Some("Patch expects a 512-byte SNES SMC header — adding header temporarily during patching and stripping it from the clean output.".into()),
                    );
                }
            }

            (fmt, out_len, warn, HeaderMode::None, None)
        }
    }
}

/// Inspects base ROM bytes and patch bytes with an explicit or automatic SMC header mode.
pub fn preview_patch_with_header(
    base_bytes: &[u8],
    base_filename: &str,
    patch_bytes: &[u8],
    patch_filename: &str,
    requested_mode: HeaderMode,
) -> PatchPreview {
    let base_has_smc_header = has_snes_smc_header(base_bytes);
    let (format, expected_len, warning, applied_header_mode, header_note) =
        resolve_preview_outcome(base_bytes, base_filename, patch_bytes, requested_mode);
    let supported = format != PatchFormat::Unknown && warning.is_none();
    let can_undo = format == PatchFormat::Ppf && ppf_has_undo(patch_bytes);

    PatchPreview {
        format,
        supported,
        base_bytes: base_bytes.len() as u64,
        base_crc32: hex_crc32(base_bytes),
        base_sha256: hex_sha256(base_bytes),
        patch_bytes: patch_bytes.len() as u64,
        expected_output_bytes: expected_len.map(|n| n as u64),
        suggested_output_name: suggest_output_filename(base_filename, patch_filename),
        warning,
        base_has_smc_header,
        applied_header_mode,
        header_note,
        can_undo,
    }
}

/// Inspects base ROM bytes and patch bytes without writing anything to disk (auto header mode).
pub fn preview_patch(
    base_bytes: &[u8],
    base_filename: &str,
    patch_bytes: &[u8],
    patch_filename: &str,
) -> PatchPreview {
    preview_patch_with_header(
        base_bytes,
        base_filename,
        patch_bytes,
        patch_filename,
        HeaderMode::Auto,
    )
}

/// Applies any supported ROM patch format to `base_bytes`, returning verified output bytes.
pub fn apply_patch_bytes(base_bytes: &[u8], patch_bytes: &[u8]) -> Result<Vec<u8>, PatchError> {
    match detect_patch_format(patch_bytes) {
        PatchFormat::Ips => apply_ips(base_bytes, patch_bytes),
        PatchFormat::Ips32 => apply_ips32(base_bytes, patch_bytes),
        PatchFormat::Bps => apply_bps(base_bytes, patch_bytes),
        PatchFormat::Ups => apply_ups(base_bytes, patch_bytes),
        PatchFormat::Xdelta => apply_xdelta(base_bytes, patch_bytes),
        PatchFormat::Ppf => apply_ppf(base_bytes, patch_bytes),
        PatchFormat::ApsN64 => apply_aps_n64(base_bytes, patch_bytes),
        PatchFormat::ApsGba => apply_aps_gba(base_bytes, patch_bytes),
        PatchFormat::Rup => apply_rup(base_bytes, patch_bytes),
        PatchFormat::Unknown => Err(PatchError("unrecognized patch format".into())),
    }
}

/// Applies a patch with automatic or explicit SNES 512-byte SMC copier header adaptation.
pub fn apply_patch_with_header(
    base_bytes: &[u8],
    base_filename: &str,
    patch_bytes: &[u8],
    requested_mode: HeaderMode,
) -> Result<(Vec<u8>, HeaderMode), PatchError> {
    let (_, _, _, resolved_mode, _) =
        resolve_preview_outcome(base_bytes, base_filename, patch_bytes, requested_mode);

    match resolved_mode {
        HeaderMode::None | HeaderMode::Auto => {
            let out = apply_patch_bytes(base_bytes, patch_bytes)?;
            Ok((out, HeaderMode::None))
        }
        HeaderMode::StripSmc512 => {
            if base_bytes.len() <= 512 {
                return Err(PatchError(
                    "ROM is too small to strip a 512-byte SMC header".into(),
                ));
            }
            let out = apply_patch_bytes(&base_bytes[512..], patch_bytes)?;
            Ok((out, HeaderMode::StripSmc512))
        }
        HeaderMode::AddSmc512 => {
            let padded = prepend_smc512(base_bytes);
            let mut out = apply_patch_bytes(&padded, patch_bytes)?;
            if out.len() > 512 && out.len() % 1024 == 512 {
                out.drain(..512);
            }
            Ok((out, HeaderMode::AddSmc512))
        }
    }
}

fn suggest_chain_output_name(base_filename: &str, steps: &[(&[u8], &str, HeaderMode)]) -> String {
    let Some(&(_, last_name, _)) = steps.last() else {
        return suggest_output_filename(base_filename, "patched");
    };
    if steps.len() == 1 {
        return suggest_output_filename(base_filename, last_name);
    }
    let base_ext = base_filename
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or("bin");
    let first_stem = steps[0]
        .1
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(steps[0].1)
        .rsplit_once('.')
        .map(|(s, _)| s.trim())
        .unwrap_or("patched");
    let last_stem = last_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(last_name)
        .rsplit_once('.')
        .map(|(s, _)| s.trim())
        .unwrap_or("patch");
    format!("{first_stem} + {last_stem}.{base_ext}")
}

/// Previews a sequential multi-patch stack (executing intermediate steps in memory so step N+1
/// is validated against step N's actual output bytes and checksum).
pub fn preview_patch_chain(
    base_bytes: &[u8],
    base_filename: &str,
    steps: &[(&[u8], &str, HeaderMode)],
) -> PatchChainPreview {
    let base_has_smc_header = has_snes_smc_header(base_bytes);
    let base_crc32 = hex_crc32(base_bytes);
    let base_sha256 = hex_sha256(base_bytes);

    if steps.is_empty() {
        return PatchChainPreview {
            steps: Vec::new(),
            all_supported: false,
            base_bytes: base_bytes.len() as u64,
            base_crc32,
            base_sha256,
            base_has_smc_header,
            expected_output_bytes: None,
            suggested_output_name: suggest_output_filename(base_filename, "patched"),
            warning: Some("Add at least one patch file to preview.".into()),
        };
    }

    if steps.len() == 1 {
        let (p_bytes, p_name, mode) = steps[0];
        let p = preview_patch_with_header(base_bytes, base_filename, p_bytes, p_name, mode);
        return PatchChainPreview {
            steps: vec![PatchChainStepPreview {
                patch_name: p_name.to_string(),
                format: p.format,
                supported: p.supported,
                applied_header_mode: p.applied_header_mode,
                header_note: p.header_note,
                expected_output_bytes: p.expected_output_bytes,
                warning: p.warning.clone(),
                can_undo: p.can_undo,
            }],
            all_supported: p.supported,
            base_bytes: p.base_bytes,
            base_crc32: p.base_crc32,
            base_sha256: p.base_sha256,
            base_has_smc_header: p.base_has_smc_header,
            expected_output_bytes: p.expected_output_bytes,
            suggested_output_name: p.suggested_output_name,
            warning: p.warning,
        };
    }

    let mut cur = base_bytes.to_vec();
    let mut step_previews = Vec::with_capacity(steps.len());
    let mut overall_warn: Option<String> = None;

    for (idx, &(p_bytes, p_name, mode)) in steps.iter().enumerate() {
        if overall_warn.is_some() {
            let fmt = detect_patch_format(p_bytes);
            step_previews.push(PatchChainStepPreview {
                patch_name: p_name.to_string(),
                format: fmt,
                supported: false,
                applied_header_mode: mode,
                header_note: None,
                expected_output_bytes: None,
                warning: Some("Blocked by earlier failing step.".into()),
                can_undo: fmt == PatchFormat::Ppf && ppf_has_undo(p_bytes),
            });
            continue;
        }

        let prev = preview_patch_with_header(&cur, base_filename, p_bytes, p_name, mode);
        if !prev.supported {
            let msg = format!(
                "Step {} ({p_name}): {}",
                idx + 1,
                prev.warning
                    .clone()
                    .unwrap_or_else(|| "unsupported or incompatible patch".into())
            );
            overall_warn = Some(msg);
            step_previews.push(PatchChainStepPreview {
                patch_name: p_name.to_string(),
                format: prev.format,
                supported: false,
                applied_header_mode: prev.applied_header_mode,
                header_note: prev.header_note,
                expected_output_bytes: prev.expected_output_bytes,
                warning: prev.warning,
                can_undo: prev.can_undo,
            });
            continue;
        }

        match apply_patch_with_header(&cur, base_filename, p_bytes, mode) {
            Ok((next_bytes, applied_mode)) => {
                let out_len = next_bytes.len() as u64;
                cur = next_bytes;
                step_previews.push(PatchChainStepPreview {
                    patch_name: p_name.to_string(),
                    format: prev.format,
                    supported: true,
                    applied_header_mode: applied_mode,
                    header_note: prev.header_note,
                    expected_output_bytes: Some(out_len),
                    warning: None,
                    can_undo: prev.can_undo,
                });
            }
            Err(e) => {
                let msg = format!("Step {} ({p_name}) failed: {}", idx + 1, e.0);
                overall_warn = Some(msg);
                step_previews.push(PatchChainStepPreview {
                    patch_name: p_name.to_string(),
                    format: prev.format,
                    supported: false,
                    applied_header_mode: prev.applied_header_mode,
                    header_note: prev.header_note,
                    expected_output_bytes: None,
                    warning: Some(e.0),
                    can_undo: prev.can_undo,
                });
            }
        }
    }

    let all_supported = overall_warn.is_none() && step_previews.iter().all(|s| s.supported);
    let final_bytes = if all_supported {
        step_previews.last().and_then(|s| s.expected_output_bytes)
    } else {
        None
    };

    PatchChainPreview {
        steps: step_previews,
        all_supported,
        base_bytes: base_bytes.len() as u64,
        base_crc32,
        base_sha256,
        base_has_smc_header,
        expected_output_bytes: final_bytes,
        suggested_output_name: suggest_chain_output_name(base_filename, steps),
        warning: overall_warn,
    }
}

/// Applies multiple patches sequentially in memory, returning final output bytes and per-step metadata.
pub fn apply_patch_chain(
    base_bytes: &[u8],
    base_filename: &str,
    steps: &[(&[u8], &str, HeaderMode)],
) -> Result<(Vec<u8>, Vec<PatchChainStepPreview>), PatchError> {
    if steps.is_empty() {
        return Err(PatchError(
            "patch chain must contain at least one patch".into(),
        ));
    }
    let mut cur = base_bytes.to_vec();
    let mut out_steps = Vec::with_capacity(steps.len());
    for (idx, &(p_bytes, p_name, mode)) in steps.iter().enumerate() {
        let prev = preview_patch_with_header(&cur, base_filename, p_bytes, p_name, mode);
        let (next, applied_mode) = apply_patch_with_header(&cur, base_filename, p_bytes, mode)
            .map_err(|e| PatchError(format!("Step {} ({p_name}) failed: {}", idx + 1, e.0)))?;
        out_steps.push(PatchChainStepPreview {
            patch_name: p_name.to_string(),
            format: prev.format,
            supported: true,
            applied_header_mode: applied_mode,
            header_note: prev.header_note,
            expected_output_bytes: Some(next.len() as u64),
            warning: None,
            can_undo: prev.can_undo,
        });
        cur = next;
    }
    Ok((cur, out_steps))
}
