use crate::error::{CoreError, ErrorCode};
use crate::schema::RgbColorDoc;
use crate::verify::{validate_rel_path, validate_save_tree_rel_path_raw};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub const PROFILES_SCHEMA_VERSION: u32 = 1;
pub const FAVORITES_SCHEMA_VERSION: u32 = 1;
pub const PLAYTIME_SCHEMA_VERSION: u32 = 1;
pub const MAX_APPLIED_PLAYTIME_SESSIONS: usize = 64;
pub const MAX_AVATAR_ID: u8 = 11;
pub const MAX_PROFILES: usize = 8;
pub const AURA_KEY_SDK_SOFT_RESET: u16 = 0x030C; // L | R | START | SELECT
pub const AURA_KEY_SLIPPERSTREE_RTS_A: u16 = 0x0381; // L | R | DOWN | A
pub const AURA_KEY_SLIPPERSTREE_RTS_B: u16 = 0x0382; // L | R | DOWN | B
pub const AURA_DEFAULT_QUICK_RETURN: u16 = 0x0B80; // L | R | DOWN | Y

pub const PROFILES_MANIFEST_REL: &str = "_aura/profiles/profiles.json";
pub const PROFILE_QUARANTINE_REL: &str = "_aura/profiles/.quarantine";
pub const ACTIVE_SAVE_OWNER_REL: &str = "_aura/profiles/active_save_owner.json";
pub const PROFILE_SWAP_JOURNAL_REL: &str = "_aura/profiles/.swap_journal.json";
pub const PROFILE_DELETE_JOURNAL_REL: &str = "_aura/profiles/.pending_delete.json";
pub const PENDING_QUARANTINE_RECONCILE_REL: &str =
    "_aura/profiles/.pending_quarantine_reconcile.json";
pub const MAX_ACTIVE_SAVE_OWNERS_BYTES: u64 = 4 * 1024 * 1024;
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
#[serde(rename_all = "camelCase")]
pub struct ActiveSaveOwnerRecord {
    #[serde(alias = "title_id_hex", alias = "titleId", alias = "title_id")]
    pub title_id_hex: String,
    #[serde(alias = "owner_uid", alias = "uid8", alias = "uid")]
    pub owner_uid: String,
    #[serde(default, alias = "sha256_hex", alias = "sha256")]
    pub sha256_hex: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSwapJournal {
    #[serde(alias = "schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub state: String,
    pub phase: String,
    #[serde(alias = "title_id_hex", alias = "titleId", alias = "title_id")]
    pub title_id_hex: String,
    #[serde(alias = "media_type")]
    pub media_type: u8,
    #[serde(alias = "from_uid", alias = "fromUid8", alias = "from_uid8")]
    pub from_uid: String,
    #[serde(alias = "to_uid", alias = "toUid8", alias = "to_uid8")]
    pub to_uid: String,
    #[serde(alias = "outgoing_sha256")]
    pub outgoing_sha256: String,
    #[serde(alias = "incoming_sha256")]
    pub incoming_sha256: String,
    #[serde(alias = "file_count")]
    pub file_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingProfileDeleteJournal {
    pub schema_version: u32,
    pub uid8: String,
    pub phase: String,
    #[serde(default)]
    pub quarantine_dir: Option<String>,
    pub created_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuarantineReconcileEntry {
    pub title_id_hex: String,
    pub assigned_uid: String,
    pub sha256: String,
    pub quarantine_dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingQuarantineReconcileDoc {
    pub schema_version: u32,
    pub entries: Vec<PendingQuarantineReconcileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveTreeEntry {
    pub rel_path: String,
    pub is_dir: bool,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSnapshotManifest {
    pub schema_version: u32,
    pub title_id_hex: String,
    pub file_count: u32,
    pub dir_count: u32,
    pub total_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantinedSaveEntry {
    pub dir_name: String,
    pub rel_path: String,
    pub title_id_hex: String,
    pub timestamp: String,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInventoryItem {
    pub profile: UserProfile,
    pub playtime_entries: usize,
    #[serde(default)]
    pub playtime: Vec<ProfilePlaytimeEntry>,
    #[serde(default)]
    pub minutes_only: bool,
    pub nds_save_count: usize,
    pub ctr_save_count: usize,
    pub ctr_3ds_save_count: usize,
    pub ctr_3ds_title_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfilesInventory {
    pub card_path: String,
    pub manifest_exists: bool,
    pub manifest: ProfilesManifest,
    pub items: Vec<ProfileInventoryItem>,
    pub ignored_apple_double_count: usize,
    pub warnings: Vec<String>,
    #[serde(rename = "active3dsOwners")]
    pub active_3ds_owners: Vec<ActiveSaveOwnerRecord>,
    #[serde(rename = "pendingSwapJournal")]
    pub pending_swap_journal: Option<PendingSwapJournal>,
    #[serde(rename = "quarantinedSaves")]
    pub quarantined_saves: Vec<QuarantinedSaveEntry>,
    #[serde(default, rename = "pendingQuarantineReconcile")]
    pub pending_quarantine_reconcile: Vec<PendingQuarantineReconcileEntry>,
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

/// Validates non-colliding QuickReturn, IGM, and RTS hotkeys across Pico-Loader forks,
/// matching `aura_validate_hotkey_set` in `aura-core/include/aura/aura_hotkeys.h` bit-for-bit.
pub fn validate_hotkey_set(quick_return: u16, igm: u16, rts: u16) -> Result<(), CoreError> {
    const VALID_MASK: u16 = 0x0FFF;
    if (quick_return & !VALID_MASK) != 0 || (igm & !VALID_MASK) != 0 || (rts & !VALID_MASK) != 0 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Hotkey bitmask uses unsupported key bits",
        ));
    }

    if (quick_return != 0 && quick_return.count_ones() < 2)
        || (igm != 0 && igm.count_ones() < 2)
        || (rts != 0 && rts.count_ones() < 2)
    {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Hotkeys require at least 2 simultaneous buttons",
        ));
    }

    if quick_return == AURA_KEY_SDK_SOFT_RESET
        || igm == AURA_KEY_SDK_SOFT_RESET
        || rts == AURA_KEY_SDK_SOFT_RESET
    {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Combo collides with SDK Soft Reset (L+R+START+SELECT)",
        ));
    }

    if (quick_return != 0 && igm != 0 && quick_return == igm)
        || (quick_return != 0 && rts != 0 && quick_return == rts)
        || (igm != 0 && rts != 0 && igm == rts)
    {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Duplicate hotkey combo across QuickReturn / IGM / RTS",
        ));
    }

    if quick_return == AURA_KEY_SLIPPERSTREE_RTS_A
        || quick_return == AURA_KEY_SLIPPERSTREE_RTS_B
        || igm == AURA_KEY_SLIPPERSTREE_RTS_A
        || igm == AURA_KEY_SLIPPERSTREE_RTS_B
    {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Combo conflicts with slipperstree RTS (L+R+Down+A/B)",
        ));
    }

    Ok(())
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

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut cut = max_bytes;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    &s[..cut]
}

fn sanitize_theme_or_fx_id(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(48));
    for &b in raw.as_bytes() {
        if out.len() >= 48 {
            break;
        }
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
            out.push(b as char);
        }
    }
    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

/// Normalizes profile fields to canonical bounds and returns diagnostic warnings
/// whenever invalid/reserved fields (such as `0x030C` SDK Soft Reset hotkeys) are reset (`P2-11`).
pub fn clamp_user_profile_with_warnings(p: &mut UserProfile) -> Vec<String> {
    let mut warnings = Vec::new();
    p.uid8 = sanitize_uid8(&p.uid8);

    let cleaned: String = p
        .display_name
        .chars()
        .map(|ch| {
            let code = ch as u32;
            if code < 0x20 || code == 0x7F {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(' ');
    let truncated = truncate_utf8_bytes(trimmed, 24).trim_end_matches(' ');
    if truncated.is_empty() {
        p.display_name = if p.is_owner {
            "Owner".into()
        } else {
            "Player".into()
        };
    } else {
        p.display_name = truncated.to_string();
    }

    p.avatar_id %= 12;
    if !is_valid_kid_lock_pin(&p.pin_combo) {
        warnings.push(format!(
            "Profile '{}' had invalid kid-lock PIN; cleared PIN.",
            p.uid8
        ));
    }
    p.pin_combo = validate_kid_lock_pin(&p.pin_combo).unwrap_or_default();
    p.theme_id = sanitize_theme_or_fx_id(&p.theme_id, "sakura");
    p.backdrop_fx_id = sanitize_theme_or_fx_id(&p.backdrop_fx_id, "prism-rays");
    if p.language_override < -1 || p.language_override > 5 {
        warnings.push(format!(
            "Profile '{}' had out-of-range languageOverride ({}); reset to Auto (-1).",
            p.uid8, p.language_override
        ));
        p.language_override = -1;
    }
    let raw_combo = p.exit_combo_keys;
    let masked_combo = raw_combo & 0x0FFF;
    if raw_combo != masked_combo {
        warnings.push(format!(
            "Profile '{}' exitComboKeys 0x{raw_combo:04X} had unsupported bits; masked to 0x{masked_combo:04X}.",
            p.uid8
        ));
    }
    p.exit_combo_keys = masked_combo;
    if p.exit_combo_keys == 0 {
        warnings.push(format!(
            "Profile '{}' exitComboKeys was empty (0x0000); reset to default QuickReturn (0x{AURA_DEFAULT_QUICK_RETURN:04X}).",
            p.uid8
        ));
        p.exit_combo_keys = AURA_DEFAULT_QUICK_RETURN;
    } else if let Err(err) = validate_hotkey_set(p.exit_combo_keys, 0, 0) {
        warnings.push(format!(
            "Profile '{}' exitComboKeys 0x{:04X} rejected ({}); reset to default QuickReturn (0x{AURA_DEFAULT_QUICK_RETURN:04X}).",
            p.uid8, p.exit_combo_keys, err.message
        ));
        p.exit_combo_keys = AURA_DEFAULT_QUICK_RETURN;
    }
    warnings
}

pub fn clamp_user_profile(p: &mut UserProfile) {
    let _ = clamp_user_profile_with_warnings(p);
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileFavoritesDoc {
    pub schema_version: u32,
    pub uid8: String,
    pub keys: Vec<String>,
}

fn push_unique_nonempty(out: &mut Vec<String>, candidate: String) {
    if !candidate.is_empty() && !out.iter().any(|existing| existing == &candidate) {
        out.push(candidate);
    }
}

/// Parses both legacy bare JSON array (`["/roms/nds/A.nds", ...]`) and canonical
/// `{ "schemaVersion": 1, "uid8": "...", "keys": [...] }` formats.
pub fn parse_profile_favorites_json(raw: &str) -> Result<Vec<String>, CoreError> {
    let val: serde_json::Value = serde_json::from_str(raw).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid favorites.json format: {e}"),
        )
    })?;

    let mut keys = Vec::new();
    match val {
        serde_json::Value::Array(arr) => {
            for item in arr {
                let s = item.as_str().ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::Serialization,
                        "favorites.json array entries must be strings.",
                    )
                })?;
                push_unique_nonempty(&mut keys, s.to_string());
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(sv) = map.get("schemaVersion") {
                let v = sv.as_u64().ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::Serialization,
                        "favorites.json schemaVersion must be a positive integer.",
                    )
                })?;
                if v != u64::from(FAVORITES_SCHEMA_VERSION) {
                    return Err(CoreError::new(
                        ErrorCode::Serialization,
                        format!("Unsupported favorites schemaVersion {v} (expected {FAVORITES_SCHEMA_VERSION})."),
                    ));
                }
            }
            let arr = map
                .get("keys")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::Serialization,
                        "favorites.json object must contain a 'keys' array.",
                    )
                })?;
            for item in arr {
                let s = item.as_str().ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::Serialization,
                        "favorites.json 'keys' entries must be strings.",
                    )
                })?;
                push_unique_nonempty(&mut keys, s.to_string());
            }
        }
        _ => {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                "favorites.json must be a JSON object or array.",
            ));
        }
    }
    Ok(keys)
}

