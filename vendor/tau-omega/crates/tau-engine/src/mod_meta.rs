//! Mod & patch lineage metadata domain types and filename helpers (`D-027`, `D-030`).
//!
//! Tracks structured metadata (author, version, category, save & hardware compatibility,
//! RetroAchievements status, source URL) and full patch provenance (base ROM CRC32/SHA-256,
//! applied patch SHA-256, and historical version log) so users can update patches safely.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SaveCompatibility {
    #[default]
    Unknown,
    Compatible,
    MinorOnly,
    NewSaveRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum HardwareCompatibility {
    #[default]
    Untested,
    OriginalHardware,
    EmulatorOnly,
    FlashcartOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum RetroAchievementsStatus {
    #[default]
    Unknown,
    Supported,
    NotSupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PatchHistoryEntry {
    pub version: Option<String>,
    pub patch_name: String,
    pub patch_format: String,
    pub patch_sha256: Option<String>,
    pub output_rel: String,
    pub output_crc32: Option<String>,
    pub output_sha256: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub applied_at_unix: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ModMetadataRecord {
    pub source_id: String,
    pub rel_path: String,
    pub display_name: Option<String>,
    pub category: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    pub release_date: Option<String>,
    pub source_url: Option<String>,
    pub language: Option<String>,
    pub difficulty: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub save_compatibility: SaveCompatibility,
    #[cfg_attr(feature = "serde", serde(default))]
    pub hardware_compatibility: HardwareCompatibility,
    #[cfg_attr(feature = "serde", serde(default))]
    pub retroachievements: RetroAchievementsStatus,
    pub summary: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub tags: Vec<String>,
    pub patch_name: Option<String>,
    pub patch_format: Option<String>,
    pub patch_sha256: Option<String>,
    pub patch_path: Option<String>,
    pub base_rom_rel: Option<String>,
    pub base_rom_crc32: Option<String>,
    pub base_rom_sha256: Option<String>,
    pub derivation_id: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub patch_history: Vec<PatchHistoryEntry>,
    #[cfg_attr(feature = "serde", serde(default))]
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub updated_at_unix: i64,
}

fn strip_ext(name: &str) -> &str {
    let fname = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if let Some(dot) = fname.rfind('.')
        && dot > 0
        && fname.len() - dot <= 7
    {
        return &fname[..dot];
    }
    fname
}

/// Extracts a release/patch version token (such as `v1.2.3`, `V2.00a`, `1.01`, `RC2`, `Rev 2`)
/// from a patch or ROM filename while avoiding release years and 4-digit catalog numbers.
pub fn extract_version_from_name(name: &str) -> Option<String> {
    let stem = strip_ext(name);
    let tokens: Vec<String> = stem
        .split([' ', '_', '(', ')', '[', ']', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect();

    for (idx, tok) in tokens.iter().enumerate() {
        let lc = tok.to_ascii_lowercase();
        if let Some(rest) = lc.strip_prefix("engv")
            && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return Some(format!("v{rest}"));
        }
        if (lc.starts_with('v') || lc.starts_with("ver"))
            && let Some(num_start) = tok.find(|c: char| c.is_ascii_digit())
        {
            let tail = &tok[num_start..];
            if !tail.is_empty()
                && tail
                    .chars()
                    .all(|c| c.is_ascii_digit() || c == '.' || c.is_ascii_alphabetic())
            {
                return Some(format!("v{tail}"));
            }
        }
        if lc.starts_with("rc") && tok.len() >= 3 && tok[2..].chars().all(|c| c.is_ascii_digit()) {
            return Some(tok.to_ascii_uppercase());
        }
        if (lc == "rev" || lc == "rc")
            && let Some(next) = tokens.get(idx + 1)
            && next.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        {
            return Some(format!("{} {next}", tok));
        }
        if tok.contains('.')
            && tok.chars().next().is_some_and(|c| c.is_ascii_digit())
            && tok
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c.is_ascii_alphabetic())
        {
            return Some(format!("v{tok}"));
        }
    }
    None
}

/// Extracts an author or translation group name from patterns like `... by <Author> (...)`
/// or GoodTools translation tags like `[T+Spa100_Sayans]`.
pub fn extract_author_from_name(name: &str) -> Option<String> {
    let stem = strip_ext(name);

    // GoodTools translation tag `[T+Lang_Author]`
    let mut rest = stem;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        if let Some(close) = after.find(']') {
            let inner = &after[..close];
            let lc = inner.to_ascii_lowercase();
            if (lc.starts_with("t+") || lc.starts_with("t-"))
                && let Some((_, author)) = inner.split_once('_')
            {
                let clean = author.trim();
                if !clean.is_empty() {
                    return Some(clean.to_string());
                }
            }
            rest = &after[close + 1..];
        } else {
            break;
        }
    }

    // Phrase `by <Author>` bounded by tags or end of stem
    let lc = stem.to_ascii_lowercase();
    if let Some(pos) = lc.find(" by ") {
        let tail = &stem[pos + 4..];
        let cut = tail.find(['(', '[']).unwrap_or(tail.len());
        let clean = tail[..cut].trim().trim_end_matches('-').trim();
        if !clean.is_empty() && clean.len() <= 48 {
            return Some(clean.to_string());
        }
    }
    None
}
