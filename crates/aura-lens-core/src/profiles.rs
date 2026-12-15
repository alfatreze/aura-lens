use crate::error::{CoreError, ErrorCode};
use crate::schema::RgbColorDoc;
use crate::verify::validate_rel_path;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub const PROFILES_SCHEMA_VERSION: u32 = 1;
pub const MAX_AVATAR_ID: u8 = 11;
pub const MAX_PROFILES: usize = 8;
pub const AURA_DEFAULT_QUICK_RETURN: u16 = 0x0B80; // L | R | DOWN | Y

pub const PROFILES_MANIFEST_REL: &str = "_aura/profiles/profiles.json";
pub const PROFILE_QUARANTINE_REL: &str = "_aura/profiles/.quarantine";
pub const ACTIVE_SAVE_OWNER_REL: &str = "_aura/profiles/active_save_owner.json";
pub const PROFILE_SWAP_JOURNAL_REL: &str = "_aura/profiles/.swap_journal.json";
pub const LAUNCH_STATE_REL: &str = "_aura/state/launch.json";
pub const PROFILES_ROOT_REL: &str = "_aura/p";

const AVATAR_PRESET_PALETTE: [[u8; 3]; 12] = [
    [255, 141, 184],
    [108, 184, 255],
    [110, 227, 174],
    [255, 197, 107],
    [184, 146, 255],
    [255, 123, 142],
    [99, 220, 232],
    [155, 229, 100],
    [255, 165, 99],
    [240, 130, 215],
    [132, 168, 255],
    [245, 214, 118],
];

fn default_language_override() -> i8 {
    -1
}