/// Serializes canonical `{ "schemaVersion": 1, "uid8": "...", "keys": [...] }` favorites JSON.
pub fn serialize_profile_favorites_json(uid8: &str, keys: &[String]) -> Result<String, CoreError> {
    let mut unique = Vec::with_capacity(keys.len());
    for k in keys {
        push_unique_nonempty(&mut unique, k.clone());
    }
    let doc = ProfileFavoritesDoc {
        schema_version: FAVORITES_SCHEMA_VERSION,
        uid8: sanitize_uid8(uid8),
        keys: unique,
    };
    serde_json::to_string_pretty(&doc).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Failed serializing favorites.json: {e}"),
        )
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePlaytimeEntry {
    #[serde(alias = "gameCode", alias = "code")]
    pub id: String,
    #[serde(default)]
    pub play_count: u32,
    #[serde(default, alias = "minutes")]
    pub play_minutes: u32,
}

fn default_playtime_schema_version() -> u32 {
    PLAYTIME_SCHEMA_VERSION
}

fn default_owner_uid8() -> String {
    "owner001".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePlaytimeDoc {
    #[serde(default = "default_playtime_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_owner_uid8")]
    pub uid8: String,
    #[serde(default)]
    pub applied_sessions: Vec<String>,
    pub entries: Vec<ProfilePlaytimeEntry>,
}

impl Default for ProfilePlaytimeDoc {
    fn default() -> Self {
        Self {
            schema_version: PLAYTIME_SCHEMA_VERSION,
            uid8: default_owner_uid8(),
            applied_sessions: Vec::new(),
            entries: Vec::new(),
        }
    }
}

/// Parses canonical `playtime.json` (`{ "schemaVersion": 1, "uid8": "...", "appliedSessions": [...], "entries": [...] }`)
/// or legacy map layout (`{ "AMCE": 15 }`).
pub fn parse_profile_playtime_json(raw: &str) -> Result<ProfilePlaytimeDoc, CoreError> {
    let val: serde_json::Value = serde_json::from_str(raw).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid playtime.json format: {e}"),
        )
    })?;
    let obj = val.as_object().ok_or_else(|| {
        CoreError::new(
            ErrorCode::Serialization,
            "playtime.json must be a JSON object.",
        )
    })?;

    if obj.contains_key("entries") {
        let mut doc: ProfilePlaytimeDoc = serde_json::from_value(val).map_err(|e| {
            CoreError::new(
                ErrorCode::Serialization,
                format!("Invalid playtime.json fields: {e}"),
            )
        })?;
        if doc.schema_version < 1 {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!("Unsupported playtime schemaVersion {}", doc.schema_version),
            ));
        }
        doc.uid8 = sanitize_uid8(&doc.uid8);
        let mut dedup_sessions = Vec::with_capacity(doc.applied_sessions.len());
        for sid in doc.applied_sessions {
            push_unique_nonempty(&mut dedup_sessions, sid);
        }
        doc.applied_sessions = dedup_sessions;
        doc.entries.retain(|e| !e.id.is_empty());
        return Ok(doc);
    }

    // Legacy flat key->minutes JSON object (e.g. `{"AMCE": 15}`)
    let mut entries = Vec::new();
    for (k, v) in obj {
        if matches!(k.as_str(), "schemaVersion" | "uid8" | "appliedSessions") {
            continue;
        }
        let mins = v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| {
            CoreError::new(
                ErrorCode::Serialization,
                format!("Invalid legacy playtime.json minutes for '{k}'"),
            )
        })?;
        if !k.is_empty() {
            entries.push(ProfilePlaytimeEntry {
                id: k.clone(),
                play_count: if mins > 0 { 1 } else { 0 },
                play_minutes: mins,
            });
        }
    }
    Ok(ProfilePlaytimeDoc {
        schema_version: PLAYTIME_SCHEMA_VERSION,
        uid8: obj
            .get("uid8")
            .and_then(|v| v.as_str())
            .map(sanitize_uid8)
            .unwrap_or_else(default_owner_uid8),
        applied_sessions: Vec::new(),
        entries,
    })
}

/// Parses legacy `playtime.txt` (`<CODE>=<MINUTES>`) without 32 KiB truncation.
pub fn parse_legacy_playtime_txt(raw: &str, uid8: &str) -> ProfilePlaytimeDoc {
    let mut doc = ProfilePlaytimeDoc {
        schema_version: PLAYTIME_SCHEMA_VERSION,
        uid8: sanitize_uid8(uid8),
        applied_sessions: Vec::new(),
        entries: Vec::new(),
    };
    for raw_line in raw.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((code_part, val_part)) = line.split_once('=') else {
            continue;
        };
        let code = code_part.trim();
        if code.is_empty() {
            continue;
        }
        let mins: u32 = val_part.trim().parse::<u32>().unwrap_or(0);
        if let Some(existing) = doc.entries.iter_mut().find(|e| e.id == code) {
            existing.play_minutes = existing.play_minutes.max(mins);
        } else {
            doc.entries.push(ProfilePlaytimeEntry {
                id: code.to_string(),
                play_count: if mins > 0 { 1 } else { 0 },
                play_minutes: mins,
            });
        }
    }
    doc
}

pub fn credit_playtime_session_idempotent(
    doc: &mut ProfilePlaytimeDoc,
    id: &str,
    add_minutes: u32,
    session_id: &str,
) -> bool {
    if id.is_empty() {
        return false;
    }
    if !session_id.is_empty() && doc.applied_sessions.iter().any(|s| s == session_id) {
        return false;
    }
    if let Some(entry) = doc.entries.iter_mut().find(|e| e.id == id) {
        entry.play_count = entry.play_count.saturating_add(1);
        entry.play_minutes = entry.play_minutes.saturating_add(add_minutes);
    } else {
        doc.entries.push(ProfilePlaytimeEntry {
            id: id.to_string(),
            play_count: 1,
            play_minutes: add_minutes,
        });
    }
    if !session_id.is_empty() {
        doc.applied_sessions.push(session_id.to_string());
        if doc.applied_sessions.len() > MAX_APPLIED_PLAYTIME_SESSIONS {
            let excess = doc.applied_sessions.len() - MAX_APPLIED_PLAYTIME_SESSIONS;
            doc.applied_sessions.drain(..excess);
        }
    }
    true
}

pub fn lookup_playtime_minutes(doc: &ProfilePlaytimeDoc, id: &str) -> u32 {
    doc.entries
        .iter()
        .find(|e| e.id == id)
        .map(|e| e.play_minutes)
        .unwrap_or(0)
}

/// Serializes canonical `playtime.json` preserving all entries.
pub fn serialize_profile_playtime_json(doc: &ProfilePlaytimeDoc) -> Result<String, CoreError> {
    let clean = ProfilePlaytimeDoc {
        schema_version: PLAYTIME_SCHEMA_VERSION,
        uid8: sanitize_uid8(&doc.uid8),
        applied_sessions: doc.applied_sessions.clone(),
        entries: doc
            .entries
            .iter()
            .filter(|e| !e.id.is_empty() && !(e.play_count == 0 && e.play_minutes == 0))
            .cloned()
            .collect(),
    };
    serde_json::to_string_pretty(&clean).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Failed serializing playtime.json: {e}"),
        )
    })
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

/// Maximum canonicalized ROM path length in bytes (`char canon[512]` in `aura_resolve_save.h`).
pub const MAX_CANON_ROM_PATH_BYTES: usize = 511;

/// Canonicalizes a DS ROM path matching `aura_canonicalize_rom_path` in `aura_resolve_save.h` byte-for-byte:
/// strips `sdmc:`/`sd:`/`fat:` (case-insensitive), maps `\` -> `/`, collapses duplicate `//`,
/// guarantees a single leading `/`, trims trailing `/` (except `"/"`), and rejects empty or oversized paths.
pub fn canonicalize_rom_path(raw_path: &str) -> Result<String, CoreError> {
    let stripped = strip_drive_prefix(raw_path);
    if stripped.is_empty() || stripped.contains('\0') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            "ROM path cannot be empty or contain NUL bytes.",
        ));
    }

    let mut out = String::with_capacity(stripped.len().min(MAX_CANON_ROM_PATH_BYTES) + 1);
    out.push('/');
    let mut prev_slash = true;

    for ch in stripped.chars() {
        let mapped = if ch == '\\' { '/' } else { ch };
        if mapped == '/' {
            if prev_slash {
                continue;
            }
            prev_slash = true;
        } else {
            prev_slash = false;
        }
        if out.len() + mapped.len_utf8() > MAX_CANON_ROM_PATH_BYTES {
            return Err(CoreError::new(
                ErrorCode::InvalidPathReference,
                format!(
                    "ROM path exceeds maximum canonical length ({MAX_CANON_ROM_PATH_BYTES} bytes)."
                ),
            ));
        }
        out.push(mapped);
    }

    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    if out.len() <= 1 {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            "ROM path cannot be empty.",
        ));
    }
    Ok(out)
}

