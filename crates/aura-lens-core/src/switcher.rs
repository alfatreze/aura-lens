use crate::error::{CoreError, ErrorCode};
use crate::inspect::DeviceTarget;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const SWITCHER_CONFIG_REL_PATH: &str = "_switcher/config.json";
pub const SWITCHER_SHELLS_DIR: &str = "_switcher/shells";
pub const DEFAULT_LOADER_DIR: &str = "/_pico";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellFamily {
    #[serde(alias = "sakura_infinite", alias = "SakuraInfinite")]
    AuraLite,
    PicoLauncher,
    AkmenuNext,
    TwilightMenu,
    Ysmenu,
    M3Sakura,
    Godmode9i,
    #[default]
    Custom,
}

impl ShellFamily {
    pub fn label(self) -> &'static str {
        match self {
            Self::AuraLite => "Aura Lite",
            Self::PicoLauncher => "Pico-Launcher",
            Self::AkmenuNext => "AKMenu-Next",
            Self::TwilightMenu => "TWiLight Menu++",
            Self::Ysmenu => "YSMenu",
            Self::M3Sakura => "M3 Sakura",
            Self::Godmode9i => "GodMode9i",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BootHotkey {
    #[default]
    #[serde(rename = "none")]
    None,
    #[serde(rename = "A")]
    A,
    #[serde(rename = "B")]
    B,
    #[serde(rename = "X")]
    X,
    #[serde(rename = "Y")]
    Y,
    #[serde(rename = "L")]
    L,
    #[serde(rename = "R")]
    R,
    #[serde(rename = "UP")]
    Up,
    #[serde(rename = "DOWN")]
    Down,
    #[serde(rename = "LEFT")]
    Left,
    #[serde(rename = "RIGHT")]
    Right,
    #[serde(rename = "SELECT")]
    Select,
    #[serde(rename = "START")]
    Start,
    #[serde(rename = "L+R")]
    LR,
}

impl BootHotkey {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::A => "A",
            Self::B => "B",
            Self::X => "X",
            Self::Y => "Y",
            Self::L => "L",
            Self::R => "R",
            Self::Up => "UP",
            Self::Down => "DOWN",
            Self::Left => "LEFT",
            Self::Right => "RIGHT",
            Self::Select => "SELECT",
            Self::Start => "START",
            Self::LR => "L+R",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutobootMode {
    #[default]
    Instant,
    Countdown,
    Menu,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub family: ShellFamily,
    pub nds_path: String,
    #[serde(default = "default_loader_dir")]
    pub loader_dir: String,
    #[serde(default)]
    pub hotkey: BootHotkey,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub installed_at: Option<u64>,
}

fn default_loader_dir() -> String {
    DEFAULT_LOADER_DIR.to_string()
}

fn default_true() -> bool {
    true
}

fn default_schema_version() -> u32 {
    1
}

fn default_menu_hotkey() -> BootHotkey {
    BootHotkey::X
}

fn default_countdown_sec() -> u8 {
    2
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitcherConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub default_id: Option<String>,
    #[serde(default = "default_menu_hotkey")]
    pub menu_hotkey: BootHotkey,
    #[serde(default)]
    pub autoboot_mode: AutobootMode,
    #[serde(default = "default_countdown_sec")]
    pub countdown_sec: u8,
    #[serde(default)]
    pub remember_last: bool,
    #[serde(default)]
    pub last_booted_id: Option<String>,
    #[serde(default)]
    pub shells: Vec<ShellEntry>,
}

impl Default for SwitcherConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            default_id: None,
            menu_hotkey: BootHotkey::X,
            autoboot_mode: AutobootMode::Instant,
            countdown_sec: 2,
            remember_last: false,
            last_booted_id: None,
            shells: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledShellStatus {
    pub entry: ShellEntry,
    pub file_exists: bool,
    pub file_size_bytes: Option<u64>,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitcherStatus {
    pub card_path: String,
    pub target: DeviceTarget,
    pub boot_entry_rel_path: String,
    pub switcher_installed: bool,
    pub switcher_size_bytes: Option<u64>,
    pub has_pico_loader_runtime: bool,
    pub has_existing_non_switcher_boot: bool,
    pub config: SwitcherConfig,
    pub shells: Vec<InstalledShellStatus>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogShellSpec {
    pub id: String,
    pub name: String,
    pub family: ShellFamily,
    pub tagline: String,
    pub description: String,
    pub default_version_hint: String,
    pub runtime_dirs: Vec<String>,
    pub source_kind: String,
    pub compatible: bool,
    pub incompatibility_reason: Option<String>,
    pub is_brick_risk: bool,
}

pub fn target_supports_lumen_switcher(target: DeviceTarget) -> bool {
    !matches!(
        target,
        DeviceTarget::Nintendo3ds | DeviceTarget::DspicoUf2 | DeviceTarget::Unknown
    )
}

pub fn boot_entry_rel_path(target: DeviceTarget) -> &'static str {
    match target {
        DeviceTarget::DspicoSd | DeviceTarget::M3dsReal | DeviceTarget::M3iZeroG003 => {
            "_picoboot.nds"
        }
        _ => "boot.nds",
    }
}

pub fn is_ysmenu_brick_risk(target: DeviceTarget) -> bool {
    matches!(
        target,
        DeviceTarget::Ace3dsR4ils
            | DeviceTarget::R4idsCn
            | DeviceTarget::Acekard2i
            | DeviceTarget::Bl2ckClone
            | DeviceTarget::SupercardDstwo
            | DeviceTarget::M3iZeroG003
            | DeviceTarget::EzflashParallel
    )
}

pub fn sanitize_shell_id(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\')
    {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Invalid shell identifier '{raw}'"),
        ));
    }

    let mut out = String::with_capacity(trimmed.len().min(40));
    let mut prev_dash = false;
    for ch in trimmed.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || lower == '_' || lower == '.' {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    while out.ends_with('-') || out.ends_with('.') {
        out.pop();
    }
    if out.is_empty() || out == "." || out == ".." {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Shell identifier '{raw}' has no valid characters"),
        ));
    }
    Ok(out)
}

pub fn normalize_nds_sd_path(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\\') {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Invalid SD path '{raw}'"),
        ));
    }
    let normalized = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    if normalized
        .split('/')
        .any(|seg| seg == ".." || seg == ".")
    {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Relative traversal is not allowed in '{raw}'"),
        ));
    }
    Ok(normalized)
}