fn default_exit_combo_keys() -> u16 {
    AURA_DEFAULT_QUICK_RETURN
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfile {
    pub uid8: String,
    pub display_name: String,
    pub avatar_id: u8,
    pub accent_color: RgbColorDoc,
    #[serde(default)]
    pub pin_combo: String,
    pub theme_id: String,
    pub backdrop_fx_id: String,
    #[serde(default = "default_language_override")]
    pub language_override: i8,
    #[serde(default = "default_exit_combo_keys")]
    pub exit_combo_keys: u16,
    pub is_owner: bool,
}

impl Default for UserProfile {
    fn default() -> Self {
        default_owner_profile()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesManifest {
    pub schema_version: u32,
    pub active_uid: String,
    pub show_boot_picker: bool,
    pub profiles: Vec<UserProfile>,
}

impl Default for ProfilesManifest {
    fn default() -> Self {
        default_profiles_manifest()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInventoryItem {
    pub profile: UserProfile,
    pub playtime_entries: usize,
    pub nds_save_count: usize,
    pub ctr_save_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfilesInventory {
    pub card_path: String,
    pub manifest_exists: bool,
    pub manifest: ProfilesManifest,
    pub items: Vec<ProfileInventoryItem>,
    pub ignored_apple_double_count: usize,
    pub warnings: Vec<String>,
}

pub fn profile_avatar_preset_color(avatar_id: u8) -> RgbColorDoc {
    let [r, g, b] = AVATAR_PRESET_PALETTE[(avatar_id % 12) as usize];
    RgbColorDoc { r, g, b }
}

pub fn default_owner_profile() -> UserProfile {
    UserProfile {
        uid8: "owner001".into(),
        display_name: "Owner".into(),
        avatar_id: 0,
        accent_color: profile_avatar_preset_color(0),
        pin_combo: String::new(),
        theme_id: "sakura".into(),
        backdrop_fx_id: "prism-rays".into(),
        language_override: -1,
        exit_combo_keys: AURA_DEFAULT_QUICK_RETURN,
        is_owner: true,
    }
}

pub fn default_profiles_manifest() -> ProfilesManifest {
    ProfilesManifest {
        schema_version: PROFILES_SCHEMA_VERSION,
        active_uid: "owner001".into(),
        show_boot_picker: true,
        profiles: vec![default_owner_profile()],
    }
}

/// Sanitizes a profile identifier into up to 8 pure-ASCII `[a-z0-9]` characters.
/// Falls back to `"guest001"` when no ASCII alphanumeric characters remain.
pub fn sanitize_uid8(raw: &str) -> String {
    let mut out = String::with_capacity(8);
    for &b in raw.as_bytes() {
        if out.len() >= 8 {
            break;
        }
        if b.is_ascii_lowercase() || b.is_ascii_digit() {
            out.push(b as char);
        } else if b.is_ascii_uppercase() {
            out.push(b.to_ascii_lowercase() as char);
        }
    }
    if out.is_empty() {
        "guest001".into()
    } else {
        out
    }
}

/// Deterministically generates an 8-char pure-ASCII profile UID matching `GenerateProfileUid8`
/// in `aura-core/include/aura/profiles.hpp`.
pub fn generate_uid8(display_name: &str, salt: u32) -> String {
    let mut prefix = String::with_capacity(4);
    for &b in display_name.as_bytes() {
        if prefix.len() >= 4 {
            break;
        }
        if b.is_ascii_alphanumeric() {
            prefix.push(b.to_ascii_lowercase() as char);
        }
    }
    while prefix.len() < 4 {
        prefix.push('p');
    }

    let mut h: u32 = 2166136261u32 ^ salt;
    for &b in display_name.as_bytes() {
        h = (h ^ (b as u32)).wrapping_mul(16777619u32);
    }
    format!("{prefix}{:04x}", h & 0xFFFF)
}

/// Returns true when `pin` is empty (`""`) or exactly 4 characters from `[UDLRABXY]`.
pub fn is_valid_kid_lock_pin(pin: &str) -> bool {
    if pin.is_empty() {
        return true;
    }
    if pin.len() != 4 || !pin.is_ascii() {
        return false;
    }
    pin.bytes().all(|b| {
        matches!(
            b.to_ascii_uppercase(),
            b'U' | b'D' | b'L' | b'R' | b'A' | b'B' | b'X' | b'Y'
        )
    })
}

/// Validates and normalizes a kid-lock PIN combo (`""` or 4 uppercase chars in `[UDLRABXY]`).
pub fn validate_kid_lock_pin(pin: &str) -> Result<String, CoreError> {
    if !is_valid_kid_lock_pin(pin) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Kid-lock PIN must be empty or exactly 4 buttons from [U, D, L, R, A, B, X, Y].",
        ));
    }
    Ok(pin.to_ascii_uppercase())
}

pub fn clamp_user_profile(p: &mut UserProfile) {
    p.uid8 = sanitize_uid8(&p.uid8);

    let mut cleaned_name = String::with_capacity(p.display_name.len().min(24));
    for ch in p.display_name.chars() {
        if cleaned_name.len() >= 24 {
            break;
        }
        let next = if (ch as u32) < 32 || ch == '"' || ch == '\\' {
            ' '
        } else {
            ch
        };
        if cleaned_name.len() + next.len_utf8() > 24 {
            break;
        }
        cleaned_name.push(next);
    }
    if cleaned_name.trim().is_empty() {
        p.display_name = if p.is_owner {
            "Owner".into()
        } else {
            "Player".into()
        };
    } else {
        p.display_name = cleaned_name;
    }

    p.avatar_id %= 12;
    p.pin_combo = validate_kid_lock_pin(&p.pin_combo).unwrap_or_default();
    if p.theme_id.trim().is_empty() {
        p.theme_id = "sakura".into();
    }
    if p.backdrop_fx_id.trim().is_empty() {
        p.backdrop_fx_id = "prism-rays".into();
    }
    if p.language_override < -1 || p.language_override > 5 {
        p.language_override = -1;
    }
    p.exit_combo_keys &= 0x0FFF;
    if p.exit_combo_keys.count_ones() < 2 {
        p.exit_combo_keys = AURA_DEFAULT_QUICK_RETURN;
    }
}

/// Strips `sdmc:`, `sd:`, or `fat:` drive prefixes case-insensitively,
/// matching `aura_strip_drive_prefix` in `aura_resolve_save.h`.
pub fn strip_drive_prefix(raw_path: &str) -> &str {
    let b = raw_path.as_bytes();
    if b.len() >= 5 && b[..5].eq_ignore_ascii_case(b"sdmc:") {
        &raw_path[5..]
    } else if b.len() >= 3 && b[..3].eq_ignore_ascii_case(b"sd:") {
        &raw_path[3..]
    } else if b.len() >= 4 && b[..4].eq_ignore_ascii_case(b"fat:") {
        &raw_path[4..]
    } else {
        raw_path
    }
}

/// Deterministic CRC-8 (SMBUS poly 0x07) over normalized ROM path bytes,
/// matching `aura_crc8_path` in `aura_resolve_save.h` byte-for-byte.
pub fn crc8_path(raw_path: &str) -> u8 {
    let stripped = strip_drive_prefix(raw_path);
    let mut crc: u8 = 0x00;
    for &byte in stripped.as_bytes() {
        let ch = if byte == b'\\' { b'/' } else { byte };
        crc ^= ch;
        for _ in 0..8 {
            if (crc & 0x80) != 0 {
                crc = (crc << 1) ^ 0x07;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Sanitizes a 4-character DS game code into pure-ASCII `[A-Z0-9]{4}` padded with `'X'`,
/// matching `aura_sanitize_gamecode4` in `aura_resolve_save.h`.
pub fn sanitize_gamecode4(raw_code: &str) -> String {
    let mut out = String::with_capacity(4);
    for &b in raw_code.as_bytes() {
        if out.len() >= 4 {
            break;
        }
        if b.is_ascii_digit() || b.is_ascii_uppercase() {
            out.push(b as char);
        } else if b.is_ascii_lowercase() {
            out.push(b.to_ascii_uppercase() as char);
        }
    }
    while out.len() < 4 {
        out.push('X');
    }
    out
}

/// Resolves the effective DS `.sav` path (with leading `/`), matching
/// `aura_resolve_effective_ds_sav_path` in `aura_resolve_save.h` byte-for-byte.
///
/// - Secondary profiles (`is_owner == false`): pure-ASCII `/_aura/p/<uid8>/nds/<GAMECODE4>_<crc8>.sav`
/// - Owner profile (`is_owner == true`): `/<rom_dir>/<rom_stem>.sav` beside the ROM
pub fn resolve_effective_ds_sav_path(
    is_owner: bool,
    uid8: &str,
    game_code4: &str,
    rom_path: &str,
) -> Result<String, CoreError> {
    if !is_owner {
        let clean_uid = sanitize_uid8(uid8);
        let clean_code = sanitize_gamecode4(game_code4);
        let hash8 = crc8_path(rom_path);
        return Ok(format!("/_aura/p/{clean_uid}/nds/{clean_code}_{hash8:02x}.sav"));
    }

    let stripped = strip_drive_prefix(rom_path);
    if stripped.is_empty() {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            "ROM path cannot be empty when resolving owner save path.",
        ));
    }

    let last_slash = stripped.rfind('/');
    let last_dot = stripped.rfind('.');
    let base_len = match (last_dot, last_slash) {
        (Some(d), Some(s)) if d > s => d,
        (Some(d), None) => d,
        _ => stripped.len(),
    };

    let prefix = if stripped.starts_with('/') { "" } else { "/" };
    Ok(format!("{prefix}{}.sav", &stripped[..base_len]))
}

/// Resolves the effective DS `.sav` path relative to card root (without leading `/`)
/// and validates it against path-traversal rules.
pub fn resolve_effective_ds_sav_rel_path(
    is_owner: bool,
    uid8: &str,
    game_code4: &str,
    rom_path: &str,
) -> Result<String, CoreError> {
    let full = resolve_effective_ds_sav_path(is_owner, uid8, game_code4, rom_path)?;
    let rel = full.trim_start_matches('/').to_string();
    validate_rel_path(&rel)?;
    Ok(rel)
}

pub fn validate_and_normalize_manifest(m: &mut ProfilesManifest) -> Result<(), CoreError> {
    if m.schema_version != PROFILES_SCHEMA_VERSION {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Unsupported profiles schemaVersion {} (expected {PROFILES_SCHEMA_VERSION})",
                m.schema_version
            ),
        ));
    }
    if m.profiles.is_empty() {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Profiles manifest cannot have an empty profiles list.",
        ));
    }
    if m.profiles.len() > MAX_PROFILES {
        m.profiles.truncate(MAX_PROFILES);
    }

    let mut seen_uids = BTreeSet::new();
    let mut owner_seen = false;
    for p in &mut m.profiles {
        clamp_user_profile(p);
        if p.is_owner {
            if owner_seen {
                p.is_owner = false;
            } else {
                owner_seen = true;
            }
        }
        if !seen_uids.insert(p.uid8.clone()) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!("Duplicate profile uid8 '{}' in profiles manifest.", p.uid8),
            ));
        }
    }
    if !owner_seen {
        m.profiles[0].is_owner = true;
    }

    m.active_uid = sanitize_uid8(&m.active_uid);
    if !m.profiles.iter().any(|p| p.uid8 == m.active_uid) {
        m.active_uid = m.profiles[0].uid8.clone();
    }
    Ok(())
}