fn crc8_bytes(bytes: &[u8]) -> u8 {
    let mut crc: u8 = 0x00;
    for &byte in bytes {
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

/// Deterministic CRC-8 (SMBUS poly 0x07) over canonicalized ROM path bytes,
/// matching `aura_crc8_path` in `aura_resolve_save.h` byte-for-byte.
pub fn crc8_path(raw_path: &str) -> u8 {
    let canon = canonicalize_rom_path(raw_path).ok();
    let bytes: &[u8] = match &canon {
        Some(s) => s.as_bytes(),
        None => strip_drive_prefix(raw_path).as_bytes(),
    };
    crc8_bytes(bytes)
}

/// Deterministic 32-bit FNV-1a digest over canonicalized ROM path bytes,
/// matching `aura_fnv32_path` in `aura_resolve_save.h` byte-for-byte.
pub fn fnv32_path(raw_path: &str) -> u32 {
    let canon = canonicalize_rom_path(raw_path).ok();
    let bytes: &[u8] = match &canon {
        Some(s) => s.as_bytes(),
        None => strip_drive_prefix(raw_path).as_bytes(),
    };
    let mut h: u32 = 2166136261u32;
    for &byte in bytes {
        let ch = if byte == b'\\' { b'/' } else { byte };
        h ^= ch as u32;
        h = h.wrapping_mul(16777619u32);
    }
    h
}

/// Sanitizes a DS/3DS product/game code into pure-ASCII `[A-Z0-9]{4}` padded with `'X'`,
/// stripping an optional `NTR-`/`TWL-`/`CTR-`/`KTR-` prefix (case-insensitive) first,
/// matching `aura_sanitize_gamecode4` in `aura_resolve_save.h`.
pub fn sanitize_gamecode4(raw_code: &str) -> String {
    let bytes = raw_code.as_bytes();
    let rest = if bytes.len() >= 4
        && bytes[3] == b'-'
        && (bytes[..3].eq_ignore_ascii_case(b"NTR")
            || bytes[..3].eq_ignore_ascii_case(b"TWL")
            || bytes[..3].eq_ignore_ascii_case(b"CTR")
            || bytes[..3].eq_ignore_ascii_case(b"KTR"))
    {
        &raw_code[4..]
    } else {
        raw_code
    };

    let mut out = String::with_capacity(4);
    for &b in rest.as_bytes() {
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
/// `aura_resolve_save` / `aura_resolve_ds_slot_save_path` in `aura_resolve_save.h` byte-for-byte.
///
/// - Secondary profiles (`is_owner == false`): pure-ASCII `/_aura/p/<uid8>/nds/<GAMECODE4>_<fnv32_8hex>.sav`
/// - Owner profile (`is_owner == true`): `/<rom_dir>/<rom_stem>.sav` beside the ROM
pub fn resolve_effective_ds_sav_path(
    is_owner: bool,
    uid8: &str,
    game_code4: &str,
    rom_path: &str,
) -> Result<String, CoreError> {
    let canon = canonicalize_rom_path(rom_path)?;
    if !is_owner {
        let clean_uid = sanitize_uid8(uid8);
        let clean_code = sanitize_gamecode4(game_code4);
        let hash32 = fnv32_path(&canon);
        return Ok(format!(
            "/_aura/p/{clean_uid}/nds/{clean_code}_{hash32:08x}.sav"
        ));
    }

    let last_slash = canon.rfind('/');
    let last_dot = canon.rfind('.');
    let base_len = match (last_dot, last_slash) {
        (Some(d), Some(s)) if d > s => d,
        (Some(d), None) => d,
        _ => canon.len(),
    };

    Ok(format!("{}.sav", &canon[..base_len]))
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

/// Resolves a secondary profile's DS `.sav` path relative to card root (without leading `/`),
/// using FNV-32 identity (`_aura/p/<uid8>/nds/<GAMECODE4>_<fnv32_8hex>.sav`).
pub fn resolve_ds_save_rel_path(
    uid8: &str,
    game_code4: &str,
    rom_path: &str,
) -> Result<String, CoreError> {
    resolve_effective_ds_sav_rel_path(false, uid8, game_code4, rom_path)
}

fn raw_prefix4(raw_code: &str) -> String {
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

/// Resolves the legacy v1 CRC-8 DS `.sav` path relative to card root (without leading `/`)
/// (`_aura/p/<uid8>/nds/<GAMECODE4>_<crc8_2hex>.sav`) for conflict discovery & migration.
pub fn resolve_legacy_crc8_ds_sav_rel_path(
    uid8: &str,
    game_code4: &str,
    rom_path: &str,
) -> Result<String, CoreError> {
    let canon = canonicalize_rom_path(rom_path)?;
    let clean_uid = sanitize_uid8(uid8);
    let clean_code = sanitize_gamecode4(game_code4);
    let hash8 = crc8_path(&canon);
    let rel = format!("_aura/p/{clean_uid}/nds/{clean_code}_{hash8:02x}.sav");
    validate_rel_path(&rel)?;
    Ok(rel)
}

/// Enumerates all historical v1 CRC-8 save aliases (`CODE_crcRoot`, `RAW4_crcRoot`,
/// `CODE_crcNoRoot`, `RAW4_crcNoRoot`) deduplicated in priority order, matching
/// `aura_enumerate_legacy_crc8_saves` in `aura_resolve_save.h` (`P0-10`).
pub fn enumerate_legacy_crc8_ds_sav_rel_paths(
    uid8: &str,
    raw_game_code: &str,
    rom_path: &str,
) -> Result<Vec<String>, CoreError> {
    let canon = canonicalize_rom_path(rom_path)?;
    let unrooted = canon.strip_prefix('/').unwrap_or(&canon);
    let unrooted = if unrooted.is_empty() {
        canon.as_str()
    } else {
        unrooted
    };
    let clean_uid = sanitize_uid8(uid8);
    let stripped_code = sanitize_gamecode4(raw_game_code);
    let raw_code = raw_prefix4(raw_game_code);
    let crc_root = crc8_bytes(canon.as_bytes());
    let crc_no_root = crc8_bytes(unrooted.as_bytes());

    let mut out = Vec::new();
    for crc in [crc_root, crc_no_root] {
        for code in [&stripped_code, &raw_code] {
            let rel = format!("_aura/p/{clean_uid}/nds/{code}_{crc:02x}.sav");
            validate_rel_path(&rel)?;
            if !out.contains(&rel) {
                out.push(rel);
            }
        }
    }
    Ok(out)
}

pub fn validate_and_normalize_manifest_with_warnings(
    m: &mut ProfilesManifest,
) -> Result<Vec<String>, CoreError> {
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
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Profiles manifest exceeds maximum of {MAX_PROFILES} profiles (found {}).",
                m.profiles.len()
            ),
        ));
    }

    let mut warnings = Vec::new();
    let mut seen_uids = BTreeSet::new();
    let mut owner_count: usize = 0;
    for p in &mut m.profiles {
        if !is_strict_uid8_token(&p.uid8) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                "Profile uid8 must contain 1–8 ASCII letters or digits.",
            ));
        }
        // Corrupt lock data must never silently become an unlocked profile.
        validate_kid_lock_pin(&p.pin_combo)?;
        warnings.extend(clamp_user_profile_with_warnings(p));
        if p.is_owner {
            owner_count += 1;
        }
        if !seen_uids.insert(p.uid8.clone()) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!("Duplicate profile uid8 '{}' in profiles manifest.", p.uid8),
            ));
        }
    }
    if owner_count != 1 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Profiles manifest must contain strictly 1 owner profile (found {owner_count})."
            ),
        ));
    }

    if !is_strict_uid8_token(&m.active_uid) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Profiles manifest activeUid must contain 1–8 ASCII letters or digits.",
        ));
    }
    m.active_uid = sanitize_uid8(&m.active_uid);
    if !m.profiles.iter().any(|p| p.uid8 == m.active_uid) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Profiles manifest activeUid '{}' does not match any profile.",
                m.active_uid
            ),
        ));
    }
    Ok(warnings)
}

pub fn validate_and_normalize_manifest(m: &mut ProfilesManifest) -> Result<(), CoreError> {
    let _ = validate_and_normalize_manifest_with_warnings(m)?;
    Ok(())
}

pub fn parse_profiles_manifest_with_warnings(
    json: &str,
) -> Result<(ProfilesManifest, Vec<String>), CoreError> {
    let mut manifest: ProfilesManifest = serde_json::from_str(json).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid profiles.json format: {e}"),
        )
    })?;
    let warnings = validate_and_normalize_manifest_with_warnings(&mut manifest)?;
    Ok((manifest, warnings))
}

pub fn parse_profiles_manifest(json: &str) -> Result<ProfilesManifest, CoreError> {
    let (manifest, _) = parse_profiles_manifest_with_warnings(json)?;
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

fn is_staging_dir_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".part") || name.ends_with(".bak") || name.ends_with(".incoming")
}

fn is_valid_title_id_hex(raw: &str) -> bool {
    !raw.is_empty()
        && (raw.len() == 16 || raw.len() == 8)
        && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_strict_hex16_nonzero(raw: &str) -> bool {
    raw.len() == 16
        && raw.bytes().all(|b| b.is_ascii_hexdigit())
        && raw.bytes().any(|b| b != b'0')
}

pub fn is_strict_uid8_token(raw: &str) -> bool {
    !raw.is_empty() && raw.len() <= 8 && raw.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn is_strict_hex64(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_valid_journal_phase(phase: &str) -> bool {
    matches!(
        phase,
        "PREPARING" | "STAGED_A" | "COMMITTING_B" | "COMMITTED_B" | "FINALIZING"
    )
}

/// Parses `<TITLEID>_<TIMESTAMP>` from a `.quarantine/` subdirectory name.
pub fn parse_quarantine_save_dir_name(dir_name: &str) -> Option<(String, String)> {
    if !dir_name.is_ascii() || dir_name.contains('/') || dir_name.contains('\\') {
        return None;
    }
    let (title_part, ts_part) = dir_name.split_once('_')?;
    if !is_valid_title_id_hex(title_part) || ts_part.is_empty() {
        return None;
    }
    Some((title_part.to_ascii_uppercase(), ts_part.to_string()))
}

fn validate_and_normalize_active_owner_record(
    mut rec: ActiveSaveOwnerRecord,
) -> Result<ActiveSaveOwnerRecord, CoreError> {
    if rec.title_id_hex.trim() != rec.title_id_hex || !is_strict_hex16_nonzero(&rec.title_id_hex) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid titleIdHex '{}' in active_save_owner.json (expected 16 non-zero hex digits).",
                rec.title_id_hex
            ),
        ));
    }
    if !is_strict_uid8_token(&rec.owner_uid) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid ownerUid '{}' in active_save_owner.json (expected 1..=8 ASCII alphanumeric chars).",
                rec.owner_uid
            ),
        ));
    }
    if !is_strict_hex64(&rec.sha256_hex) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid sha256 '{}' in active_save_owner.json (expected 64 hex chars).",
                rec.sha256_hex
            ),
        ));
    }
    rec.title_id_hex = rec.title_id_hex.to_ascii_uppercase();
    rec.owner_uid = rec.owner_uid.to_ascii_lowercase();
    rec.sha256_hex = rec.sha256_hex.to_ascii_lowercase();
    Ok(rec)
}

/// Parses and strictly validates `/_aura/profiles/active_save_owner.json` (`R2-05`).
/// Accepts v2 (`schemaVersion: 2, digestVersion: 2, titles: [...]`) and legacy v1
/// (`schemaVersion: 1, titles|owners: [...]` or array of strict records), while rejecting
/// `{}`, invalid `ownerUid`, non-64-hex `sha256`, duplicate `titleIdHex`, or malformed records.
pub fn parse_active_save_owner_manifest(json: &str) -> Result<Vec<ActiveSaveOwnerRecord>, CoreError> {
    if json.len() as u64 > MAX_ACTIVE_SAVE_OWNERS_BYTES {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "active_save_owner.json exceeds {} byte reader limit.",
                MAX_ACTIVE_SAVE_OWNERS_BYTES
            ),
        ));
    }
    let val: serde_json::Value = serde_json::from_str(json).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid active_save_owner.json format: {e}"),
        )
    })?;

    let mut records = Vec::new();
    let parse_entry = |item: &serde_json::Value| -> Result<ActiveSaveOwnerRecord, CoreError> {
        let obj = item.as_object().ok_or_else(|| {
            CoreError::new(
                ErrorCode::Serialization,
                "active_save_owner.json entry must be a JSON object.",
            )
        })?;
        for k in obj.keys() {
            if !matches!(
                k.as_str(),
                "titleIdHex"
                    | "title_id_hex"
                    | "titleId"
                    | "title_id"
                    | "ownerUid"
                    | "owner_uid"
                    | "uid8"
                    | "uid"
                    | "sha256"
                    | "sha256Hex"
                    | "sha256_hex"
            ) {
                return Err(CoreError::new(
                    ErrorCode::Serialization,
                    format!("Unknown field '{k}' in active_save_owner.json record."),
                ));
            }
        }
        let rec: ActiveSaveOwnerRecord = serde_json::from_value(item.clone()).map_err(|e| {
            CoreError::new(
                ErrorCode::Serialization,
                format!("Invalid active_save_owner.json entry: {e}"),
            )
        })?;
        validate_and_normalize_active_owner_record(rec)
    };

    match val {
        serde_json::Value::Array(arr) => {
            for item in &arr {
                records.push(parse_entry(item)?);
            }
        }
        serde_json::Value::Object(map) => {
            let schema_ver = map
                .get("schemaVersion")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::Serialization,
                        "active_save_owner.json missing integer schemaVersion.",
                    )
                })?;
            if schema_ver != 1 && schema_ver != 2 {
                return Err(CoreError::new(
                    ErrorCode::Serialization,
                    format!("Unsupported active_save_owner.json schemaVersion {schema_ver}."),
                ));
            }
            if let Some(dv) = map.get("digestVersion") {
                let dvu = dv.as_u64().ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::Serialization,
                        "active_save_owner.json digestVersion must be an integer.",
                    )
                })?;
                if dvu != 1 && dvu != 2 {
                    return Err(CoreError::new(
                        ErrorCode::Serialization,
                        format!("Unsupported active_save_owner.json digestVersion {dvu}."),
                    ));
                }
            }
            for k in map.keys() {
                if !matches!(
                    k.as_str(),
                    "schemaVersion" | "digestVersion" | "titles" | "owners"
                ) {
                    return Err(CoreError::new(
                        ErrorCode::Serialization,
                        format!("Unknown top-level field '{k}' in active_save_owner.json."),
                    ));
                }
            }
            let arr = map
                .get("titles")
                .or_else(|| map.get("owners"))
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    CoreError::new(
                        ErrorCode::Serialization,
                        "active_save_owner.json missing 'titles' array.",
                    )
                })?;
            if map.contains_key("titles") && map.contains_key("owners") {
                return Err(CoreError::new(
                    ErrorCode::Serialization,
                    "active_save_owner.json cannot contain both 'titles' and 'owners'.",
                ));
            }
            for item in arr {
                records.push(parse_entry(item)?);
            }
        }
        _ => {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                "active_save_owner.json must be a JSON object or array.",
            ));
        }
    }

    let mut seen_tids = BTreeSet::new();
    for rec in &records {
        if !seen_tids.insert(rec.title_id_hex.clone()) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!(
                    "Duplicate titleIdHex '{}' in active_save_owner.json.",
                    rec.title_id_hex
                ),
            ));
        }
    }
    records.sort_by(|a, b| a.title_id_hex.cmp(&b.title_id_hex));
    Ok(records)
}

