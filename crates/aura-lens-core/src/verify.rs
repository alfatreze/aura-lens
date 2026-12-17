use crate::error::{CoreError, ErrorCode};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Resolves `rel_path` inside `card_root`, rejecting any traversal, symlink component,
/// or canonicalized path that escapes `card_root`.
pub fn resolve_confined_card_path(card_root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    use std::{fs,path::Component};
    if card_root.is_symlink() {
        return Err("Symlink rejected at card root.".into());
    }
    if rel_path != rel_path.trim() {
        return Err(format!(
            "Relative path cannot have leading or trailing whitespace: '{rel_path}'"
        ));
    }
    validate_rel_path(rel_path).map_err(|e| e.message)?;
    let canon_card = fs::canonicalize(card_root)
        .map_err(|e| format!("Failed resolving card root {}: {e}", card_root.display()))?;

    let mut cur = canon_card.clone();
    for comp in Path::new(rel_path).components() {
        let Component::Normal(part) = comp else {
            return Err(format!("Unsupported path component in '{rel_path}'"));
        };
        cur = cur.join(part);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "Symlink rejected in card path '{}': {}",
                        rel_path,
                        cur.display()
                    ));
                }
                let canon_cur = fs::canonicalize(&cur).map_err(|e| {
                    format!("Failed resolving card component {}: {e}", cur.display())
                })?;
                if !canon_cur.starts_with(&canon_card) {
                    return Err(format!(
                        "Resolved card path escapes card root '{}': {}",
                        rel_path,
                        canon_cur.display()
                    ));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => {
                return Err(format!(
                    "Failed inspecting card path component {}: {e}",
                    cur.display()
                ));
            }
        }
    }

    Ok(canon_card.join(rel_path))
}

pub(crate) fn card_child(root: &Path, rel: &str) -> Result<PathBuf,CoreError> {
    resolve_confined_card_path(root,rel).map_err(|e| CoreError::new(ErrorCode::InvalidPathReference,e))
}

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

/// Validates a relative path inside a 3DS save tree WITHOUT trimming whitespace,
/// matching `aura-core` (`SaveFileEntry::relPath`) raw filename parity (`P2-08`).
pub fn validate_save_tree_rel_path_raw(rel: &str) -> Result<(), CoreError> {
    if rel.is_empty() {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            "Relative path cannot be empty.",
        ));
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Path must be relative to save root: {rel}"),
        ));
    }
    if rel.contains('\\') || rel.contains('\0') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Path contains unsupported separator or NUL byte: {rel}"),
        ));
    }
    if rel.as_bytes().get(1) == Some(&b':') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Windows drive prefix is not allowed: {rel}"),
        ));
    }
    for segment in rel.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(CoreError::new(
                ErrorCode::InvalidPathReference,
                format!("Unsafe path segment in '{rel}'"),
            ));
        }
    }
    Ok(())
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

/// Validates a migration plan identifier (1..=64 ASCII chars from `[a-zA-Z0-9_-]`).
pub fn validate_plan_id(id: &str) -> Result<(), CoreError> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Invalid plan_id '{id}': expected 1..=64 ASCII chars from [a-zA-Z0-9_-]."),
        ));
    }
    Ok(())
}

fn is_official_home_menu_extdata_id(id: &str) -> bool {
    matches!(
        id.to_ascii_lowercase().as_str(),
        "00000082" | "0000008f" | "00000098" | "000000a1" | "000000a9" | "000000b1"
    )
}

/// Validates that `rel` is safe to delete on a 3DS SD card.
///
/// Critical safety invariant:
/// - Never allows deleting `Nintendo 3DS`, any ID0/ID1 folder, or anything inside `Nintendo 3DS/`
///   EXCEPT the exact official HOME Menu region extdata leaf:
///   `Nintendo 3DS/<32-hex-id0>/<32-hex-id1>/extdata/00000000/<8-hex-region>`
///   where `<8-hex-region>` is one of the 6 official HOME Menu extdata IDs.
/// - Never allows deleting protected modern directories/files (`luma`, `gm9`, `boot.firm`,
///   `boot.3dsx`, `boot9strap`, `DCIM`, `Games`, `roms`), save/profile roots, or `.sav` files.
pub fn validate_safe_delete_path(rel: &str) -> Result<(), CoreError> {
    if rel != rel.trim() {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Delete path cannot have leading or trailing whitespace: '{rel}'"),
        ));
    }
    validate_rel_path(rel)?;
    let segments: Vec<&str> = rel.split('/').collect();
    let segments_lower: Vec<String> = segments.iter().map(|s| s.to_ascii_lowercase()).collect();
    let first_lower = segments_lower[0].as_str();
    let full_lower = segments_lower.join("/");

    if full_lower.ends_with(".sav") {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete save file: {rel}"),
        ));
    }

    if matches!(
        first_lower,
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

    if matches!(full_lower.as_str(), "_aura" | "_pico") {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete protected system root: {rel}"),
        ));
    }

    const PROTECTED_SAVE_PROFILE_PREFIXES: &[&str] = &[
        "_aura/p",
        "_aura/saves",
        "_aura/quarantine",
        "_aura/state",
        "_aura/profiles",
        "_pico/saves",
        "saves",
        "checkpoint",
    ];
    for prefix in PROTECTED_SAVE_PROFILE_PREFIXES {
        if full_lower == *prefix || full_lower.starts_with(&format!("{prefix}/")) {
            return Err(CoreError::new(
                ErrorCode::UnsafeDeletion,
                format!("Refusing to delete protected save/profile path: {rel}"),
            ));
        }
    }
    if segments_lower
        .iter()
        .any(|seg| matches!(seg.as_str(), "saves" | "checkpoint"))
    {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete save/checkpoint path: {rel}"),
        ));
    }

    if matches!(
        full_lower.as_str(),
        "_pico/biosnds7.rom"
            | "_pico/usrcheat.dat"
            | "_pico/picoloader7.bin"
            | "_pico/picoloader9.bin"
            | "_pico/aplist.bin"
            | "_pico/patchlist.bin"
            | "_pico/savelist.bin"
    ) {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete protected Pico-Loader / user BIOS or cheat file: {rel}"),
        ));
    }

    if first_lower == "nintendo 3ds" {
        let valid_menuhax_extdata = segments.len() == 6
            && is_hex_len(segments[1], 32)
            && is_hex_len(segments[2], 32)
            && segments[3].eq_ignore_ascii_case("extdata")
            && segments[4] == "00000000"
            && is_official_home_menu_extdata_id(segments[5]);
        if !valid_menuhax_extdata {
            return Err(CoreError::new(
                ErrorCode::UnsafeDeletion,
                format!(
                    "Refusing to delete inside 'Nintendo 3DS/' unless it is a specific official region HOME Menu extdata folder: {rel}"
                ),
            ));
        }
    }

    Ok(())
}

