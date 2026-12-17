//! Modular Hardware + Software Stack packs and ranked card identification (`D-029`).
//!
//! Pure declarative schemas and read-only detection matchers. Zero network calls,
//! zero card writes, and `wasm32-wasip1` safe (`D-023`).

use sha2::{Digest, Sha256};
use std::path::Path;

/// Computes lowercase SHA-256 hex digest for canonical manifest or artifact bytes.
pub fn canonical_sha256(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Primary sidebar/card presentation topology for a hardware target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum TargetTopology {
    /// Multi-core host (Analogue Pocket, Game Bub, MiSTer).
    #[default]
    MultiCoreHost,
    /// Flashcart, console SD, or handheld CFW (DSpico, M3, Luma3DS, EverDrive, EZ-Flash).
    SystemOrCart,
    /// Single-cart tethered programmer / dumper (GBxCart RW, Joey Jr).
    CartLinker,
}

/// Physical/virtual transport supported by a hardware target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum TargetTransport {
    SdLibrary,
    Uf2Bootloader,
    CartVirtualMsc,
    NativeProtocol,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SafetySeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SafetyWhen {
    PreSync,
    PreFirmware,
    PreInstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum FirmwareMethodV2 {
    #[default]
    SdCardRoot,
    UsbUf2,
    SdRootFile,
    UsbSerial,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SavePaddingMode {
    #[default]
    Exact,
    Fixed512K,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum SaveLocationMode {
    #[default]
    Adjacent,
    Subdir,
    Central,
    ProbeIni,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum BoxartFormat {
    #[default]
    Png,
    Bmp24,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum BoxartNaming {
    #[default]
    RomBasename,
    TitleId4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum PackKind {
    Hardware,
    Stack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum DetectionConfidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum CardLayoutMode {
    #[default]
    KeepExisting,
    PreparedBlank,
}

/// Disambiguating hardware sub-revision (e.g. M3i Zero vs GMP-Z003, Omega DE Rev A/B).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct HardwareRevision {
    pub id: String,
    pub label: String,
    pub visual_cue: String,
    pub incompatible_stacks: Vec<String>,
    pub firmware_filename_override: Option<String>,
}

/// Hardware or workflow warning surfaced ahead of writes/syncs/flashes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SafetyNotice {
    pub id: String,
    pub severity: SafetySeverity,
    pub when: SafetyWhen,
    pub title: String,
    pub body: String,
}

/// Declarative firmware update descriptor for a hardware pack.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct FirmwareSpec {
    pub method: FirmwareMethodV2,
    pub volume_markers: Vec<String>,
    pub filename: Option<String>,
    pub notes: String,
}

/// Per-stack boot payload rename/copy shim for a specific piece of hardware.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct BootShimOverride {
    pub stack_id: String,
    pub source_rel: String,
    pub dest_rel: String,
    pub notes: String,
}

/// Layer 1A declarative pack describing physical hardware (`hardware.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SaveAdapterSpec {
    pub extension: String,
    pub padding: SavePaddingMode,
    pub location_mode: SaveLocationMode,
    pub subdir_or_path: Option<String>,
    pub ini_probe_path: Option<String>,
    pub ini_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct BoxartSpec {
    pub format: BoxartFormat,
    pub max_width: u32,
    pub max_height: u32,
    pub max_bytes: Option<u32>,
    pub naming: BoxartNaming,
    pub path_template: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct RequiredUserBlob {
    pub name: String,
    pub dest_path: String,
    pub sha256: Option<String>,
    pub required: bool,
    pub note: String,
}

/// Declarative, sandboxed install primitives interpreted by the host (`Tier D`, zero code).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "op", rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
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

/// Layer 1B declarative pack describing a reusable OS / kernel / loader (`stack.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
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

/// User-facing Marketplace entry uniting Hardware and Software Stack packs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct PackCatalogEntry {
    pub id: String,
    pub kind: PackKind,
    pub version: String,
    pub name: String,
    pub short_name: String,
    pub summary: String,
    pub manufacturer_or_repo: String,
    pub topology: Option<TargetTopology>,
    pub transports: Vec<TargetTransport>,
    pub compatible_stacks: Vec<String>,
    pub revisions: Vec<HardwareRevision>,
    pub safety_notices: Vec<SafetyNotice>,
    pub builtin: bool,
    pub default_enabled: bool,
    pub enabled: bool,
    pub sha256: String,
}

/// Host SQLite row for an installed/enabled pack (`installed_packs`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct InstalledPackRecord {
    pub pack_id: String,
    pub pack_kind: PackKind,
    pub version: String,
    pub enabled: bool,
    pub manifest_json: String,
    pub sha256: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub installed_at: i64,
}

/// Ranked candidate returned by read-only SD card identification.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct DetectionCandidate {
    pub hardware_id: String,
    pub stack_id: Option<String>,
    pub confidence: DetectionConfidence,
    pub reasons: Vec<String>,
}

/// User-confirmed card binding stored per volume in Host SQLite (`card_bindings`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct CardBindingRecord {
    pub card_key: String,
    pub card_label: String,
    pub hardware_id: String,
    pub revision_id: Option<String>,
    pub stack_id: Option<String>,
    pub layout_mode: CardLayoutMode,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub confirmed_at: i64,
}

/// Result returned when scanning a card to drive the Card Setup Wizard.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct CardDetectionResult {
    pub card_key: String,
    pub binding: Option<CardBindingRecord>,
    pub candidates: Vec<DetectionCandidate>,
    pub needs_wizard: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct TargetLoaderFileStatus {
    pub rel_path: String,
    pub present: bool,
    pub required: bool,
    pub note: String,
}

/// Normalized target inspection view rendered by `CardsView` for any descriptor target.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct TargetCardInspect {
    pub hardware_id: String,
    pub hardware_name: String,
    pub revision_id: Option<String>,
    pub stack_id: Option<String>,
    pub stack_name: Option<String>,
    pub topology: TargetTopology,
    pub transports: Vec<TargetTransport>,
    pub loader_files: Vec<TargetLoaderFileStatus>,
    pub rom_count: u32,
    pub save_count: u32,
    pub cheat_db_present: bool,
    pub optional_blobs: Vec<TargetLoaderFileStatus>,
    pub safety_notices: Vec<SafetyNotice>,
    pub firmware_hint: String,
}