pub fn parse_profiles_manifest(json: &str) -> Result<ProfilesManifest, CoreError> {
    let mut manifest: ProfilesManifest = serde_json::from_str(json).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid profiles.json format: {e}"),
        )
    })?;
    validate_and_normalize_manifest(&mut manifest)?;
    Ok(manifest)
}

fn is_apple_double_name(name: &str) -> bool {
    name.starts_with("._")
}

fn is_ignored_fs_entry(name: &str) -> bool {
    is_apple_double_name(name)
        || name == ".Spotlight-V100"
        || name == ".DS_Store"
        || name == ".Trashes"
        || name == ".fseventsd"
}

fn is_temp_atomic_name(name: &str) -> bool {
    name.ends_with(".part") || name.ends_with(".bak")
}

fn count_apple_double_in_dir(dir: &Path, depth: usize, ignored_apple_double: &mut usize) {
    if depth > 6 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_apple_double_name(&name) {
            *ignored_apple_double += 1;
            continue;
        }
        if is_ignored_fs_entry(&name) {
            continue;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            count_apple_double_in_dir(&path, depth + 1, ignored_apple_double);
        }
    }
}

fn collect_playtime_keys_from_txt(path: &Path, keys: &mut BTreeSet<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((code, _)) = trimmed.split_once('=') {
            let code = code.trim();
            if !code.is_empty() {
                keys.insert(code.to_string());
            }
        }
    }
}