/// Validates a `PendingSwapJournal` against `aura-core` v2 strict swap journal invariants (`P0-04`).
pub fn validate_swap_journal_strict(journal: &PendingSwapJournal) -> Result<(), CoreError> {
    if journal.schema_version != 2 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Unsupported swap journal schemaVersion {} (expected 2).",
                journal.schema_version
            ),
        ));
    }
    if !journal.state.is_empty() && journal.state != "RESTORING" {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid swap journal state '{}'.", journal.state),
        ));
    }
    if !is_valid_journal_phase(&journal.phase) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid swap journal phase '{}'.", journal.phase),
        ));
    }
    if journal.media_type != 1 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Unsupported swap journal mediaType {} (expected 1).",
                journal.media_type
            ),
        ));
    }
    if !is_strict_hex16_nonzero(&journal.title_id_hex) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid swap journal titleIdHex '{}': expected 16 non-zero hex digits.",
                journal.title_id_hex
            ),
        ));
    }
    if !is_strict_uid8_token(&journal.from_uid) || !is_strict_uid8_token(&journal.to_uid) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid swap journal profile UID ('{}' -> '{}'): expected 1..=8 ASCII alphanumeric chars.",
                journal.from_uid, journal.to_uid
            ),
        ));
    }
    if journal.from_uid.eq_ignore_ascii_case(&journal.to_uid) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Invalid swap journal: fromUid and toUid must differ ('{}').",
                journal.from_uid
            ),
        ));
    }
    if !is_strict_hex64(&journal.outgoing_sha256) || !is_strict_hex64(&journal.incoming_sha256) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            "Invalid swap journal outgoingSha256/incomingSha256 (expected 64 hex chars).",
        ));
    }
    if journal.file_count > 1_000_000 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Swap journal fileCount {} exceeds bounds.", journal.file_count),
        ));
    }
    Ok(())
}

/// Parses and strictly validates `/_aura/profiles/.swap_journal.json` (`P0-04`).
pub fn parse_pending_swap_journal(json: &str) -> Result<PendingSwapJournal, CoreError> {
    let val: serde_json::Value = serde_json::from_str(json).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid .swap_journal.json format: {e}"),
        )
    })?;
    let obj = val.as_object().ok_or_else(|| {
        CoreError::new(
            ErrorCode::Serialization,
            ".swap_journal.json must be a JSON object.",
        )
    })?;
    for k in obj.keys() {
        if !matches!(
            k.as_str(),
            "schemaVersion"
                | "schema_version"
                | "state"
                | "phase"
                | "titleIdHex"
                | "title_id_hex"
                | "titleId"
                | "title_id"
                | "mediaType"
                | "media_type"
                | "fromUid"
                | "from_uid"
                | "fromUid8"
                | "from_uid8"
                | "toUid"
                | "to_uid"
                | "toUid8"
                | "to_uid8"
                | "outgoingSha256"
                | "outgoing_sha256"
                | "incomingSha256"
                | "incoming_sha256"
                | "fileCount"
                | "file_count"
        ) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!("Unknown field '{k}' in .swap_journal.json."),
            ));
        }
    }
    let mut journal: PendingSwapJournal = serde_json::from_value(val).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid .swap_journal.json format: {e}"),
        )
    })?;
    journal.state = journal.state.trim().to_string();
    journal.phase = journal.phase.trim().to_string();
    journal.title_id_hex = journal.title_id_hex.trim().to_ascii_uppercase();
    journal.from_uid = journal.from_uid.trim().to_ascii_lowercase();
    journal.to_uid = journal.to_uid.trim().to_ascii_lowercase();
    journal.outgoing_sha256 = journal.outgoing_sha256.trim().to_ascii_lowercase();
    journal.incoming_sha256 = journal.incoming_sha256.trim().to_ascii_lowercase();
    validate_swap_journal_strict(&journal)?;
    Ok(journal)
}

/// Parses and validates `/_aura/profiles/.pending_delete.json` (`R2-13`).
pub fn parse_pending_profile_delete_journal(
    json: &str,
) -> Result<PendingProfileDeleteJournal, CoreError> {
    let mut doc: PendingProfileDeleteJournal = serde_json::from_str(json).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid .pending_delete.json format: {e}"),
        )
    })?;
    if doc.schema_version != 1 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Unsupported .pending_delete.json schemaVersion {} (expected 1).",
                doc.schema_version
            ),
        ));
    }
    doc.uid8 = doc.uid8.trim().to_ascii_lowercase();
    if !is_strict_uid8_token(&doc.uid8) || doc.uid8 == "owner001" {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid uid8 '{}' in .pending_delete.json.", doc.uid8),
        ));
    }
    if !matches!(
        doc.phase.as_str(),
        "PENDING_MANIFEST" | "MANIFEST_COMMITTED" | "QUARANTINED"
    ) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid phase '{}' in .pending_delete.json.", doc.phase),
        ));
    }
    Ok(doc)
}

/// Validates a parsed v2 3DS save snapshot manifest (`<TITLEID>.meta.json`).
pub fn validate_save_snapshot_manifest(manifest: &SaveSnapshotManifest) -> Result<(), CoreError> {
    if manifest.schema_version != 2 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Unsupported snapshot manifest schemaVersion {} (expected 2).",
                manifest.schema_version
            ),
        ));
    }
    if !is_valid_title_id_hex(&manifest.title_id_hex) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid snapshot manifest titleIdHex '{}'.", manifest.title_id_hex),
        ));
    }
    if manifest.sha256.len() != 64 || !manifest.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid snapshot manifest sha256 '{}'.", manifest.sha256),
        ));
    }
    Ok(())
}

/// Parses and validates `/_aura/profiles/.pending_quarantine_reconcile.json`.
pub fn parse_pending_quarantine_reconcile(
    json: &str,
) -> Result<PendingQuarantineReconcileDoc, CoreError> {
    let mut doc: PendingQuarantineReconcileDoc = serde_json::from_str(json).map_err(|e| {
        CoreError::new(
            ErrorCode::Serialization,
            format!("Invalid .pending_quarantine_reconcile.json format: {e}"),
        )
    })?;
    if doc.schema_version != 1 {
        return Err(CoreError::new(
            ErrorCode::Serialization,
            format!(
                "Unsupported quarantine reconcile schemaVersion {} (expected 1).",
                doc.schema_version
            ),
        ));
    }
    for entry in &mut doc.entries {
        entry.title_id_hex = entry.title_id_hex.trim().to_ascii_uppercase();
        entry.assigned_uid = entry.assigned_uid.trim().to_ascii_lowercase();
        entry.sha256 = entry.sha256.trim().to_ascii_lowercase();
        entry.quarantine_dir = entry.quarantine_dir.trim().to_string();
        if !is_valid_title_id_hex(&entry.title_id_hex) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!(
                    "Invalid titleIdHex '{}' in .pending_quarantine_reconcile.json.",
                    entry.title_id_hex
                ),
            ));
        }
        if !is_strict_uid8_token(&entry.assigned_uid) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!(
                    "Invalid assignedUid '{}' in .pending_quarantine_reconcile.json.",
                    entry.assigned_uid
                ),
            ));
        }
        if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!(
                    "Invalid sha256 '{}' in .pending_quarantine_reconcile.json.",
                    entry.sha256
                ),
            ));
        }
        if entry.quarantine_dir.is_empty() {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                "Empty quarantineDir in .pending_quarantine_reconcile.json.",
            ));
        }
    }
    Ok(doc)
}

/// Computes `aura-core::ComputeSaveFingerprint`-compatible deterministic SHA-256 over sorted
/// `SaveTreeEntry` items:
/// - Dir:  `'D' + rel_path + '\0'`
/// - File: `'F' + rel_path + '\0' + uint64_le_size + bytes`
pub fn compute_3ds_save_tree_sha256(entries: &[SaveTreeEntry]) -> Result<String, CoreError> {
    let mut normalized: Vec<(String, bool, &[u8])> = Vec::with_capacity(entries.len());
    for entry in entries {
        let slashed = entry.rel_path.replace('\\', "/");
        let clean = slashed.trim_start_matches('/');
        validate_save_tree_rel_path_raw(clean)?;
        normalized.push((format!("/{clean}"), entry.is_dir, entry.bytes.as_slice()));
    }
    normalized.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut hasher = Sha256::new();
    for (rel_with_slash, is_dir, bytes) in normalized {
        if is_dir {
            hasher.update(b"D");
            hasher.update(rel_with_slash.as_bytes());
            hasher.update([0u8]);
        } else {
            hasher.update(b"F");
            hasher.update(rel_with_slash.as_bytes());
            hasher.update([0u8]);
            hasher.update((bytes.len() as u64).to_le_bytes());
            hasher.update(bytes);
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

const MAX_3DS_SAVE_FILE_BYTES: u64 = 128 * 1024 * 1024;

struct SaveTreeBudget {
    entries: usize,
    bytes: u64,
}

fn collect_3ds_save_tree_recursive(
    dir: &Path,
    rel_prefix: &str,
    depth: usize,
    out: &mut Vec<SaveTreeEntry>,
    budget: &mut SaveTreeBudget,
) -> Result<(), CoreError> {
    if depth > 12 {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Save tree exceeds maximum depth (12) at {}", dir.display()),
        ));
    }
    let dir_meta = fs::symlink_metadata(dir).map_err(|e| {
        let code = if e.kind() == std::io::ErrorKind::NotFound {
            ErrorCode::NotFound
        } else {
            ErrorCode::Io
        };
        CoreError::new(
            code,
            format!("Failed stat on save directory {}: {e}", dir.display()),
        )
    })?;
    if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!(
                "Save tree path is not a regular directory: {}",
                dir.display()
            ),
        ));
    }

    let entries = fs::read_dir(dir).map_err(|e| {
        CoreError::new(
            ErrorCode::Io,
            format!("Failed reading save directory {}: {e}", dir.display()),
        )
    })?;

    let mut non_ignored_children: usize = 0;
    for ent_res in entries {
        let ent = ent_res.map_err(|e| {
            CoreError::new(
                ErrorCode::Io,
                format!("Directory enumeration error in {}: {e}", dir.display()),
            )
        })?;
        let name = ent.file_name().into_string().map_err(|_| {
            CoreError::new(ErrorCode::InvalidPathReference, "Invalid save filename.")
        })?;
        if is_ignored_fs_entry(&name) {
            continue;
        }
        budget.entries = budget.entries.checked_sub(1).ok_or_else(|| {
            CoreError::new(
                ErrorCode::InvalidPathReference,
                "Too many entries in save tree.",
            )
        })?;
        non_ignored_children += 1;

        let path = ent.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| {
            CoreError::new(
                ErrorCode::Io,
                format!("Failed lstat on save entry {}: {e}", path.display()),
            )
        })?;
        if meta.file_type().is_symlink() {
            return Err(CoreError::new(
                ErrorCode::InvalidPathReference,
                format!("Symlink rejected in save tree: {}", path.display()),
            ));
        }

        let rel = format!("{rel_prefix}/{name}");
        validate_save_tree_rel_path_raw(rel.trim_start_matches('/'))?;

        if meta.is_dir() {
            collect_3ds_save_tree_recursive(&path, &rel, depth + 1, out, budget)?;
        } else if meta.is_file() {
            if meta.len() > MAX_3DS_SAVE_FILE_BYTES {
                return Err(CoreError::new(
                    ErrorCode::InvalidPathReference,
                    format!("Unreasonable save file size at {}", path.display()),
                ));
            }
            budget.bytes = budget.bytes.checked_sub(meta.len()).ok_or_else(|| {
                CoreError::new(
                    ErrorCode::InvalidPathReference,
                    "Save tree exceeds the total size limit.",
                )
            })?;
            use std::io::Read;
            let mut bytes = Vec::with_capacity(meta.len() as usize);
            fs::File::open(&path)
                .and_then(|file| file.take(meta.len() + 1).read_to_end(&mut bytes))
                .map_err(|e| {
                    CoreError::new(
                        ErrorCode::Io,
                        format!("Failed reading save file {}: {e}", path.display()),
                    )
                })?;
            if bytes.len() as u64 != meta.len() {
                return Err(CoreError::new(ErrorCode::Io, "Save changed while reading."));
            }
            out.push(SaveTreeEntry {
                rel_path: rel,
                is_dir: false,
                bytes,
            });
        } else {
            return Err(CoreError::new(
                ErrorCode::InvalidPathReference,
                format!(
                    "Unsupported special file type in save tree: {}",
                    path.display()
                ),
            ));
        }
    }

    if !rel_prefix.is_empty() && non_ignored_children == 0 {
        out.push(SaveTreeEntry {
            rel_path: rel_prefix.to_string(),
            is_dir: true,
            bytes: Vec::new(),
        });
    }
    Ok(())
}