pub fn validate_switcher_config(config: &mut SwitcherConfig) -> Result<(), CoreError> {
    config.schema_version = 1;
    config.countdown_sec = config.countdown_sec.clamp(1, 5);
    if config.shells.len() > 24 {
        config.shells.truncate(24);
    }

    let mut seen_ids = BTreeSet::new();
    for entry in &mut config.shells {
        entry.id = sanitize_shell_id(&entry.id)?;
        if !seen_ids.insert(entry.id.clone()) {
            return Err(CoreError::new(
                ErrorCode::Serialization,
                format!("Duplicate shell id '{}' in switcher config", entry.id),
            ));
        }
        entry.nds_path = normalize_nds_sd_path(&entry.nds_path)?;
        if entry.loader_dir.trim().is_empty() {
            entry.loader_dir = DEFAULT_LOADER_DIR.to_string();
        } else {
            entry.loader_dir = normalize_nds_sd_path(&entry.loader_dir)?;
        }
        if entry.name.trim().is_empty() {
            entry.name = entry.id.clone();
        }
    }

    if let Some(ref def_id) = config.default_id
        && !config.shells.iter().any(|s| s.id == *def_id)
    {
        config.default_id = None;
    }
    if config.default_id.is_none() {
        config.default_id = config
            .shells
            .iter()
            .find(|s| s.enabled)
            .or_else(|| config.shells.first())
            .map(|s| s.id.clone());
    }
    Ok(())
}