fn collect_playtime_keys_from_json(path: &Path, keys: &mut BTreeSet<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    if let Some(obj) = val.as_object() {
        if let Some(arr) = obj.get("entries").and_then(|v| v.as_array()) {
            for (idx, item) in arr.iter().enumerate() {
                let key = item
                    .get("gameCode")
                    .or_else(|| item.get("code"))
                    .or_else(|| item.get("id"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("entry_{idx}"));
                keys.insert(key);
            }
        } else {
            for k in obj.keys() {
                keys.insert(k.clone());
            }
        }
    } else if let Some(arr) = val.as_array() {
        for (idx, item) in arr.iter().enumerate() {
            let key = item
                .get("gameCode")
                .or_else(|| item.get("code"))
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| format!("entry_{idx}"));
            keys.insert(key);
        }
    }
}

fn count_files_matching(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    sav_only: bool,
    ignored_apple_double: &mut usize,
) -> usize {
    if depth > max_depth || !dir.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0usize;
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_apple_double_name(&name) {
            *ignored_apple_double += 1;
            continue;
        }
        if is_ignored_fs_entry(&name) || is_temp_atomic_name(&name) {
            continue;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            count += count_files_matching(&path, depth + 1, max_depth, sav_only, ignored_apple_double);
        } else if meta.is_file() {
            if sav_only {
                if name.to_ascii_lowercase().ends_with(".sav") {
                    count += 1;
                }
            } else {
                count += 1;
            }
        }
    }
    count
}

fn count_root_savs(card_path: &Path, ignored_apple_double: &mut usize) -> usize {
    let Ok(entries) = fs::read_dir(card_path) else {
        return 0;
    };
    let mut count = 0usize;
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_apple_double_name(&name) {
            *ignored_apple_double += 1;
            continue;
        }
        if is_ignored_fs_entry(&name) || is_temp_atomic_name(&name) {
            continue;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || meta.is_dir() {
            continue;
        }
        if meta.is_file() && name.to_ascii_lowercase().ends_with(".sav") {
            count += 1;
        }
    }
    count
}