/// Validates a descendant relative path discovered inside a `DeleteRelPath` directory tree (`P1-10`).
/// Refuses any save file, save/checkpoint/config/CFW folder, or protected Pico runtime file.
pub fn validate_safe_delete_descendant_rel(rel: &str) -> Result<(), CoreError> {
    validate_save_tree_rel_path_raw(rel)?;
    let segments_lower: Vec<String> = rel.split('/').map(|s| s.to_ascii_lowercase()).collect();
    let full_lower = segments_lower.join("/");
    let leaf = segments_lower.last().map(|s| s.as_str()).unwrap_or("");

    if leaf.ends_with(".sav")
        || leaf.ends_with(".sav1")
        || leaf.ends_with(".sav2")
        || leaf.ends_with(".sav3")
    {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete tree containing protected save file: {rel}"),
        ));
    }

    if segments_lower.iter().any(|seg| {
        matches!(
            seg.as_str(),
            "saves"
                | "checkpoint"
                | ".luma"
                | "luma"
                | "gm9"
                | "boot9strap"
                | "_aura"
                | "nintendo 3ds"
                | "roms"
                | "games"
                | "dcim"
        )
    }) {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete tree containing protected save/CFW directory: {rel}"),
        ));
    }

    if matches!(
        leaf,
        "biosnds7.rom"
            | "boot.firm"
            | "boot.3dsx"
            | "picoloader7.bin"
            | "picoloader9.bin"
    ) || matches!(
        full_lower.as_str(),
        "_pico/usrcheat.dat" | "_pico/aplist.bin" | "_pico/patchlist.bin" | "_pico/savelist.bin"
    ) {
        return Err(CoreError::new(
            ErrorCode::UnsafeDeletion,
            format!("Refusing to delete tree containing protected runtime/user file: {rel}"),
        ));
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

    #[test]
    fn protects_saves_profiles_extdata_and_validates_plan_id() {
        assert!(validate_plan_id("phase1_install-b9s_01").is_ok());
        assert!(validate_plan_id("").is_err());
        assert!(validate_plan_id("../evil").is_err());
        assert!(validate_plan_id(&"a".repeat(65)).is_err());
        assert!(validate_plan_id("plan with spaces").is_err());

        for protected in [
            "_aura",
            "_pico",
            "_aura/p",
            "_aura/p/owner001",
            "_aura/saves",
            "_aura/saves/slot1",
            "_aura/quarantine",
            "_aura/state",
            "_aura/profiles",
            "_aura/profiles/profiles.json",
            "_pico/saves",
            "_pico/saves/Mario.sav",
            "saves",
            "saves/Mario",
            "checkpoint",
            "3ds/Checkpoint",
            "3ds/Checkpoint/saves/Zelda",
            "misc/saves/data",
            "Pokemon.sav",
            "_nds/Mario.SAV",
        ] {
            assert!(
                validate_safe_delete_path(protected).is_err(),
                "expected {protected} to be protected"
            );
        }

        let id0 = "a9def58231467d96fef0909d6ea9986d";
        let id1 = "0123456789abcdef0123456789abcdef";
        for ok_ext in [
            "00000082", "0000008f", "00000098", "000000A1", "000000a9", "000000B1",
        ] {
            let p = format!("Nintendo 3DS/{id0}/{id1}/extdata/00000000/{ok_ext}");
            assert!(validate_safe_delete_path(&p).is_ok(), "expected {p} allowed");
        }
        // Non-HOME-Menu extdata ID must be rejected
        let game_ext = format!("Nintendo 3DS/{id0}/{id1}/extdata/00000000/000014d1");
        assert!(validate_safe_delete_path(&game_ext).is_err());
    }
}