/// Reviewed directory-initialization plan when user selects `PreparedBlank`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct BlankCardPrepPlan {
    pub hardware_id: String,
    pub stack_id: Option<String>,
    pub dirs_to_create: Vec<String>,
    pub notes: Vec<String>,
}

fn marker_exists(card: &Path, rel: &str) -> bool {
    let trimmed = rel.trim_start_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    card.join(trimmed).exists()
}

/// Read-only card fingerprinting across Analogue Pocket, Game Bub, and declarative packs.
pub fn rank_card_candidates(
    card: &Path,
    hardware_packs: &[HardwarePackManifest],
    stack_packs: &[StackPackManifest],
) -> Vec<DetectionCandidate> {
    let mut scored: Vec<(u32, DetectionCandidate)> = Vec::new();
    let legacy = crate::device::detect_card(card);

    for hw in hardware_packs {
        let mut score = 0u32;
        let mut reasons = Vec::new();

        if hw.id == "analogue_pocket"
            && legacy.device == Some(crate::device::DeviceKind::AnaloguePocket)
        {
            score += if legacy.pocket_cores > 0 { 100 } else { 80 };
            reasons.push(legacy.reason.clone());
        } else if hw.id == "game_bub" && legacy.device == Some(crate::device::DeviceKind::GameBub) {
            score += if legacy.gamebub_cores > 0 { 100 } else { 80 };
            reasons.push(legacy.reason.clone());
        }

        let mut marker_hits = 0u32;
        for m in &hw.detect_markers {
            if marker_exists(card, m) {
                marker_hits += 1;
                reasons.push(format!("Found /{m}"));
            }
        }
        score += marker_hits * 30;

        // Match compatible software stacks by their markers too.
        let mut best_stack: Option<String> = hw.compatible_stacks.first().cloned();
        let mut best_stack_hits = 0u32;
        for sid in &hw.compatible_stacks {
            if let Some(stack) = stack_packs.iter().find(|s| &s.id == sid) {
                let mut stack_hits = 0u32;
                let mut stack_reasons = Vec::new();
                for sm in &stack.detect_markers {
                    if marker_exists(card, sm) {
                        stack_hits += 1;
                        stack_reasons.push(format!("Found {} marker /{sm}", stack.name));
                    }
                }
                if stack_hits > best_stack_hits {
                    best_stack_hits = stack_hits;
                    best_stack = Some(stack.id.clone());
                    reasons.extend(stack_reasons);
                }
            }
        }
        score += best_stack_hits * 25;

        if score > 0 {
            let confidence = if score >= 80 {
                DetectionConfidence::High
            } else if score >= 40 {
                DetectionConfidence::Medium
            } else {
                DetectionConfidence::Low
            };
            reasons.sort();
            reasons.dedup();
            scored.push((
                score,
                DetectionCandidate {
                    hardware_id: hw.id.clone(),
                    stack_id: best_stack,
                    confidence,
                    reasons,
                },
            ));
        }
    }

    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.hardware_id.cmp(&b.1.hardware_id))
    });
    scored.into_iter().map(|(_, c)| c).collect()
}

/// Returns the single candidate safe to silently auto-bind (`KeepExisting`) when
/// detection is unambiguous and no user decision is required:
/// - exactly one `High`-confidence candidate (no competing `High` ties),
/// - matching `HardwarePackManifest` exists with `revisions.len() <= 1`, and
/// - `compatible_stacks.is_empty()` or a compatible `stack_id` was resolved.
pub fn auto_bind_candidate<'a>(
    candidates: &'a [DetectionCandidate],
    hardware_packs: &[HardwarePackManifest],
) -> Option<&'a DetectionCandidate> {
    let mut highs = candidates
        .iter()
        .filter(|c| c.confidence == DetectionConfidence::High);
    let first = highs.next()?;
    if highs.next().is_some() {
        return None;
    }
    let hw = hardware_packs.iter().find(|h| h.id == first.hardware_id)?;
    if hw.revisions.len() > 1 {
        return None;
    }
    if !hw.compatible_stacks.is_empty() && first.stack_id.is_none() {
        return None;
    }
    Some(first)
}