/// Inspects Aura multi-user profiles on an SD card, filtering out all `._*` AppleDouble
/// and `.Spotlight-V100` entries everywhere.
pub fn inspect_profiles(card_path: &Path) -> Result<ProfilesInventory, CoreError> {
    if !card_path.is_dir() {
        return Err(CoreError::new(
            ErrorCode::NotFound,
            format!("SD card folder not found: {}", card_path.display()),
        ));
    }

    let mut ignored_apple_double_count = 0usize;
    let mut warnings = Vec::new();

    // Count AppleDouble clutter in _aura/profiles and ROM directories.
    count_apple_double_in_dir(&card_path.join("_aura/profiles"), 0, &mut ignored_apple_double_count);

    let manifest_path = card_path.join(PROFILES_MANIFEST_REL);
    let (manifest_exists, manifest) = if manifest_path.is_file() {
        let raw = fs::read_to_string(&manifest_path).map_err(|e| {
            CoreError::new(
                ErrorCode::Io,
                format!("Failed reading {}: {e}", manifest_path.display()),
            )
        })?;
        (true, parse_profiles_manifest(&raw)?)
    } else {
        let bak_path = card_path.join(format!("{PROFILES_MANIFEST_REL}.bak"));
        if bak_path.is_file() {
            warnings.push(
                "profiles.json was missing while profiles.json.bak exists; next write will recover it."
                    .into(),
            );
            let raw = fs::read_to_string(&bak_path).map_err(|e| {
                CoreError::new(
                    ErrorCode::Io,
                    format!("Failed reading {}: {e}", bak_path.display()),
                )
            })?;
            (true, parse_profiles_manifest(&raw)?)
        } else {
            (false, default_profiles_manifest())
        }
    };

    // Owner ROM save directories (scan once if an owner profile is present).
    let mut owner_rom_sav_count = 0usize;
    let mut scanned_owner_roms = false;

    let mut items = Vec::with_capacity(manifest.profiles.len());
    for profile in &manifest.profiles {
        let p_dir = card_path.join(PROFILES_ROOT_REL).join(&profile.uid8);

        if p_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&p_dir) {
                for ent in entries.flatten() {
                    let name = ent.file_name().to_string_lossy().into_owned();
                    if is_apple_double_name(&name) {
                        ignored_apple_double_count += 1;
                    }
                }
            }
        }

        let mut playtime_keys = BTreeSet::new();
        collect_playtime_keys_from_txt(&p_dir.join("playtime.txt"), &mut playtime_keys);
        collect_playtime_keys_from_json(&p_dir.join("playtime.json"), &mut playtime_keys);
        if profile.is_owner {
            collect_playtime_keys_from_txt(&card_path.join("_aura/playtime.txt"), &mut playtime_keys);
            collect_playtime_keys_from_json(&card_path.join("_aura/playtime.json"), &mut playtime_keys);
        }

        let mut nds_save_count =
            count_files_matching(&p_dir.join("nds"), 0, 4, true, &mut ignored_apple_double_count);
        if profile.is_owner {
            if !scanned_owner_roms {
                scanned_owner_roms = true;
                owner_rom_sav_count += count_root_savs(card_path, &mut ignored_apple_double_count);
                for rom_dir_name in ["roms", "Games"] {
                    owner_rom_sav_count += count_files_matching(
                        &card_path.join(rom_dir_name),
                        0,
                        6,
                        true,
                        &mut ignored_apple_double_count,
                    );
                }
            }
            nds_save_count += owner_rom_sav_count;
        }

        let ctr_save_count =
            count_files_matching(&p_dir.join("3ds"), 0, 4, false, &mut ignored_apple_double_count);

        items.push(ProfileInventoryItem {
            profile: profile.clone(),
            playtime_entries: playtime_keys.len(),
            nds_save_count,
            ctr_save_count,
        });
    }

    if ignored_apple_double_count > 0 {
        warnings.push(format!(
            "Ignored {ignored_apple_double_count} macOS AppleDouble (._*) metadata file(s) during profile scan."
        ));
    }

    Ok(ProfilesInventory {
        card_path: card_path.display().to_string(),
        manifest_exists,
        manifest,
        items,
        ignored_apple_double_count,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sanitize_and_generate_uid8_are_pure_ascii_and_match_aura_core() {
        assert_eq!(sanitize_uid8("Al!ce 2026!!"), "alce2026");
        assert_eq!(sanitize_uid8("ééé!!!"), "guest001");
        assert_eq!(sanitize_uid8(""), "guest001");
        assert_eq!(sanitize_uid8("Owner001Extra"), "owner001");

        let generated = generate_uid8("Abel's Kid!", 42);
        assert_eq!(generated.len(), 8);
        assert!(generated.is_ascii());
        assert_eq!(sanitize_uid8(&generated), generated);
        assert_eq!(generated, generate_uid8("Abel's Kid!", 42));
        assert_ne!(generated, generate_uid8("Abel's Kid!", 43));

        // Short display name pads with 'p'
        let short = generate_uid8("Jo", 0);
        assert!(short.starts_with("jopp"));
        assert_eq!(short.len(), 8);
    }

    #[test]
    fn kid_lock_pin_validation_matches_schema() {
        assert!(is_valid_kid_lock_pin(""));
        assert!(is_valid_kid_lock_pin("UDLR"));
        assert!(is_valid_kid_lock_pin("abxy"));
        assert!(!is_valid_kid_lock_pin("1234"));
        assert!(!is_valid_kid_lock_pin("UDL"));
        assert!(!is_valid_kid_lock_pin("UDLRA"));
        assert!(!is_valid_kid_lock_pin("UDLZ"));

        assert_eq!(validate_kid_lock_pin("udlr").unwrap(), "UDLR");
        assert_eq!(validate_kid_lock_pin("").unwrap(), "");
        assert!(validate_kid_lock_pin("1234").is_err());
    }

    #[test]
    fn crc8_save_path_matches_aura_resolve_save_h_byte_for_byte() {
        // Owner path keeps .sav beside ROM with leading '/' and stripped drive prefix.
        let owner_sav = resolve_effective_ds_sav_path(
            true,
            "owner001",
            "AENE",
            "sdmc:/roms/nds/Electroplankton.nds",
        )
        .unwrap();
        assert_eq!(owner_sav, "/roms/nds/Electroplankton.sav");

        let owner_no_prefix = resolve_effective_ds_sav_path(
            true,
            "owner001",
            "AENE",
            "roms/nds/Electroplankton.nds",
        )
        .unwrap();
        assert_eq!(owner_no_prefix, "/roms/nds/Electroplankton.sav");

        // Secondary profile produces collision-free pure-ASCII path even for Unicode/hack variants.
        let hack_a = resolve_effective_ds_sav_path(
            false,
            "p2alice",
            "ADAJ",
            "/roms/nds/Pokemon Diamond (USA).nds",
        )
        .unwrap();
        let hack_b = resolve_effective_ds_sav_path(
            false,
            "p2alice",
            "ADAJ",
            "/roms/nds/Pokemon Diamond (Hack).nds",
        )
        .unwrap();
        let hack_c = resolve_effective_ds_sav_path(
            false,
            "p2alice",
            "ADAJ",
            "sdmc:/roms/nds/Pokemon Diamond (USA).nds",
        )
        .unwrap();
        let hack_d = resolve_effective_ds_sav_path(
            false,
            "p2alice",
            "ADAJ",
            "fat:\\roms\\nds\\Pokemon Diamond (USA).nds",
        )
        .unwrap();

        assert!(hack_a.starts_with("/_aura/p/p2alice/nds/ADAJ_"));
        assert!(hack_a.ends_with(".sav"));
        assert!(hack_a.is_ascii());
        assert_ne!(hack_a, hack_b);
        assert_eq!(hack_a, hack_c);
        assert_eq!(hack_a, hack_d);

        // Verified SMBUS CRC-8 value for "/roms/nds/Pokemon Diamond (USA).nds"
        assert_eq!(crc8_path("/roms/nds/Pokemon Diamond (USA).nds"), 0xCB);
        assert_eq!(hack_a, "/_aura/p/p2alice/nds/ADAJ_cb.sav");
        assert_eq!(crc8_path(""), 0x00);
        assert_eq!(crc8_path("sdmc:"), 0x00);

        // Non-ASCII ROM name still maps to strictly pure-ASCII secondary save path.
        let unicode_rom_sav = resolve_effective_ds_sav_path(
            false,
            "Al!ce",
            "apa",
            "sd:/roms/nds/Pokémon Émeraude (FR).nds",
        )
        .unwrap();
        assert!(unicode_rom_sav.is_ascii());
        assert!(unicode_rom_sav.starts_with("/_aura/p/alce/nds/APAX_"));
    }

    #[test]
    fn inspect_profiles_ignores_apple_double_and_spotlight_everywhere() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        fs::create_dir_all(root.join("_aura/profiles")).unwrap();
        fs::create_dir_all(root.join("_aura/p/owner001/nds")).unwrap();
        fs::create_dir_all(root.join("_aura/p/alice002/nds")).unwrap();
        fs::create_dir_all(root.join("_aura/p/alice002/3ds/000EC300")).unwrap();
        fs::create_dir_all(root.join("roms/nds")).unwrap();
        fs::create_dir_all(root.join(".Spotlight-V100/Store-V2")).unwrap();
        fs::create_dir_all(root.join("roms/nds/.Spotlight-V100")).unwrap();

        let manifest = ProfilesManifest {
            schema_version: 1,
            active_uid: "alice002".into(),
            show_boot_picker: true,
            profiles: vec![
                default_owner_profile(),
                UserProfile {
                    uid8: "alice002".into(),
                    display_name: "Alice".into(),
                    avatar_id: 3,
                    accent_color: profile_avatar_preset_color(3),
                    pin_combo: "ABXY".into(),
                    theme_id: "sakura-light".into(),
                    backdrop_fx_id: "silk-wave".into(),
                    language_override: 2,
                    exit_combo_keys: AURA_DEFAULT_QUICK_RETURN,
                    is_owner: false,
                },
            ],
        };
        fs::write(
            root.join(PROFILES_MANIFEST_REL),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();

        // Legitimate files
        fs::write(root.join("roms/nds/Mario.sav"), b"OWNER_SAV").unwrap();
        fs::write(root.join("_aura/playtime.txt"), "AMCE=45\nADAE=12\n").unwrap();
        fs::write(root.join("_aura/p/alice002/nds/AMCE_1a.sav"), b"ALICE_SAV").unwrap();
        fs::write(root.join("_aura/p/alice002/3ds/000EC300/save00.bin"), b"CTR_SAV").unwrap();
        fs::write(
            root.join("_aura/p/alice002/playtime.json"),
            r#"{"AMCE": 15}"#,
        )
        .unwrap();

        // AppleDouble and Spotlight clutter that MUST be ignored everywhere
        fs::write(root.join("_aura/profiles/._profiles.json"), b"AD").unwrap();
        fs::write(root.join("roms/nds/._Mario.sav"), b"AD").unwrap();
        fs::write(root.join("_aura/p/alice002/nds/._AMCE_1a.sav"), b"AD").unwrap();
        fs::write(root.join("_aura/p/alice002/3ds/._000EC300"), b"AD").unwrap();
        fs::write(root.join("_aura/p/alice002/3ds/000EC300/._save00.bin"), b"AD").unwrap();
        fs::write(root.join(".Spotlight-V100/Store-V2/index.sav"), b"SPOTLIGHT").unwrap();
        fs::write(root.join("roms/nds/.Spotlight-V100/fake.sav"), b"SPOTLIGHT").unwrap();

        let inv = inspect_profiles(root).unwrap();
        assert!(inv.manifest_exists);
        assert_eq!(inv.items.len(), 2);
        assert_eq!(inv.ignored_apple_double_count, 5);

        let owner_item = &inv.items[0];
        assert_eq!(owner_item.profile.uid8, "owner001");
        assert_eq!(owner_item.playtime_entries, 2);
        assert_eq!(owner_item.nds_save_count, 1);
        assert_eq!(owner_item.ctr_save_count, 0);

        let alice_item = &inv.items[1];
        assert_eq!(alice_item.profile.uid8, "alice002");
        assert_eq!(alice_item.playtime_entries, 1);
        assert_eq!(alice_item.nds_save_count, 1);
        assert_eq!(alice_item.ctr_save_count, 1);
    }
}
