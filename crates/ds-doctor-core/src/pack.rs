use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Primary sidebar/card presentation topology matching Tau Omega `target_pack.rs` (`D-029`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetTopology {
    #[default]
    MultiCoreHost,
    SystemOrCart,
    CartLinker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetTransport {
    SdLibrary,
    Uf2Bootloader,
    CartVirtualMsc,
    NativeProtocol,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetySeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyWhen {
    PreSync,
    PreFirmware,
    PreInstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirmwareMethodV2 {
    #[default]
    SdCardRoot,
    UsbUf2,
    SdRootFile,
    UsbSerial,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavePaddingMode {
    #[default]
    Exact,
    Fixed512K,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveLocationMode {
    #[default]
    Adjacent,
    Subdir,
    Central,
    ProbeIni,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoxartFormat {
    #[default]
    Png,
    Bmp24,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoxartNaming {
    #[default]
    RomBasename,
    TitleId4,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareRevision {
    pub id: String,
    pub label: String,
    pub visual_cue: String,
    pub incompatible_stacks: Vec<String>,
    pub firmware_filename_override: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyNotice {
    pub id: String,
    pub severity: SafetySeverity,
    pub when: SafetyWhen,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareSpec {
    pub method: FirmwareMethodV2,
    pub volume_markers: Vec<String>,
    pub filename: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootShimOverride {
    pub stack_id: String,
    pub source_rel: String,
    pub dest_rel: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwarePackManifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub manufacturer: String,
    pub summary: String,
    pub topology: TargetTopology,
    pub transports: Vec<TargetTransport>,
    pub platforms: Vec<String>,
    pub revisions: Vec<HardwareRevision>,
    pub firmware: FirmwareSpec,
    pub safety_notices: Vec<SafetyNotice>,
    pub compatible_stacks: Vec<String>,
    pub boot_shims: Vec<BootShimOverride>,
    pub detect_markers: Vec<String>,
    pub default_enabled: bool,
    pub native_driver: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveAdapterSpec {
    pub extension: String,
    pub padding: SavePaddingMode,
    pub location_mode: SaveLocationMode,
    pub subdir_or_path: Option<String>,
    pub ini_probe_path: Option<String>,
    pub ini_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxartSpec {
    pub format: BoxartFormat,
    pub max_width: u32,
    pub max_height: u32,
    pub max_bytes: Option<u32>,
    pub naming: BoxartNaming,
    pub path_template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequiredUserBlob {
    pub name: String,
    pub dest_path: String,
    pub sha256: Option<String>,
    pub required: bool,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ProvisionOp {
    FetchArtifact {
        id: String,
        url: String,
        sha256: String,
    },
    Extract {
        artifact_id: String,
        dest_rel: String,
    },
    CopyRename {
        from_rel: String,
        to_rel: String,
    },
    Mkdir {
        rel_path: String,
    },
    Delete {
        rel_path: String,
    },
    DldiPatch {
        target_rel: String,
        dldi_rel: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackPackManifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub upstream_repo: String,
    pub summary: String,
    pub rom_dirs: Vec<String>,
    pub required_loader_files: Vec<String>,
    pub save_adapter: SaveAdapterSpec,
    pub boxart: Option<BoxartSpec>,
    pub cheat_db_path: Option<String>,
    pub required_blobs: Vec<RequiredUserBlob>,
    pub detect_markers: Vec<String>,
    pub provision_ops: Vec<ProvisionOp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamSource {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub kind: String,
    pub asset_pattern: String,
    pub exclude_patterns: Vec<String>,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationWorkflowSpec {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub guide_url: String,
    pub console_steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackBundle {
    pub schema_version: u32,
    pub hardware: HardwarePackManifest,
    pub stack: StackPackManifest,
    pub region_extdata: BTreeMap<String, String>,
    pub upstream_sources: Vec<UpstreamSource>,
    pub workflows: Vec<MigrationWorkflowSpec>,
}

const BUILTIN_3DS_PACK_JSON: &str = include_str!("../../../packs/nintendo_3ds_luma.json");
const BUILTIN_M3DS_PACK_JSON: &str = include_str!("../../../packs/m3ds_real.json");
const BUILTIN_DSPICO_PACK_JSON: &str = include_str!("../../../packs/dspico.json");
const BUILTIN_UNIVERSAL_DS_PACK_JSON: &str =
    include_str!("../../../packs/universal_ds_flashcarts.json");

/// Parses and returns the built-in Nintendo 3DS + Luma3DS declarative pack manifest.
pub fn builtin_3ds_pack() -> PackBundle {
    serde_json::from_str(BUILTIN_3DS_PACK_JSON)
        .expect("built-in packs/nintendo_3ds_luma.json must be valid JSON")
}

/// Parses and returns the built-in M3DS Real declarative pack manifest.
pub fn builtin_m3ds_pack() -> PackBundle {
    serde_json::from_str(BUILTIN_M3DS_PACK_JSON)
        .expect("built-in packs/m3ds_real.json must be valid JSON")
}

/// Parses and returns the built-in DSpico declarative pack manifest.
pub fn builtin_dspico_pack() -> PackBundle {
    serde_json::from_str(BUILTIN_DSPICO_PACK_JSON)
        .expect("built-in packs/dspico.json must be valid JSON")
}

/// Parses and returns the built-in Universal DS Flashcart Catalog declarative pack manifest.
pub fn builtin_universal_ds_pack() -> PackBundle {
    serde_json::from_str(BUILTIN_UNIVERSAL_DS_PACK_JSON)
        .expect("built-in packs/universal_ds_flashcarts.json must be valid JSON")
}

/// Returns all built-in Tau Omega D-029 declarative target packs.
pub fn builtin_packs() -> Vec<PackBundle> {
    vec![
        builtin_3ds_pack(),
        builtin_m3ds_pack(),
        builtin_dspico_pack(),
        builtin_universal_ds_pack(),
    ]
}