pub fn builtin_shell_catalog(target: DeviceTarget) -> Vec<CatalogShellSpec> {
    let ys_brick = is_ysmenu_brick_risk(target);
    vec![
        CatalogShellSpec {
            id: "aura_lite".into(),
            name: "Aura Lite".into(),
            family: ShellFamily::AuraLite,
            tagline: "Aura 2.0 kinetic touch UI + 3DS HOME features".into(),
            description: "Modern 60 fps DS launcher with Gift Unwrap, Game Notes, Activity Log, multi-slot saves, and L+R+SELECT return-to-Lumen shortcut.".into(),
            default_version_hint: "1.0.0".into(),
            runtime_dirs: vec!["_pico".into()],
            source_kind: "local_build".into(),
            compatible: true,
            incompatibility_reason: None,
            is_brick_risk: false,
        },
        CatalogShellSpec {
            id: "pico_launcher".into(),
            name: "Pico-Launcher".into(),
            family: ShellFamily::PicoLauncher,
            tagline: "Official LNH Team Material UI menu + Pico-Loader".into(),
            description: "Fast upstream Pico-Launcher release from LNH-team/pico-launcher with cover caching, cheats, and Pico-Loader execution.".into(),
            default_version_hint: "latest".into(),
            runtime_dirs: vec!["_pico".into()],
            source_kind: "community_online".into(),
            compatible: true,
            incompatibility_reason: None,
            is_brick_risk: false,
        },
        CatalogShellSpec {
            id: "akmenu_next".into(),
            name: "AKMenu-Next".into(),
            family: ShellFamily::AkmenuNext,
            tagline: "Wood R4 / AKAIO menu powered by Pico-Loader".into(),
            description: "Classic Acekard/Wood dual-screen UI with deep per-game flags, custom themes, and Pico-Loader / nds-bootstrap support.".into(),
            default_version_hint: "latest".into(),
            runtime_dirs: vec!["_nds/akmenunext".into(), "_pico".into()],
            source_kind: "community_online".into(),
            compatible: true,
            incompatibility_reason: None,
            is_brick_risk: false,
        },
        CatalogShellSpec {
            id: "twilight_menu".into(),
            name: "TWiLight Menu++".into(),
            family: ShellFamily::TwilightMenu,
            tagline: "DS / DSi / 3DS / Saturn shells + nds-bootstrap".into(),
            description: "All-in-one community shell from DS-Homebrew supporting DSiWare, GBA GBARunner2, themes, and nds-bootstrap.".into(),
            default_version_hint: "latest".into(),
            runtime_dirs: vec!["_nds/TWiLightMenu".into()],
            source_kind: "community_online".into(),
            compatible: true,
            incompatibility_reason: None,
            is_brick_risk: false,
        },
        CatalogShellSpec {
            id: "ysmenu".into(),
            name: "RetroGameFan YSMenu 7.06".into(),
            family: ShellFamily::Ysmenu,
            tagline: "Lightweight timebomb-free DSTTi / M3DS kernel".into(),
            description: "Classic fast menu with high game compatibility for M3DS Real and DSTTi DEMON-HW carts.".into(),
            default_version_hint: "7.06".into(),
            runtime_dirs: vec!["TTMenu".into()],
            source_kind: "community_online".into(),
            compatible: !ys_brick,
            incompatibility_reason: if ys_brick {
                Some("Brick protection: YSMenu permanently bricks BL2CK, Ace3DS+, r4ids.cn, Acekard, DSTWO, EZ-Flash Parallel, and GMP-Z003 cartridges.".into())
            } else {
                None
            },
            is_brick_risk: ys_brick,
        },
        CatalogShellSpec {
            id: "m3_sakura".into(),
            name: "M3 Sakura 1.49a".into(),
            family: ShellFamily::M3Sakura,
            tagline: "Original M3 Sakura 1.49a visual firmware".into(),
            description: "Preserved original M3 Sakura experience with iconic slide gestures and Real-Time Save (M3DS Real / M3i Zero).".into(),
            default_version_hint: "1.49a".into(),
            runtime_dirs: vec!["SYSTEM".into()],
            source_kind: "community_online".into(),
            compatible: matches!(target, DeviceTarget::M3dsReal | DeviceTarget::M3iZeroG003),
            incompatibility_reason: if matches!(target, DeviceTarget::M3dsReal | DeviceTarget::M3iZeroG003) {
                None
            } else {
                Some("Original M3 Sakura hardware firmware only initializes on M3DS Real / M3i Zero carts (use Aura Lite on DSpico & universal carts!).".into())
            },
            is_brick_risk: false,
        },
        CatalogShellSpec {
            id: "godmode9i".into(),
            name: "GodMode9i".into(),
            family: ShellFamily::Godmode9i,
            tagline: "Low-level DS/DSi SD & cartridge utility".into(),
            description: "Dump cartridges, inspect saves, and manage SD files directly from DS mode.".into(),
            default_version_hint: "latest".into(),
            runtime_dirs: vec![],
            source_kind: "community_online".into(),
            compatible: true,
            incompatibility_reason: None,
            is_brick_risk: false,
        },
    ]
}