/// Collects all non-ignored save entries (files and empty leaf directories) under `dir`
/// sorted by `(rel_path, is_dir)` and computes their `aura-core`-compatible SHA-256 fingerprint.
pub fn collect_3ds_save_tree(dir: &Path) -> Result<(Vec<SaveTreeEntry>, String), CoreError> {
    let mut entries = Vec::new();
    let mut budget = SaveTreeBudget {
        entries: 8192,
        bytes: 256 * 1024 * 1024,
    };
    collect_3ds_save_tree_recursive(dir, "", 0, &mut entries, &mut budget)?;
    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path).then_with(|| a.is_dir.cmp(&b.is_dir)));
    let digest = compute_3ds_save_tree_sha256(&entries)?;
    Ok((entries, digest))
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

// Match Aura's overlay precedence. Never add a migrated session a second time.
fn player_history(root: &Path, profile: &UserProfile) -> Result<(Vec<ProfilePlaytimeEntry>, bool), String> {
    let dir = root.join("_aura/p").join(&profile.uid8);
    let mut paths = vec![dir.join("playtime.json"), dir.join("playtime.txt")];
    if profile.is_owner {
        paths.extend([root.join("_aura/playtime.txt"), root.join("_aura/playtime.json")]);
    }
    let invalid = || format!("Could not verify play history for {}.", profile.display_name);
    for path in paths {
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(invalid()),
            Ok(m) => m,
        };
        if !meta.is_file() || meta.len() > 262144 ||
            !path.canonicalize().map_err(|_| invalid())?.starts_with(root.canonicalize().map_err(|_| invalid())?) {
            return Err(invalid());
        }
        let text = fs::read_to_string(&path).map_err(|_| invalid())?;
        let (doc, minutes_only) = if path.ends_with("playtime.txt") {
            (parse_legacy_playtime_txt(&text, &profile.uid8), true)
        } else {
            let raw: serde_json::Value = serde_json::from_str(&text).map_err(|_| invalid())?;
            if raw.get("uid8").is_some_and(|id| id.as_str() != Some(&profile.uid8)) {
                return Err(invalid());
            }
            let legacy = raw.get("entries").is_none();
            (parse_profile_playtime_json(&text).map_err(|_| invalid())?, legacy)
        };
        let mut keys = BTreeSet::new();
        let rows = doc.entries.into_iter()
            .filter(|e| keys.insert(e.id.clone()) && (e.play_minutes > 0 || e.play_count > 0))
            .collect();
        return Ok((rows, minutes_only));
    }
    Ok((Vec::new(), false))
}

