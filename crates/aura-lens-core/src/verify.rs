use crate::error::{CoreError, ErrorCode};
use sha2::{Digest, Sha256};

/// Computes lowercase SHA-256 hex digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Validates that a relative path is safe to use inside a card root (no traversal,
/// no leading slash, no backslashes, no drive prefixes, no empty segments).
pub fn validate_rel_path(rel: &str) -> Result<(), CoreError> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            "Relative path cannot be empty.",
        ));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Path must be relative to card root: {rel}"),
        ));
    }
    if trimmed.contains('\\') || trimmed.contains('\0') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Path contains unsupported separator or NUL byte: {rel}"),
        ));
    }
    if trimmed.as_bytes().get(1) == Some(&b':') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Windows drive prefix is not allowed: {rel}"),
        ));
    }
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(CoreError::new(
                ErrorCode::InvalidPathReference,
                format!("Unsafe path segment in '{rel}'"),
            ));
        }
    }
    Ok(())
}

fn is_hex_len(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Validates that `rel` is safe to delete on a 3DS SD card.
///
/// Critical safety invariant:
/// - Never allows deleting `Nintendo 3DS`, any ID0/ID1 folder, or anything inside `Nintendo 3DS/`
///   EXCEPT the exact HOME Menu extdata leaf:
///   `Nintendo 3DS/<32-hex-id0>/<32-hex-id1>/extdata/00000000/<8-hex-region>`
/// - Never allows deleting protected modern directories/files (`luma`, `gm9`, `boot.firm`,
///   `boot.3dsx`, `boot9strap`, `DCIM`).
pub fn validate_safe_delete_path(rel: &str) -> Result<(), CoreError> {
    validate_rel_path(rel)?;
    let segments: Vec<&str> = rel.split('/').collect();
    let first_lower = segments[0].to_ascii_lowercase();

    if matches!(
        first_lower.as_str(),
        "dcim" | "luma" | "gm9" | "boot9strap" | "boot.firm" | "boot.3dsx" | "games" | "roms"
    ) {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete protected path: {rel}"),
        ));
    }

    if first_lower == "3ds" && segments.len() == 1 {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete entire /3ds directory: {rel}"),
        ));
    }

    let full_lower = rel.to_ascii_lowercase();
    if matches!(
        full_lower.as_str(),
        "_pico/biosnds7.rom" | "_pico/usrcheat.dat"
    ) {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete user BIOS or cheat database: {rel}"),
        ));
    }

    if first_lower == "nintendo 3ds" {
        let valid_menuhax_extdata = segments.len() == 6
            && is_hex_len(segments[1], 32)
            && is_hex_len(segments[2], 32)
            && segments[3].eq_ignore_ascii_case("extdata")
            && segments[4] == "00000000"
            && is_hex_len(segments[5], 8);
        if !valid_menuhax_extdata {
            return Err(CoreError::new(
                ErrorCode::UnsafeDeletion,
                format!(
                    "Refusing to delete inside 'Nintendo 3DS/' unless it is a specific region HOME Menu extdata folder: {rel}"
                ),
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_roms_bios_and_entire_3ds_folder() {
        assert!(validate_safe_delete_path("Games").is_err());
        assert!(validate_safe_delete_path("roms").is_err());
        assert!(validate_safe_delete_path("roms/nds").is_err());
        assert!(validate_safe_delete_path("3ds").is_err());
        assert!(validate_safe_delete_path("_pico/biosnds7.rom").is_err());
        assert!(validate_safe_delete_path("_pico/usrcheat.dat").is_err());

        assert!(validate_safe_delete_path("3ds/sysUpdater").is_ok());
        assert!(validate_safe_delete_path("SYSTEM").is_ok());
        assert!(validate_safe_delete_path("TTMenu").is_ok());
        assert!(validate_safe_delete_path("_nds/akmenunext").is_ok());
        assert!(validate_safe_delete_path("_pico/themes").is_ok());
    }
}
