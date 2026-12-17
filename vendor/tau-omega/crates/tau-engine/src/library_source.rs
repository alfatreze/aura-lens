//! Hybrid Local Vault + Pluggable Remote Library contract (`D-030`).
//!
//! Tau Omega operates standalone against a local host vault (`LocalVault`) and can optionally
//! connect to self-hosted libraries (such as RomM) or future remote adapters.

/// Kind of library backend attached to Tau Omega.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum LibrarySourceKind {
    #[default]
    LocalVault,
    Romm,
    Remote,
}

/// Feature flags advertised by a library source adapter.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct LibrarySourceCapabilities {
    pub offline_available: bool,
    pub supports_collections: bool,
    pub supports_saves_sync: bool,
    pub requires_auth: bool,
}

/// Persisted configuration entry for one local vault root or remote library source.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct LibrarySourceConfig {
    pub id: String,
    pub kind: LibrarySourceKind,
    pub name: String,
    pub location: String,
    pub enabled: bool,
    pub capabilities: LibrarySourceCapabilities,
}

#[cfg_attr(not(feature = "serde"), allow(dead_code))]
fn default_true() -> bool {
    true
}

/// Minimal normalized item returned by any `LibrarySourceAdapter`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct LibraryItemSummary {
    pub source_id: String,
    pub platform_id: Option<String>,
    pub title: String,
    pub rel_path: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub sha256: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub internal_id: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub internal_title: Option<String>,
    #[cfg_attr(feature = "serde", serde(default = "default_true"))]
    pub is_recognized: bool,
}

/// Cached cross-device library vault item persisted in SQLite (`M2 · v0.8`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct VaultItemRecord {
    pub source_id: String,
    pub rel_path: String,
    pub platform_id: Option<String>,
    pub title: String,
    pub canonical_title: Option<String>,
    pub region: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub hash_method: Option<crate::identity::HashMethod>,
    pub raw_crc32: Option<String>,
    pub raw_sha256: Option<String>,
    pub normalized_crc32: Option<String>,
    pub normalized_sha256: Option<String>,
    pub dat_verified: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub updated_at_unix: i64,
    #[cfg_attr(feature = "serde", serde(default))]
    pub internal_id: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub internal_title: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub parent_rel_path: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub mod_label: Option<String>,
    #[cfg_attr(feature = "serde", serde(default = "default_true"))]
    pub is_recognized: bool,
    /// A BIOS or boot file, not a game ([`crate::filetypes::is_system_file`]). Told from the path, never stored.
    #[cfg_attr(feature = "serde", serde(default))]
    pub system_file: bool,
}

/// Pluggable read/browse interface shared by the Local Vault and remote adapters (RomM, NAS, etc.).
pub trait LibrarySourceAdapter: Send + Sync {
    fn kind(&self) -> LibrarySourceKind;
    fn capabilities(&self) -> LibrarySourceCapabilities;
    fn list_items(&self, config: &LibrarySourceConfig) -> Result<Vec<LibraryItemSummary>, String>;
}