fn count_files_matching(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    sav_only: bool,
    ignored_apple_double: &mut usize,
) -> usize {
    if depth > max_depth || !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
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

fn count_3ds_save_files_in_profile(
    three_ds_dir: &Path,
    ignored_apple_double: &mut usize,
) -> usize {
    if !three_ds_dir.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(three_ds_dir) else {
        return 0;
    };
    let mut count = 0usize;
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_apple_double_name(&name) {
            *ignored_apple_double += 1;
            continue;
        }
        if is_ignored_fs_entry(&name)
            || is_staging_dir_name(&name)
            || !name.is_ascii()
            || !is_valid_title_id_hex(&name)
        {
            continue;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        count += count_files_matching(&path, 0, 12, false, ignored_apple_double);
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
        if is_ignored_fs_entry(&name) {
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

fn count_clean_files_and_bytes(dir: &Path, depth: usize, max_depth: usize) -> (usize, u64) {
    if depth > max_depth || !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return (0, 0);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut count = 0usize;
    let mut total_bytes = 0u64;
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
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
            let (c, b) = count_clean_files_and_bytes(&path, depth + 1, max_depth);
            count += c;
            total_bytes = total_bytes.saturating_add(b);
        } else if meta.is_file() {
            count += 1;
            total_bytes = total_bytes.saturating_add(meta.len());
        }
    }
    (count, total_bytes)
}

fn scan_profile_3ds_titles(three_ds_dir: &Path) -> Vec<String> {
    if !three_ds_dir.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(three_ds_dir) else {
        return Vec::new();
    };
    let mut titles = BTreeSet::new();
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_ignored_fs_entry(&name)
            || is_staging_dir_name(&name)
            || !name.is_ascii()
            || !is_valid_title_id_hex(&name)
        {
            continue;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let (file_count, _) = count_clean_files_and_bytes(&path, 0, 12);
        if file_count > 0 || collect_3ds_save_tree(&path).is_ok_and(|(e, _)| !e.is_empty()) {
            titles.insert(name.to_ascii_uppercase());
        }
    }
    titles.into_iter().collect()
}

fn scan_quarantined_saves(card_path: &Path) -> Vec<QuarantinedSaveEntry> {
    let quarantine_root = card_path.join(PROFILE_QUARANTINE_REL);
    if !quarantine_root.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&quarantine_root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in entries.flatten() {
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_ignored_fs_entry(&name) || is_staging_dir_name(&name) {
            continue;
        }
        let path = ent.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        // Skip deleted profile directories (which contain profile.json).
        if path.join("profile.json").is_file() {
            continue;
        }
        let Some((title_id_hex, timestamp)) = parse_quarantine_save_dir_name(&name) else {
            continue;
        };
        let (file_count, total_bytes) = count_clean_files_and_bytes(&path, 0, 12);
        out.push(QuarantinedSaveEntry {
            rel_path: format!("{PROFILE_QUARANTINE_REL}/{name}"),
            dir_name: name,
            title_id_hex,
            timestamp,
            file_count,
            total_bytes,
        });
    }
    out.sort_by(|a, b| a.dir_name.cmp(&b.dir_name));
    out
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

    let confined = |rel: &str| {
        crate::verify::resolve_confined_card_path(card_path, rel)
            .map_err(|e| CoreError::new(ErrorCode::InvalidPathReference, e))
    };
    confined(PROFILE_QUARANTINE_REL)?;
    let mut ignored_apple_double_count = 0usize;
    let mut warnings = Vec::new();

    // Count AppleDouble clutter in _aura/profiles and ROM directories.
    count_apple_double_in_dir(&confined("_aura/profiles")?, 0, &mut ignored_apple_double_count);

    let manifest_path = confined(PROFILES_MANIFEST_REL)?;
    let (manifest_exists, manifest) = if manifest_path.is_file() {
        let raw = fs::read_to_string(&manifest_path).map_err(|e| {
            CoreError::new(
                ErrorCode::Io,
                format!("Failed reading {}: {e}", manifest_path.display()),
            )
        })?;
        let (parsed, parse_warnings) = parse_profiles_manifest_with_warnings(&raw)?;
        warnings.extend(parse_warnings);
        (true, parsed)
    } else {
        let bak_path = confined(&format!("{PROFILES_MANIFEST_REL}.bak"))?;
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
            let (parsed, parse_warnings) = parse_profiles_manifest_with_warnings(&raw)?;
            warnings.extend(parse_warnings);
            (true, parsed)
        } else {
            (false, default_profiles_manifest())
        }
    };

    // Owner ROM save directories (scan once if an owner profile is present).
    let mut owner_rom_sav_count = 0usize;
    let mut scanned_owner_roms = false;

    let mut items = Vec::with_capacity(manifest.profiles.len());
    for profile in &manifest.profiles {
        let p_dir = confined(&format!("{PROFILES_ROOT_REL}/{}", profile.uid8))?;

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

        let (playtime, minutes_only) = player_history(card_path, profile).unwrap_or_else(|e| {
            warnings.push(e);
            (Vec::new(), false)
        });

        let mut nds_save_count =
            count_files_matching(&p_dir.join("nds"), 0, 4, true, &mut ignored_apple_double_count);
        if profile.is_owner {
            if !scanned_owner_roms {
                scanned_owner_roms = true;
                owner_rom_sav_count += count_root_savs(card_path, &mut ignored_apple_double_count);
                for rom_dir_name in ["roms", "rom", "Games", "nds"] {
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

        let three_ds_dir = confined(&format!("{PROFILES_ROOT_REL}/{}/3ds", profile.uid8))?;
        let ctr_save_count =
            count_3ds_save_files_in_profile(&three_ds_dir, &mut ignored_apple_double_count);
        let ctr_3ds_title_ids = scan_profile_3ds_titles(&three_ds_dir);
        let ctr_3ds_save_count = ctr_3ds_title_ids.len();

        items.push(ProfileInventoryItem {
            profile: profile.clone(),
            playtime_entries: playtime.len(),
            playtime,
            minutes_only,
            nds_save_count,
            ctr_save_count,
            ctr_3ds_save_count,
            ctr_3ds_title_ids,
        });
    }

    // Parse active 3DS live save owners (/_aura/profiles/active_save_owner.json)
    let active_owner_path = confined(ACTIVE_SAVE_OWNER_REL)?;
    let active_owner_bak = confined(&format!("{ACTIVE_SAVE_OWNER_REL}.bak"))?;
    let active_3ds_owners = if active_owner_path.is_file() {
        match fs::read_to_string(&active_owner_path) {
            Ok(raw) => match parse_active_save_owner_manifest(&raw) {
                Ok(owners) => owners,
                Err(e) => {
                    warnings.push(format!("Failed parsing {ACTIVE_SAVE_OWNER_REL}: {}", e.message));
                    Vec::new()
                }
            },
            Err(e) => {
                warnings.push(format!("Failed reading {ACTIVE_SAVE_OWNER_REL}: {e}"));
                Vec::new()
            }
        }
    } else if active_owner_bak.is_file() {
        warnings.push(
            "active_save_owner.json was missing while active_save_owner.json.bak exists; next write will recover it."
                .into(),
        );
        match fs::read_to_string(&active_owner_bak) {
            Ok(raw) => parse_active_save_owner_manifest(&raw).unwrap_or_else(|e| {
                warnings.push(format!(
                    "Failed parsing {ACTIVE_SAVE_OWNER_REL}.bak: {}",
                    e.message
                ));
                Vec::new()
            }),
            Err(e) => {
                warnings.push(format!("Failed reading {ACTIVE_SAVE_OWNER_REL}.bak: {e}"));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    // Parse pending 3DS swap journal (/_aura/profiles/.swap_journal.json)
    let swap_journal_path = confined(PROFILE_SWAP_JOURNAL_REL)?;
    let pending_swap_journal = if swap_journal_path.is_file() {
        match fs::read_to_string(&swap_journal_path) {
            Ok(raw) => match parse_pending_swap_journal(&raw) {
                Ok(journal) => {
                    let status_label = if journal.phase.is_empty() {
                        journal.state.as_str()
                    } else {
                        journal.phase.as_str()
                    };
                    warnings.push(format!(
                        "Pending 3DS save swap journal detected for title {} (state: {}, {} -> {}).",
                        journal.title_id_hex, status_label, journal.from_uid, journal.to_uid
                    ));
                    Some(journal)
                }
                Err(e) => {
                    warnings.push(format!(
                        "Found malformed or unreadable {PROFILE_SWAP_JOURNAL_REL}: {}",
                        e.message
                    ));
                    None
                }
            },
            Err(e) => {
                warnings.push(format!("Failed reading {PROFILE_SWAP_JOURNAL_REL}: {e}"));
                None
            }
        }
    } else {
        None
    };

    // Scan quarantined 3DS HOME Menu save snapshots (/_aura/profiles/.quarantine/<TITLEID>_<TIMESTAMP>/)
    let quarantined_saves = scan_quarantined_saves(card_path);

    // Parse pending offline quarantine reconciliation intents (/_aura/profiles/.pending_quarantine_reconcile.json)
    let reconcile_path = confined(PENDING_QUARANTINE_RECONCILE_REL)?;
    let pending_quarantine_reconcile = if reconcile_path.is_file() {
        match fs::read_to_string(&reconcile_path) {
            Ok(raw) => match parse_pending_quarantine_reconcile(&raw) {
                Ok(doc) => doc.entries,
                Err(e) => {
                    warnings.push(format!(
                        "Failed parsing {PENDING_QUARANTINE_RECONCILE_REL}: {}",
                        e.message
                    ));
                    Vec::new()
                }
            },
            Err(e) => {
                warnings.push(format!("Failed reading {PENDING_QUARANTINE_RECONCILE_REL}: {e}"));
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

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
        active_3ds_owners,
        pending_swap_journal,
        quarantined_saves,
        pending_quarantine_reconcile,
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
    fn fnv32_and_legacy_crc8_save_paths_match_aura_resolve_save_h_byte_for_byte() {
        // Golden path parity with aura-core/include/aura/aura_resolve_save.h
        let golden_a = resolve_ds_save_rel_path(
            "alice002",
            "NTR-AMCE",
            "/roms/nds/Mario Kart DS.nds",
        )
        .unwrap();
        let golden_b = resolve_effective_ds_sav_rel_path(
            false,
            "alice002",
            "ntr-amce",
            "roms\\nds\\Mario Kart DS.nds",
        )
        .unwrap();
        let golden_c = resolve_effective_ds_sav_path(
            false,
            "alice002",
            "AMCE",
            "sdmc://roms//nds/Mario Kart DS.nds",
        )
        .unwrap();
        assert_eq!(golden_a, "_aura/p/alice002/nds/AMCE_e96525d0.sav");
        assert_eq!(golden_b, "_aura/p/alice002/nds/AMCE_e96525d0.sav");
        assert_eq!(format!("/{golden_a}"), "/_aura/p/alice002/nds/AMCE_e96525d0.sav");
        assert_eq!(golden_c, "/_aura/p/alice002/nds/AMCE_e96525d0.sav");

        // Product code prefixes (NTR-, TWL-, CTR-, KTR-) are stripped case-insensitively before 4-char extraction.
        assert_eq!(sanitize_gamecode4("NTR-AMCE"), "AMCE");
        assert_eq!(sanitize_gamecode4("twl-irbo"), "IRBO");
        assert_eq!(sanitize_gamecode4("ctr-ekjj"), "EKJJ");
        assert_eq!(sanitize_gamecode4("KTR-A1B2"), "A1B2");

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
            "roms//nds\\Electroplankton.nds",
        )
        .unwrap();
        assert_eq!(owner_no_prefix, "/roms/nds/Electroplankton.sav");

        // Mod19 vs Mod20 produce distinct FNV-32 digests without CRC-8 collisions.
        let mod19 = resolve_ds_save_rel_path("p2alice", "ADAJ", "/roms/nds/Mod19.nds").unwrap();
        let mod20 = resolve_ds_save_rel_path("p2alice", "ADAJ", "/roms/nds/Mod20.nds").unwrap();
        assert_ne!(mod19, mod20);
        assert_ne!(
            fnv32_path("/roms/nds/Mod19.nds"),
            fnv32_path("/roms/nds/Mod20.nds")
        );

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

        // Legacy CRC-8 helper preserves SMBUS 0x07 identity for conflict discovery & migration.
        assert_eq!(crc8_path("/roms/nds/Pokemon Diamond (USA).nds"), 0xCB);
        assert_eq!(
            resolve_legacy_crc8_ds_sav_rel_path(
                "p2alice",
                "NTR-ADAJ",
                "roms\\nds\\Pokemon Diamond (USA).nds"
            )
            .unwrap(),
            "_aura/p/p2alice/nds/ADAJ_cb.sav"
        );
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

        // Empty and excessive path lengths are rejected cleanly.
        assert!(canonicalize_rom_path("").is_err());
        assert!(canonicalize_rom_path("sdmc:///").is_err());
        let too_long = format!("/roms/{}.nds", "a".repeat(520));
        assert!(canonicalize_rom_path(&too_long).is_err());
        assert!(resolve_ds_save_rel_path("alice002", "AMCE", &too_long).is_err());
    }

    #[test]
    fn history_uses_one_source_and_keeps_launches_without_minutes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("_aura/p/owner001");
        fs::create_dir_all(&dir).unwrap();
        fs::write(tmp.path().join("_aura/playtime.txt"), "ABC=44").unwrap();
        let data = dir.join("playtime.json");
        fs::write(&data, r#"{"uid8":"owner001","entries":[{"id":"ABC","playCount":2,"playMinutes":0},{"id":"ABC","playCount":2}]}"#).unwrap();
        let (items, legacy) = player_history(tmp.path(), &default_owner_profile()).unwrap();
        assert!(!legacy);
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].play_count,items[0].play_minutes),(2,0));
        fs::write(&data, r#"{"uid8":"other001","entries":[]}"#).unwrap();
        assert!(player_history(tmp.path(), &default_owner_profile()).is_err());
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
        assert_eq!(alice_item.ctr_3ds_save_count, 1);
        assert_eq!(alice_item.ctr_3ds_title_ids, vec!["000EC300".to_string()]);
    }

    #[test]
    fn parses_active_save_owner_and_swap_journal_variants() {
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let sha_c = "c".repeat(64);

        let aura_core_obj = format!(
            r#"{{
                "schemaVersion": 2,
                "digestVersion": 2,
                "titles": [
                    {{ "titleIdHex": "000400000011c400", "ownerUid": "owner001", "sha256": "{sha_a}" }}
                ]
            }}"#
        );
        let parsed_core = parse_active_save_owner_manifest(&aura_core_obj).unwrap();
        assert_eq!(parsed_core.len(), 1);
        assert_eq!(parsed_core[0].title_id_hex, "000400000011C400");
        assert_eq!(parsed_core[0].owner_uid, "owner001");
        assert_eq!(parsed_core[0].sha256_hex, sha_a);

        let owners_obj = format!(
            r#"{{
                "schemaVersion": 1,
                "owners": [
                    {{ "titleIdHex": "00040000001b5000", "ownerUid": "alice002", "sha256Hex": "{}" }}
                ]
            }}"#,
            sha_b.to_ascii_uppercase()
        );
        let parsed_obj = parse_active_save_owner_manifest(&owners_obj).unwrap();
        assert_eq!(parsed_obj.len(), 1);
        assert_eq!(parsed_obj[0].title_id_hex, "00040000001B5000");
        assert_eq!(parsed_obj[0].owner_uid, "alice002");
        assert_eq!(parsed_obj[0].sha256_hex, sha_b);

        let owners_arr = format!(
            r#"[
                {{ "title_id_hex": "0004000000164800", "owner_uid": "owner001", "sha256_hex": "{sha_c}" }}
            ]"#
        );
        let parsed_arr = parse_active_save_owner_manifest(&owners_arr).unwrap();
        assert_eq!(parsed_arr.len(), 1);
        assert_eq!(parsed_arr[0].title_id_hex, "0004000000164800");
        assert_eq!(parsed_arr[0].owner_uid, "owner001");
        assert_eq!(parsed_arr[0].sha256_hex, sha_c);

        // R2-05: Reject {}, malformed records, invalid ownerUid, short sha256, and duplicates
        assert!(parse_active_save_owner_manifest("{}").is_err());
        assert!(parse_active_save_owner_manifest(r#"{"schemaVersion":2}"#).is_err());
        assert!(
            parse_active_save_owner_manifest(&format!(
                r#"{{"schemaVersion":2,"digestVersion":2,"titles":[{{"titleIdHex":"000400000011c400","ownerUid":"bad uid!","sha256":"{sha_a}"}}]}}"#
            ))
            .is_err()
        );
        assert!(
            parse_active_save_owner_manifest(
                r#"{"schemaVersion":2,"digestVersion":2,"titles":[{"titleIdHex":"000400000011c400","ownerUid":"owner001","sha256":"ABCD"}]}"#
            )
            .is_err()
        );

        let journal_json = format!(
            r#"{{
                "schemaVersion": 2,
                "state": "RESTORING",
                "phase": "COMMITTING_B",
                "titleIdHex": "00040000001b5000",
                "mediaType": 1,
                "fromUid": "owner001",
                "toUid": "alice002",
                "outgoingSha256": "{sha_a}",
                "incomingSha256": "{sha_b}",
                "fileCount": 3
            }}"#
        );
        let journal = parse_pending_swap_journal(&journal_json).unwrap();
        assert_eq!(journal.state, "RESTORING");
        assert_eq!(journal.phase, "COMMITTING_B");
        assert_eq!(journal.title_id_hex, "00040000001B5000");
        assert_eq!(journal.from_uid, "owner001");
        assert_eq!(journal.to_uid, "alice002");
        assert_eq!(journal.outgoing_sha256, sha_a);
        assert_eq!(journal.incoming_sha256, sha_b);
        assert_eq!(journal.file_count, 3);
    }

    #[test]
    fn scans_quarantine_and_3ds_phase3_fields_ignoring_apple_double_and_spotlight() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        fs::create_dir_all(root.join("_aura/profiles/.quarantine/00040000001B5000_1734280000/subdir"))
            .unwrap();
        fs::create_dir_all(
            root.join("_aura/profiles/.quarantine/00040000001B5000_1734280000/.Spotlight-V100"),
        )
        .unwrap();
        fs::create_dir_all(root.join("_aura/profiles/.quarantine/._bad")).unwrap();
        fs::create_dir_all(root.join("_aura/profiles/.quarantine/.Spotlight-V100")).unwrap();
        // Deleted profile folder in .quarantine (has profile.json) must NOT show up as a 3DS save
        fs::create_dir_all(root.join("_aura/profiles/.quarantine/deadbeef_1734270000")).unwrap();
        fs::write(
            root.join("_aura/profiles/.quarantine/deadbeef_1734270000/profile.json"),
            "{}",
        )
        .unwrap();

        fs::write(
            root.join("_aura/profiles/.quarantine/00040000001B5000_1734280000/main"),
            b"SAVE_MAIN",
        )
        .unwrap();
        fs::write(
            root.join("_aura/profiles/.quarantine/00040000001B5000_1734280000/subdir/ext.bin"),
            b"EXT",
        )
        .unwrap();
        // Clutter that MUST be ignored in quarantine counts
        fs::write(
            root.join("_aura/profiles/.quarantine/00040000001B5000_1734280000/._main"),
            b"APPLEDOUBLE",
        )
        .unwrap();
        fs::write(
            root.join("_aura/profiles/.quarantine/00040000001B5000_1734280000/.Spotlight-V100/idx"),
            b"SPOTLIGHT",
        )
        .unwrap();

        let sha_owner = "d".repeat(64);
        let sha_out = "e".repeat(64);
        let sha_in = "f".repeat(64);
        fs::write(
            root.join(ACTIVE_SAVE_OWNER_REL),
            format!(
                r#"{{
                    "schemaVersion": 2,
                    "digestVersion": 2,
                    "titles": [
                        {{ "titleIdHex": "00040000001B5000", "ownerUid": "owner001", "sha256": "{sha_owner}" }}
                    ]
                }}"#
            ),
        )
        .unwrap();
        fs::write(
            root.join(PROFILE_SWAP_JOURNAL_REL),
            format!(
                r#"{{
                    "schemaVersion": 2,
                    "state": "RESTORING",
                    "phase": "COMMITTING_B",
                    "titleIdHex": "00040000001B5000",
                    "mediaType": 1,
                    "fromUid": "owner001",
                    "toUid": "alice002",
                    "outgoingSha256": "{sha_out}",
                    "incomingSha256": "{sha_in}",
                    "fileCount": 2
                }}"#
            ),
        )
        .unwrap();

        let inv = inspect_profiles(root).unwrap();
        assert_eq!(inv.active_3ds_owners.len(), 1);
        assert_eq!(inv.active_3ds_owners[0].title_id_hex, "00040000001B5000");
        assert_eq!(inv.active_3ds_owners[0].owner_uid, "owner001");

        let j = inv.pending_swap_journal.as_ref().unwrap();
        assert_eq!(j.state, "RESTORING");
        assert_eq!(j.phase, "COMMITTING_B");
        assert_eq!(j.file_count, 2);

        assert_eq!(inv.quarantined_saves.len(), 1);
        let q = &inv.quarantined_saves[0];
        assert_eq!(q.dir_name, "00040000001B5000_1734280000");
        assert_eq!(
            q.rel_path,
            "_aura/profiles/.quarantine/00040000001B5000_1734280000"
        );
        assert_eq!(q.title_id_hex, "00040000001B5000");
        assert_eq!(q.timestamp, "1734280000");
        assert_eq!(q.file_count, 2);
        assert_eq!(q.total_bytes, 12); // "SAVE_MAIN" (9) + "EXT" (3)
    }

    #[test]
    fn compute_3ds_save_tree_sha256_is_deterministic_and_sorted() {
        let a = vec![
            SaveTreeEntry {
                rel_path: "/b.bin".to_string(),
                is_dir: false,
                bytes: vec![1u8, 2u8],
            },
            SaveTreeEntry {
                rel_path: "/a/main".to_string(),
                is_dir: false,
                bytes: vec![3u8, 4u8, 5u8],
            },
        ];
        let b = vec![
            SaveTreeEntry {
                rel_path: "/a/main".to_string(),
                is_dir: false,
                bytes: vec![3u8, 4u8, 5u8],
            },
            SaveTreeEntry {
                rel_path: "/b.bin".to_string(),
                is_dir: false,
                bytes: vec![1u8, 2u8],
            },
        ];
        let h1 = compute_3ds_save_tree_sha256(&a).unwrap();
        let h2 = compute_3ds_save_tree_sha256(&b).unwrap();
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);

        let mut expected = Sha256::new();
        expected.update(b"F");
        expected.update(b"/a/main");
        expected.update([0u8]);
        expected.update(3u64.to_le_bytes());
        expected.update([3u8, 4u8, 5u8]);
        expected.update(b"F");
        expected.update(b"/b.bin");
        expected.update([0u8]);
        expected.update(2u64.to_le_bytes());
        expected.update([1u8, 2u8]);
        let expected_hex: String = expected
            .finalize()
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect();
        assert_eq!(h1, expected_hex);
    }

    #[test]
    fn golden_3ds_save_tree_parity_matches_aura_core_digest_byte_for_byte() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        fs::create_dir_all(root.join("emptydir")).unwrap();
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(root.join("Café")).unwrap();
        fs::create_dir_all(root.join(".Spotlight-V100")).unwrap();

        fs::write(root.join("zero.bin"), b"").unwrap();
        fs::write(root.join("main.bak"), b"BAK").unwrap();
        fs::write(root.join("sub/slot.part"), b"PART").unwrap();
        fs::write(root.join("Café/data.sav"), b"UNI").unwrap();

        // Host metadata clutter that MUST be ignored
        fs::write(root.join("._main.bak"), b"APPLEDOUBLE").unwrap();
        fs::write(root.join(".Spotlight-V100/idx"), b"SPOTLIGHT").unwrap();
        fs::write(root.join(".DS_Store"), b"DSSTORE").unwrap();

        let (entries, sha256) = collect_3ds_save_tree(root).unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(
            entries,
            vec![
                SaveTreeEntry {
                    rel_path: "/Café/data.sav".into(),
                    is_dir: false,
                    bytes: b"UNI".to_vec(),
                },
                SaveTreeEntry {
                    rel_path: "/emptydir".into(),
                    is_dir: true,
                    bytes: Vec::new(),
                },
                SaveTreeEntry {
                    rel_path: "/main.bak".into(),
                    is_dir: false,
                    bytes: b"BAK".to_vec(),
                },
                SaveTreeEntry {
                    rel_path: "/sub/slot.part".into(),
                    is_dir: false,
                    bytes: b"PART".to_vec(),
                },
                SaveTreeEntry {
                    rel_path: "/zero.bin".into(),
                    is_dir: false,
                    bytes: Vec::new(),
                },
            ]
        );
        assert_eq!(
            sha256,
            "c2f15029c423dfa11ff6d07e5b69dd0b53909c30bf7b24b9217824fae11c28dc"
        );
    }

    #[test]
    fn save_tree_enforces_shared_limits_across_nested_folders() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/main"), b"abcd").unwrap();
        fs::write(root.join("extra"), b"ef").unwrap();
        for (entries, bytes) in [(2, 6), (3, 5)] {
            let mut budget = SaveTreeBudget { entries, bytes };
            assert!(collect_3ds_save_tree_recursive(root, "", 0, &mut vec![], &mut budget).is_err());
        }
        let (files, _) = collect_3ds_save_tree(root).unwrap();
        assert_eq!(files.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn collect_3ds_save_tree_rejects_symlinks_instead_of_skipping() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::write(root.join("main"), b"OK").unwrap();
        std::os::unix::fs::symlink(root.join("main"), root.join("link.sav")).unwrap();
        assert!(collect_3ds_save_tree(root).is_err());
    }

    #[test]
    fn validate_swap_journal_strict_enforces_p0_04_and_inspect_profiles_warns_on_malformed() {
        let sha_a = "1".repeat(64);
        let sha_b = "2".repeat(64);
        let valid_v2 = format!(
            r#"{{
                "schemaVersion": 2,
                "state": "RESTORING",
                "phase": "STAGED_A",
                "titleIdHex": "00040000001b5000",
                "mediaType": 1,
                "fromUid": "owner001",
                "toUid": "alice002",
                "outgoingSha256": "{sha_a}",
                "incomingSha256": "{sha_b}",
                "fileCount": 3
            }}"#
        );
        let parsed = parse_pending_swap_journal(&valid_v2).unwrap();
        assert_eq!(parsed.schema_version, 2);
        assert_eq!(parsed.phase, "STAGED_A");
        assert_eq!(parsed.media_type, 1);
        assert_eq!(parsed.title_id_hex, "00040000001B5000");
        assert_eq!(parsed.outgoing_sha256, sha_a);
        assert_eq!(parsed.incoming_sha256, sha_b);
        validate_swap_journal_strict(&parsed).unwrap();

        // Missing schemaVersion, missing fileCount, or missing digests MUST NOT skip validation
        assert!(
            parse_pending_swap_journal(
                r#"{"state":"RESTORING","titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"alice002"}"#
            )
            .is_err()
        );
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":2,"phase":"STAGED_A","mediaType":1,"titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"alice002","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}"}}"#
            ))
            .is_err()
        );
        assert!(
            parse_pending_swap_journal(
                r#"{"schemaVersion":2,"phase":"STAGED_A","mediaType":1,"titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"alice002","fileCount":1}"#
            )
            .is_err()
        );

        // Reject schemaVersion != 2
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":1,"phase":"STAGED_A","mediaType":1,"titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"alice002","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}","fileCount":1}}"#
            ))
            .is_err()
        );
        // Reject invalid phase
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":2,"phase":"UNKNOWN","mediaType":1,"titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"alice002","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}","fileCount":1}}"#
            ))
            .is_err()
        );
        // Reject mediaType != 1
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":2,"phase":"STAGED_A","mediaType":2,"titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"alice002","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}","fileCount":1}}"#
            ))
            .is_err()
        );
        // Reject non-16-hex or all-zero titleIdHex
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":2,"phase":"STAGED_A","mediaType":1,"titleIdHex":"000EC300","fromUid":"owner001","toUid":"alice002","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}","fileCount":1}}"#
            ))
            .is_err()
        );
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":2,"phase":"STAGED_A","mediaType":1,"titleIdHex":"0000000000000000","fromUid":"owner001","toUid":"alice002","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}","fileCount":1}}"#
            ))
            .is_err()
        );
        // Reject non-ASCII UID and equal UIDs
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":2,"phase":"STAGED_A","mediaType":1,"titleIdHex":"00040000001B5000","fromUid":"ééé","toUid":"alice002","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}","fileCount":1}}"#
            ))
            .is_err()
        );
        assert!(
            parse_pending_swap_journal(&format!(
                r#"{{"schemaVersion":2,"phase":"STAGED_A","mediaType":1,"titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"owner001","outgoingSha256":"{sha_a}","incomingSha256":"{sha_b}","fileCount":1}}"#
            ))
            .is_err()
        );

        // inspect_profiles gracefully warns on malformed .swap_journal.json rather than silently treating as clean
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("_aura/profiles")).unwrap();
        fs::write(
            root.join(PROFILE_SWAP_JOURNAL_REL),
            r#"{"schemaVersion":2,"phase":"INVALID_PHASE","mediaType":1,"titleIdHex":"00040000001B5000","fromUid":"owner001","toUid":"alice002","fileCount":1}"#,
        )
        .unwrap();
        let inv = inspect_profiles(root).unwrap();
        assert!(inv.pending_swap_journal.is_none());
        assert!(
            inv.warnings
                .iter()
                .any(|w| w.contains(".swap_journal.json")),
            "expected warning for malformed swap journal, got: {:?}",
            inv.warnings
        );
    }

    #[test]
    fn clamp_user_profile_utf8_24b_boundary_quotes_backslashes_and_theme_ids_match_aura_core() {
        // 3-byte UTF-8 CJK characters ("あ" = 3 bytes x 9 = 27 bytes -> cuts cleanly at 24 bytes)
        let mut p = default_owner_profile();
        p.display_name = "あああああああああ".into();
        clamp_user_profile(&mut p);
        assert_eq!(p.display_name.len(), 24);
        assert_eq!(p.display_name, "ああああああああ");

        // Unaligned 1 ASCII + 8x "あ" (25 bytes) must back up to byte 22 without splitting UTF-8
        p.display_name = "aああああああああ".into();
        clamp_user_profile(&mut p);
        assert_eq!(p.display_name.len(), 22);
        assert_eq!(p.display_name, "aあああああああ");

        // Control chars (<0x20 / 0x7F) become spaces and are trimmed, while quotes & backslashes survive serde_json round-trip
        p.display_name = " \x01Quote \"A\" \\ B\x7f ".into();
        p.uid8 = "owner001".into();
        p.theme_id = "sakura/light-2026_v1!".into();
        p.backdrop_fx_id = "prism-rays_0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ".into();
        clamp_user_profile(&mut p);
        assert_eq!(p.display_name, "Quote \"A\" \\ B");
        assert_eq!(p.theme_id, "sakuralight-2026_v1");
        assert_eq!(p.backdrop_fx_id.len(), 48);

        let manifest = ProfilesManifest {
            schema_version: PROFILES_SCHEMA_VERSION,
            active_uid: "owner001".into(),
            show_boot_picker: true,
            profiles: vec![p.clone()],
        };
        let raw = serde_json::to_string_pretty(&manifest).unwrap();
        let round_trip = parse_profiles_manifest(&raw).unwrap();
        assert_eq!(round_trip.profiles[0].display_name, "Quote \"A\" \\ B");

        // Invalid/empty theme_id and backdrop_fx_id fall back to canonical defaults
        p.theme_id = "!!!".into();
        p.backdrop_fx_id = "   ".into();
        p.display_name = "\n\t\x7f ".into();
        p.is_owner = false;
        clamp_user_profile(&mut p);
        assert_eq!(p.theme_id, "sakura");
        assert_eq!(p.backdrop_fx_id, "prism-rays");
        assert_eq!(p.display_name, "Player");
    }

    #[test]
    fn manifest_rejects_malformed_identifiers_and_never_clears_a_bad_pin() {
        for uid in ["owner001X", "owner!001", " owner001", "ownér001"] {
            let mut m = default_profiles_manifest();
            m.active_uid = uid.into();
            assert!(validate_and_normalize_manifest(&mut m).is_err());
            m.active_uid = "owner001".into();
            m.profiles[0].uid8 = uid.into();
            assert!(validate_and_normalize_manifest(&mut m).is_err());
        }
        let mut m = default_profiles_manifest();
        m.profiles[0].pin_combo = "UDL!".into();
        assert!(validate_and_normalize_manifest(&mut m).is_err());
        assert_eq!(m.profiles[0].pin_combo, "UDL!");
        m.active_uid = "Al".into();
        m.profiles[0].uid8 = "AL".into();
        m.profiles[0].pin_combo = "udlr".into();
        validate_and_normalize_manifest(&mut m).unwrap();
        assert_eq!(m.active_uid, "al");
        assert_eq!(m.profiles[0].pin_combo, "UDLR");
    }

    #[test]
    fn validate_and_parse_profiles_manifest_rejects_duplicates_owner_count_unknown_active_and_trailing_garbage() {
        // Duplicate UID rejected (including after sanitization)
        let dup_uid = r#"{
            "schemaVersion": 1,
            "activeUid": "owner001",
            "showBootPicker": true,
            "profiles": [
                { "uid8": "owner001", "displayName": "Owner", "avatarId": 0, "accentColor": {"r":255,"g":141,"b":184}, "themeId": "sakura", "backdropFxId": "prism-rays", "isOwner": true },
                { "uid8": "Owner001!", "displayName": "Clone", "avatarId": 1, "accentColor": {"r":108,"g":184,"b":255}, "themeId": "sakura", "backdropFxId": "prism-rays", "isOwner": false }
            ]
        }"#;
        assert!(parse_profiles_manifest(dup_uid).is_err());

        // Zero owners rejected
        let zero_owners = r#"{
            "schemaVersion": 1,
            "activeUid": "alice002",
            "showBootPicker": true,
            "profiles": [
                { "uid8": "alice002", "displayName": "Alice", "avatarId": 1, "accentColor": {"r":108,"g":184,"b":255}, "themeId": "sakura", "backdropFxId": "prism-rays", "isOwner": false }
            ]
        }"#;
        assert!(parse_profiles_manifest(zero_owners).is_err());

        // Two owners rejected
        let two_owners = r#"{
            "schemaVersion": 1,
            "activeUid": "owner001",
            "showBootPicker": true,
            "profiles": [
                { "uid8": "owner001", "displayName": "Owner", "avatarId": 0, "accentColor": {"r":255,"g":141,"b":184}, "themeId": "sakura", "backdropFxId": "prism-rays", "isOwner": true },
                { "uid8": "alice002", "displayName": "Alice", "avatarId": 1, "accentColor": {"r":108,"g":184,"b":255}, "themeId": "sakura", "backdropFxId": "prism-rays", "isOwner": true }
            ]
        }"#;
        assert!(parse_profiles_manifest(two_owners).is_err());

        // Unknown activeUid rejected instead of silently substituting profiles[0]
        let unknown_active = r#"{
            "schemaVersion": 1,
            "activeUid": "ghost999",
            "showBootPicker": true,
            "profiles": [
                { "uid8": "owner001", "displayName": "Owner", "avatarId": 0, "accentColor": {"r":255,"g":141,"b":184}, "themeId": "sakura", "backdropFxId": "prism-rays", "isOwner": true }
            ]
        }"#;
        assert!(parse_profiles_manifest(unknown_active).is_err());

        // Trailing garbage rejected cleanly
        let trailing = r#"{
            "schemaVersion": 1,
            "activeUid": "owner001",
            "showBootPicker": true,
            "profiles": [
                { "uid8": "owner001", "displayName": "Owner", "avatarId": 0, "accentColor": {"r":255,"g":141,"b":184}, "themeId": "sakura", "backdropFxId": "prism-rays", "isOwner": true }
            ]
        }TRAILING"#;
        assert!(parse_profiles_manifest(trailing).is_err());
    }

    #[test]
    fn hotkey_validation_matches_golden_vectors_and_clamps_profile_collisions() {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct HotkeyVector {
            name: String,
            quick_return_mask: u16,
            igm_mask: u16,
            rts_mask: u16,
            valid: bool,
        }
        #[derive(Deserialize)]
        struct HotkeyVectorFile {
            vectors: Vec<HotkeyVector>,
        }

        let raw = include_str!("../../../../aura-core/schemas/golden/hotkey_validation_vectors.json");
        let parsed: HotkeyVectorFile = serde_json::from_str(raw).unwrap();
        assert!(!parsed.vectors.is_empty());
        for v in &parsed.vectors {
            assert_eq!(
                validate_hotkey_set(v.quick_return_mask, v.igm_mask, v.rts_mask).is_ok(),
                v.valid,
                "golden vector '{}' mismatch",
                v.name
            );
        }

        for colliding in [
            AURA_KEY_SDK_SOFT_RESET,
            AURA_KEY_SLIPPERSTREE_RTS_A,
            AURA_KEY_SLIPPERSTREE_RTS_B,
            0x0001,
            0x0000,
        ] {
            let mut p = default_owner_profile();
            p.exit_combo_keys = colliding;
            let warns = clamp_user_profile_with_warnings(&mut p);
            assert!(!warns.is_empty(), "expected warning when resetting 0x{colliding:04X}");
            assert_eq!(p.exit_combo_keys, AURA_DEFAULT_QUICK_RETURN);
            assert!(validate_hotkey_set(p.exit_combo_keys, 0, 0).is_ok());
        }
    }

    #[test]
    fn r2_core_regressions_over_limit_profiles_legacy_crc8_variants_raw_names_and_hotkey_diagnostics() {
        // P1-09: >8 profiles MUST be rejected cleanly instead of truncated
        let mut profiles = vec![default_owner_profile()];
        for i in 1..=8 {
            let mut p = default_owner_profile();
            p.uid8 = format!("kid0000{i}");
            p.display_name = format!("Kid {i}");
            p.is_owner = false;
            profiles.push(p);
        }
        let mut over_manifest = ProfilesManifest {
            schema_version: PROFILES_SCHEMA_VERSION,
            active_uid: "owner001".into(),
            show_boot_picker: true,
            profiles,
        };
        assert_eq!(over_manifest.profiles.len(), 9);
        assert!(validate_and_normalize_manifest(&mut over_manifest).is_err());

        // P0-10: Enumerate all 4 historical CRC-8 variants for Mario Kart DS
        let aliases = enumerate_legacy_crc8_ds_sav_rel_paths(
            "alice002",
            "NTR-AMCE",
            "/roms/nds/Mario Kart DS.nds",
        )
        .unwrap();
        assert_eq!(
            aliases,
            vec![
                "_aura/p/alice002/nds/AMCE_e9.sav".to_string(),
                "_aura/p/alice002/nds/NTRA_e9.sav".to_string(),
                "_aura/p/alice002/nds/AMCE_71.sav".to_string(),
                "_aura/p/alice002/nds/NTRA_71.sav".to_string(),
            ]
        );

        // P2-08: Leading/trailing whitespace in valid entry names is NOT silently trimmed away
        let spaced = vec![SaveTreeEntry {
            rel_path: "/ spaced.bin".into(),
            is_dir: false,
            bytes: b"ABC".to_vec(),
        }];
        let unspaced = vec![SaveTreeEntry {
            rel_path: "/spaced.bin".into(),
            is_dir: false,
            bytes: b"ABC".to_vec(),
        }];
        assert_ne!(
            compute_3ds_save_tree_sha256(&spaced).unwrap(),
            compute_3ds_save_tree_sha256(&unspaced).unwrap()
        );

        // P2-11: inspect_profiles surfaces diagnostic warning when 0x030C is reset
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("_aura/profiles")).unwrap();
        let mut owner = default_owner_profile();
        owner.exit_combo_keys = AURA_KEY_SDK_SOFT_RESET;
        let m = ProfilesManifest {
            schema_version: PROFILES_SCHEMA_VERSION,
            active_uid: "owner001".into(),
            show_boot_picker: true,
            profiles: vec![owner],
        };
        fs::write(
            root.join(PROFILES_MANIFEST_REL),
            serde_json::to_string_pretty(&m).unwrap(),
        )
        .unwrap();
        let inv = inspect_profiles(root).unwrap();
        assert_eq!(
            inv.manifest.profiles[0].exit_combo_keys,
            AURA_DEFAULT_QUICK_RETURN
        );
        assert!(inv.warnings.iter().any(|w| w.contains("0x030C")));
    }

    #[test]
    fn favorites_and_playtime_round_trip_across_legacy_and_canonical_formats() {
        // Legacy bare JSON array -> canonical object -> round-trip
        let legacy_fav = r#"["/roms/nds/A.nds", "000400000011C400", "/roms/nds/A.nds", ""]"#;
        let fav_keys = parse_profile_favorites_json(legacy_fav).unwrap();
        assert_eq!(
            fav_keys,
            vec!["/roms/nds/A.nds".to_string(), "000400000011C400".to_string()]
        );
        let canon_fav = serialize_profile_favorites_json("Alice!!", &fav_keys).unwrap();
        assert_eq!(parse_profile_favorites_json(&canon_fav).unwrap(), fav_keys);
        assert!(parse_profile_favorites_json(r#"{"schemaVersion":1}"#).is_err());

        // Legacy >32 KiB playtime.txt -> canonical playtime.json -> round-trip & idempotency
        let mut large_txt = String::new();
        for i in 0..4500 {
            large_txt.push_str(&format!("G{}=12\n", 1000 + i));
        }
        assert!(large_txt.len() > 36 * 1024);
        let mut pt_doc = parse_legacy_playtime_txt(&large_txt, "alice002");
        assert_eq!(pt_doc.entries.len(), 4500);
        assert!(credit_playtime_session_idempotent(&mut pt_doc, "AMCE", 15, "sess_01"));
        assert!(!credit_playtime_session_idempotent(&mut pt_doc, "AMCE", 15, "sess_01"));
        assert_eq!(lookup_playtime_minutes(&pt_doc, "AMCE"), 15);
        assert_eq!(lookup_playtime_minutes(&pt_doc, "G5499"), 12);

        let pt_json = serialize_profile_playtime_json(&pt_doc).unwrap();
        let mut round_pt = parse_profile_playtime_json(&pt_json).unwrap();
        assert_eq!(round_pt.entries.len(), 4501);
        assert!(!credit_playtime_session_idempotent(&mut round_pt, "AMCE", 15, "sess_01"));

        // Legacy map playtime.json also parses cleanly
        let legacy_map = parse_profile_playtime_json(r#"{"AMCE": 22}"#).unwrap();
        assert_eq!(lookup_playtime_minutes(&legacy_map, "AMCE"), 22);
    }
}