pub fn contains_switcher_marker(bytes: &[u8]) -> bool {
    const MARKERS: [&[u8]; 3] = [
        b"LUMEN SWITCHER",
        b"HYDRA SWITCHER",
        b"DS MULTI-SHELL SWITCHER",
    ];
    MARKERS.iter().any(|marker| {
        bytes
            .windows(marker.len())
            .any(|w| w.eq_ignore_ascii_case(marker))
    })
}

pub fn inspect_switcher(card_path: &Path, target: DeviceTarget) -> Result<SwitcherStatus, CoreError> {
    if !card_path.is_dir() {
        return Err(CoreError::new(
            ErrorCode::NotFound,
            format!("SD card folder not found: {}", card_path.display()),
        ));
    }

    let boot_rel = boot_entry_rel_path(target);
    let boot_abs = crate::verify::card_child(card_path, boot_rel)?;
    let mut switcher_installed = false;
    let mut switcher_size_bytes = None;
    let mut has_existing_non_switcher_boot = false;

    if boot_abs.is_file()
        && let Ok(meta) = fs::metadata(&boot_abs)
    {
        switcher_size_bytes = Some(meta.len());
        if let Ok(bytes) = fs::read(&boot_abs) {
            if contains_switcher_marker(&bytes) {
                switcher_installed = true;
            } else {
                has_existing_non_switcher_boot = true;
            }
        }
    }

    let has_pico_loader_runtime = crate::verify::card_child(card_path, "_pico/picoLoader7.bin")?.is_file()
        && crate::verify::card_child(card_path, "_pico/picoLoader9.bin")?.is_file();

    let cfg_path = crate::verify::card_child(card_path, SWITCHER_CONFIG_REL_PATH)?;
    let mut warnings = Vec::new();
    let mut config = if cfg_path.is_file() {
        let raw = fs::read_to_string(&cfg_path).map_err(|e| {
            CoreError::new(ErrorCode::Io, format!("Failed reading switcher config: {e}"))
        })?;
        match serde_json::from_str::<SwitcherConfig>(&raw) {
            Ok(c) => c,
            Err(e) => {
                warnings.push(format!("Existing _switcher/config.json was unreadable ({e}); showing default layout."));
                SwitcherConfig::default()
            }
        }
    } else {
        SwitcherConfig::default()
    };

    if let Err(e) = validate_switcher_config(&mut config) {
        warnings.push(e.message);
    }

    let mut hotkey_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut shells = Vec::with_capacity(config.shells.len());
    for entry in &config.shells {
        let rel = entry.nds_path.trim_start_matches('/');
        let abs = crate::verify::card_child(card_path, rel)?;
        let (file_exists, file_size_bytes) = if abs.is_file() {
            let sz = fs::metadata(&abs).ok().map(|m| m.len());
            (true, sz)
        } else {
            warnings.push(format!(
                "Shell '{}' ({}) binary is missing at {}",
                entry.name, entry.version, entry.nds_path
            ));
            (false, None)
        };

        if entry.enabled && entry.hotkey != BootHotkey::None {
            *hotkey_counts
                .entry(entry.hotkey.as_str().to_string())
                .or_insert(0) += 1;
        }
        let is_default = config
            .default_id
            .as_deref()
            .is_some_and(|d| d == entry.id);

        shells.push(InstalledShellStatus {
            entry: entry.clone(),
            file_exists,
            file_size_bytes,
            is_default,
        });
    }

    if !has_pico_loader_runtime {
        warnings.push(
            "Pico-Loader runtime (/_pico/picoLoader7.bin + picoLoader9.bin) is missing — DS Switcher needs Pico-Loader to chainload shells."
                .into(),
        );
    }

    if target == DeviceTarget::M3dsReal && !crate::verify::card_child(card_path, "SYSTEM/g6dsload.eng")?.is_file() {
        warnings.push(
            "M3 DS Real boot shim (/SYSTEM/g6dsload.eng) is missing — M3 DS Real needs the Pico M3 boot shim to launch /_picoboot.nds."
                .into(),
        );
    }

    for (hk, cnt) in hotkey_counts {
        if cnt > 1 {
            warnings.push(format!(
                "Boot hotkey '{hk}' is assigned to multiple shells; the first matching shell will boot."
            ));
        }
        if hk == config.menu_hotkey.as_str() {
            warnings.push(format!(
                "Shell hotkey '{hk}' conflicts with the Menu Trigger Hotkey."
            ));
        }
    }

    Ok(SwitcherStatus {
        card_path: card_path.display().to_string(),
        target,
        boot_entry_rel_path: boot_rel.to_string(),
        switcher_installed,
        switcher_size_bytes,
        has_pico_loader_runtime,
        has_existing_non_switcher_boot,
        config,
        shells,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sanitize_rejects_traversal() {
        assert!(sanitize_shell_id("../oops").is_err());
        assert!(sanitize_shell_id("a/b").is_err());
        assert!(sanitize_shell_id("").is_err());
        assert_eq!(
            sanitize_shell_id("Aura Lite v1.2!").unwrap(),
            "aura-lite-v1.2"
        );
    }

    #[test]
    fn ysmenu_brick_protection_enforced() {
        assert!(is_ysmenu_brick_risk(DeviceTarget::Ace3dsR4ils));
        assert!(is_ysmenu_brick_risk(DeviceTarget::Bl2ckClone));
        assert!(!is_ysmenu_brick_risk(DeviceTarget::M3dsReal));
        assert!(!is_ysmenu_brick_risk(DeviceTarget::DsttiDemon));
    }

    #[test]
    fn inspect_switcher_detects_missing_and_valid_entries() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("_pico")).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), b"p7").unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), b"p9").unwrap();
        fs::write(
            root.join("_picoboot.nds"),
            b"HEADER DS Multi-Shell Switcher END",
        )
        .unwrap();

        fs::create_dir_all(root.join("_switcher/shells/aura-lite-v1")).unwrap();
        fs::write(root.join("_switcher/shells/aura-lite-v1/boot.nds"), vec![0u8; 1024]).unwrap();

        let cfg = SwitcherConfig {
            default_id: Some("aura-lite-v1".into()),
            shells: vec![ShellEntry {
                id: "aura-lite-v1".into(),
                name: "Aura Lite".into(),
                version: "1.0".into(),
                family: ShellFamily::AuraLite,
                nds_path: "/_switcher/shells/aura-lite-v1/boot.nds".into(),
                loader_dir: "/_pico".into(),
                hotkey: BootHotkey::A,
                enabled: true,
                notes: "".into(),
                installed_at: None,
            }],
            ..SwitcherConfig::default()
        };
        fs::create_dir_all(root.join("_switcher")).unwrap();
        fs::write(
            root.join("_switcher/config.json"),
            serde_json::to_string_pretty(&cfg).unwrap(),
        )
        .unwrap();

        let status = inspect_switcher(root, DeviceTarget::DspicoSd).unwrap();
        assert!(status.switcher_installed);
        assert!(status.has_pico_loader_runtime);
        assert_eq!(status.shells.len(), 1);
        assert!(status.shells[0].file_exists);
        assert!(status.shells[0].is_default);
        assert!(status.warnings.is_empty());
    }

    #[test]
    fn inspect_switcher_checks_m3ds_boot_shim() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("_pico")).unwrap();
        fs::write(root.join("_pico/picoLoader7.bin"), b"p7").unwrap();
        fs::write(root.join("_pico/picoLoader9.bin"), b"p9").unwrap();
        fs::write(
            root.join("_picoboot.nds"),
            b"HEADER DS Multi-Shell Switcher END",
        )
        .unwrap();

        let status_missing = inspect_switcher(root, DeviceTarget::M3dsReal).unwrap();
        assert!(
            status_missing
                .warnings
                .iter()
                .any(|w| w.contains("/SYSTEM/g6dsload.eng"))
        );

        fs::create_dir_all(root.join("SYSTEM")).unwrap();
        fs::write(root.join("SYSTEM/g6dsload.eng"), b"shim").unwrap();
        let status_ok = inspect_switcher(root, DeviceTarget::M3dsReal).unwrap();
        assert!(
            !status_ok
                .warnings
                .iter()
                .any(|w| w.contains("/SYSTEM/g6dsload.eng"))
        );
    }

    #[test]
    fn switcher_marker_matches_case_insensitively() {
        assert!(contains_switcher_marker(b"BIN LUMEN SWITCHER DATA"));
        assert!(contains_switcher_marker(b"BIN Lumen Switcher DATA"));
        assert!(contains_switcher_marker(b"BIN HYDRA SWITCHER DATA"));
        assert!(contains_switcher_marker(b"BIN Hydra Switcher DATA"));
        assert!(contains_switcher_marker(b"BIN DS MULTI-SHELL SWITCHER DATA"));
        assert!(contains_switcher_marker(b"BIN DS Multi-Shell Switcher DATA"));
        assert!(!contains_switcher_marker(b"Regular Pico-Launcher binary"));
    }

    #[test]
    fn shell_family_accepts_legacy_sakura_infinite_alias() {
        let fam: ShellFamily = serde_json::from_str("\"sakura_infinite\"").unwrap();
        assert_eq!(fam, ShellFamily::AuraLite);
        let fam_new: ShellFamily = serde_json::from_str("\"aura_lite\"").unwrap();
        assert_eq!(fam_new, ShellFamily::AuraLite);
    }

    #[test]
    fn target_supports_lumen_switcher_blocks_3ds_uf2_and_unknown() {
        assert!(!target_supports_lumen_switcher(DeviceTarget::Nintendo3ds));
        assert!(!target_supports_lumen_switcher(DeviceTarget::DspicoUf2));
        assert!(!target_supports_lumen_switcher(DeviceTarget::Unknown));

        assert!(target_supports_lumen_switcher(DeviceTarget::DspicoSd));
        assert!(target_supports_lumen_switcher(DeviceTarget::M3dsReal));
        assert!(target_supports_lumen_switcher(DeviceTarget::Ace3dsR4ils));
        assert!(target_supports_lumen_switcher(DeviceTarget::R4idsCn));
    }
}
