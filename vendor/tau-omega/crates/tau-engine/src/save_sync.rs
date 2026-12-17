//! Three-way Cross-Device Save Sync planning and save format normalization (`M3 · v0.9`, `D-029`).
//!
//! Normalizes across raw `.sav`, RetroArch/EverDrive `.srm`, and fixed-size 512 KiB M3 `.0` saves
//! using normalized SHA-256 hashes (never timestamps alone). Pure Rust and `wasm32-wasip1` safe.

use sha2::{Digest, Sha256};

const M3_FIXED_BYTES: usize = 512 * 1024;
const STANDARD_SAVE_SIZES: &[usize] = &[
    512,
    8 * 1024,
    32 * 1024,
    64 * 1024,
    128 * 1024,
    256 * 1024,
    512 * 1024,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SaveFormat {
    #[default]
    RawSav,
    Srm,
    M3Fixed512K,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SaveSyncState {
    InSync,
    CardNewer,
    VaultNewer,
    Conflict,
    CardOnly,
    VaultOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SaveSyncDirection {
    CardToVault,
    VaultToCard,
    Noop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SaveSyncPlan {
    pub state: SaveSyncState,
    pub recommended_direction: SaveSyncDirection,
    pub card_sha256: Option<String>,
    pub vault_sha256: Option<String>,
    pub base_sha256: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub card_bytes: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub vault_bytes: u64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub normalized_bytes: u64,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SaveSyncBaseline {
    pub game_key: String,
    pub target_id: String,
    pub card_key: String,
    pub base_sha256: String,
    pub card_sha256: String,
    pub vault_sha256: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub synced_at: i64,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let digest = h.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Safely trims trailing uniform `0xFF` or `0x00` padding down to the smallest standard chip size
/// that still preserves every non-padding payload byte.
fn trim_m3_padding(bytes: &[u8]) -> Vec<u8> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let last = *bytes.last().unwrap_or(&0xFF);
    if last != 0xFF && last != 0x00 {
        return bytes.to_vec();
    }
    let mut used = bytes.len();
    while used > 0 && bytes[used - 1] == last {
        used -= 1;
    }
    if used == 0 {
        // Pure empty save: keep smallest 8 KiB standard or original if smaller.
        return bytes[..bytes.len().min(8 * 1024)].to_vec();
    }
    let target_len = STANDARD_SAVE_SIZES
        .iter()
        .copied()
        .find(|&sz| sz >= used)
        .unwrap_or(bytes.len())
        .min(bytes.len());
    bytes[..target_len].to_vec()
}

/// Converts save bytes cleanly between Raw `.sav`, `.srm`, and fixed 512 KiB M3 `.0` saves.
pub fn normalize_save_bytes(bytes: &[u8], from: SaveFormat, to: SaveFormat) -> Vec<u8> {
    if from == to {
        return bytes.to_vec();
    }
    let canonical = match from {
        SaveFormat::M3Fixed512K => trim_m3_padding(bytes),
        SaveFormat::RawSav | SaveFormat::Srm => bytes.to_vec(),
    };
    match to {
        SaveFormat::RawSav | SaveFormat::Srm => canonical,
        SaveFormat::M3Fixed512K => {
            if canonical.len() >= M3_FIXED_BYTES {
                canonical[..M3_FIXED_BYTES].to_vec()
            } else {
                let mut padded = Vec::with_capacity(M3_FIXED_BYTES);
                padded.extend_from_slice(&canonical);
                padded.resize(M3_FIXED_BYTES, 0xFF);
                padded
            }
        }
    }
}

/// Computes a deterministic 3-way save sync plan comparing normalized SHA-256 digests.
pub fn plan_three_way_save_sync(
    base_sha256: Option<&str>,
    card_bytes: Option<&[u8]>,
    vault_bytes: Option<&[u8]>,
    card_fmt: SaveFormat,
    vault_fmt: SaveFormat,
) -> SaveSyncPlan {
    let norm_card = card_bytes.map(|b| normalize_save_bytes(b, card_fmt, SaveFormat::RawSav));
    let norm_vault = vault_bytes.map(|b| normalize_save_bytes(b, vault_fmt, SaveFormat::RawSav));

    let card_sha = norm_card.as_deref().map(sha256_hex);
    let vault_sha = norm_vault.as_deref().map(sha256_hex);

    let card_len = card_bytes.map_or(0, |b| b.len() as u64);
    let vault_len = vault_bytes.map_or(0, |b| b.len() as u64);
    let normalized_bytes = norm_card.as_ref().map_or_else(
        || norm_vault.as_ref().map_or(0, |v| v.len() as u64),
        |c| c.len() as u64,
    );

    let (state, recommended_direction, note) = match (card_sha.as_deref(), vault_sha.as_deref(), base_sha256) {
        (None, None, _) => (
            SaveSyncState::InSync,
            SaveSyncDirection::Noop,
            "No save file exists yet on card or in vault.".into(),
        ),
        (Some(_), None, _) => (
            SaveSyncState::CardOnly,
            SaveSyncDirection::CardToVault,
            "Save exists on card only; recommended to back up into Host Vault.".into(),
        ),
        (None, Some(_), _) => (
            SaveSyncState::VaultOnly,
            SaveSyncDirection::VaultToCard,
            "Save exists in Host Vault only; recommended to deploy to card.".into(),
        ),
        (Some(c), Some(v), _) if c == v => (
            SaveSyncState::InSync,
            SaveSyncDirection::Noop,
            "Card and Vault saves match byte-for-byte after format normalization.".into(),
        ),
        (Some(c), Some(_), Some(base)) if c == base => (
            SaveSyncState::VaultNewer,
            SaveSyncDirection::VaultToCard,
            "Vault changed since last sync while card matches baseline.".into(),
        ),
        (Some(_), Some(v), Some(base)) if v == base => (
            SaveSyncState::CardNewer,
            SaveSyncDirection::CardToVault,
            "Card changed since last sync while Vault matches baseline.".into(),
        ),
        (Some(_), Some(_), _) => (
            SaveSyncState::Conflict,
            SaveSyncDirection::Noop,
            "Both card and Vault saves changed independently (or no baseline exists). Pick a direction explicitly."
                .into(),
        ),
    };

    SaveSyncPlan {
        state,
        recommended_direction,
        card_sha256: card_sha,
        vault_sha256: vault_sha,
        base_sha256: base_sha256.map(ToString::to_string),
        card_bytes: card_len,
        vault_bytes: vault_len,
        normalized_bytes,
        note,
    }
}
