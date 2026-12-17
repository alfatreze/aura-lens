use crate::error::{CoreError, ErrorCode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceTarget {
    #[serde(rename = "nintendo_3ds", alias = "nintendo3ds")]
    Nintendo3ds,
    M3dsReal,
    M3iZeroG003,
    DspicoSd,
    DspicoUf2,
    Ace3dsR4ils,
    DsttiDemon,
    DsttiClone,
    R4idsCn,
    Acekard2i,
    Bl2ckClone,
    R4Original,
    SupercardDsone,
    SupercardDstwo,
    EzflashParallel,
    CyclodsEdge,
    Stargate3ds,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CfwKind {
    Luma3ds,
    ReiNand,
    MenuHaxOnly,
    Arm9LoaderHax,
    Stock,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    Eur,
    Usa,
    Jpn,
    Kor,
    Twn,
    Chn,
    Unknown,
}

impl Region {
    pub fn code(self) -> Option<&'static str> {
        match self {
            Self::Eur => Some("eur"),
            Self::Usa => Some("usa"),
            Self::Jpn => Some("jpn"),
            Self::Kor => Some("kor"),
            Self::Twn => Some("twn"),
            Self::Chn => Some("chn"),
            Self::Unknown => None,
        }
    }

    pub fn home_menu_extdata_id(self) -> Option<&'static str> {
        match self {
            Self::Eur => Some("00000098"),
            Self::Usa => Some("0000008f"),
            Self::Jpn => Some("00000082"),
            Self::Kor => Some("000000a9"),
            Self::Twn => Some("000000b1"),
            Self::Chn => Some("000000a1"),
            Self::Unknown => None,
        }
    }

    pub fn from_extdata_id(id: &str) -> Option<Self> {
        match id.to_ascii_lowercase().as_str() {
            "00000098" => Some(Self::Eur),
            "0000008f" => Some(Self::Usa),
            "00000082" => Some(Self::Jpn),
            "000000a9" => Some(Self::Kor),
            "000000b1" => Some(Self::Twn),
            "000000a1" => Some(Self::Chn),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsoleModel {
    New3ds,
    Old3ds,
    Unknown,
}

impl ConsoleModel {
    pub fn short_code(self) -> Option<&'static str> {
        match self {
            Self::New3ds => Some("n3ds"),
            Self::Old3ds => Some("o3ds"),
            Self::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NandRole {
    SingleNand,
    LikelySysNand,
    LikelyEmuNand,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Id0Entry {
    pub id0: String,
    pub id1s: Vec<String>,
    pub size_bytes: u64,
    pub menuhax_extdata_paths: Vec<String>,
    pub likely_role: NandRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    Modern,
    Legacy,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomebrewApp {
    pub name: String,
    pub rel_path: String,
    pub category: AppCategory,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyClutterItem {
    pub rel_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecommendedTrack {
    NeedsHardwareCheck,
    SoundhaxMigration,
    A9lhToB9sMigration,
    MoveEmuNandPending,
    FinalizePending,
    LumaUpdate,
    NotA3dsCard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardReport {
    pub root_token: String,
    /// Positive evidence only. Unknown hardware alone says nothing about existing files.
    #[serde(default)]
    pub is_empty: bool,
    pub card_path: String,
    pub target: DeviceTarget,
    pub detected_target: DeviceTarget,
    pub is_3ds_card: bool,
    pub m3_has_sakura: bool,
    pub m3_has_ysmenu: bool,
    pub m3_has_pico: bool,
    pub dspico_has_picoboot: bool,
    pub dspico_has_loader: bool,
    pub has_akmenu: bool,
    pub is_uf2_bootloader: bool,
    pub uf2_board_info: Option<String>,
    pub detected_kernels: Vec<String>,
    pub detected_kernel_paths: Vec<String>,
    pub cheat_db_rel_path: Option<String>,
    pub legacy_m3_dot0_saves: Vec<String>,
    pub cfw: CfwKind,
    pub luma_version: Option<String>,
    #[serde(default)]
    pub godmode9_version: Option<String>,
    #[serde(default)]
    pub has_aura_3dsx: bool,
    #[serde(default)]
    pub has_aura_cia_staged: bool,
    #[serde(default)]
    pub has_aura_cia_installed: bool,
    #[serde(default)]
    pub has_aura_twl_bridge: bool,
    pub has_boot_firm: bool,
    pub has_boot_3dsx: bool,
    pub has_luma_config: bool,
    pub luma_autoboot_emunand: bool,
    pub has_boot9strap_files: bool,
    pub has_godmode9: bool,
    pub has_finalize_staged: bool,
    pub has_finalize_script: bool,
    pub has_nand_backup: bool,
    pub has_a9lh_payload: bool,
    pub has_menuhax_files: bool,
    pub has_ctrbootmanager: bool,
    pub has_reinand_files: bool,
    pub has_emunand_split: bool,
    pub likely_emunand_migrated: bool,
    pub region: Region,
    pub model: ConsoleModel,
    pub id0_folders: Vec<Id0Entry>,
    pub homebrew_apps: Vec<HomebrewApp>,
    pub installed_modern_titles: Vec<String>,
    pub legacy_clutter: Vec<LegacyClutterItem>,
    pub recommended_track: RecommendedTrack,
    pub summary: String,
    pub warnings: Vec<String>,
}

fn is_hex_32(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

// A partial byte count may be shown as an estimate but must never decide the NAND role.
fn bounded_size(path: &Path, depth: usize, remaining: &mut usize) -> (u64, bool) {
    if depth > 24 || *remaining == 0 {
        return (0, false);
    }
    *remaining -= 1;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return (0, false);
    };
    if meta.is_file() {
        return (meta.len(), true);
    }
    if !meta.is_dir() {
        return (0, false);
    }
    let Ok(entries) = fs::read_dir(path) else {
        return (0, false);
    };
    let mut total = 0u64;
    let mut complete = true;
    for entry in entries {
        if *remaining == 0 {
            return (total, false);
        }
        let Ok(entry) = entry else {
            return (total, false);
        };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("._") || name == ".DS_Store" {
            *remaining -= 1;
            continue;
        }
        let (bytes, fully_scanned) = bounded_size(&entry.path(), depth + 1, remaining);
        total = total.saturating_add(bytes);
        complete &= fully_scanned;
    }
    (total, complete)
}

const MAX_SIZE_ENTRIES: usize = 100_000;

pub(crate) fn dir_size_bytes(path: &Path) -> u64 {
    let mut remaining = MAX_SIZE_ENTRIES;
    bounded_size(path, 0, &mut remaining).0
}

/// Scans `boot.firm` bytes for an ASCII `"Luma3DS v<version>"` string,
/// skipping printf format templates such as `"Luma3DS v%d.%d"`.
pub fn parse_luma_version_from_bytes(bytes: &[u8]) -> Option<String> {
    const PREFIX: &[u8] = b"Luma3DS v";
    let mut offset = 0usize;
    while let Some(pos) = bytes[offset..]
        .windows(PREFIX.len())
        .position(|w| w == PREFIX)
    {
        let start = offset + pos + PREFIX.len();
        let rest = &bytes[start..];
        let mut ver = String::new();
        for &b in rest.iter().take(24) {
            if b.is_ascii_alphanumeric() || b == b'.' || b == b'-' {
                ver.push(b as char);
            } else {
                break;
            }
        }
        if ver.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return Some(ver);
        }
        offset = offset + pos + 1;
    }
    None
}

fn read_luma_version(boot_firm: &Path) -> Option<String> {
    let bytes = fs::read(boot_firm).ok()?;
    parse_luma_version_from_bytes(&bytes)
}

/// Scans `GodMode9.firm` bytes for an ASCII `"GodMode9 v<version>"` string.
pub fn parse_godmode9_version_from_bytes(bytes: &[u8]) -> Option<String> {
    const PREFIX: &[u8] = b"GodMode9 v";
    let mut offset = 0usize;
    while let Some(pos) = bytes[offset..]
        .windows(PREFIX.len())
        .position(|w| w == PREFIX)
    {
        let start = offset + pos + PREFIX.len();
        let rest = &bytes[start..];
        let mut ver = String::new();
        for &b in rest.iter().take(24) {
            if b.is_ascii_alphanumeric() || b == b'.' || b == b'-' {
                ver.push(b as char);
            } else {
                break;
            }
        }
        if ver.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return Some(ver);
        }
        offset = offset + pos + 1;
    }
    None
}

fn read_godmode9_version(gm9_firm: &Path) -> Option<String> {
    let bytes = fs::read(gm9_firm).ok()?;
    parse_godmode9_version_from_bytes(&bytes)
}

fn parse_menuhax_ropbin(filename: &str) -> (Option<Region>, Option<ConsoleModel>) {
    let lower = filename.to_ascii_lowercase();
    if !lower.starts_with("ropbinpayload_menuhax_") || !lower.ends_with(".bin") {
        return (None, None);
    }
    let region = if lower.contains("_eur") {
        Some(Region::Eur)
    } else if lower.contains("_usa") {
        Some(Region::Usa)
    } else if lower.contains("_jpn") {
        Some(Region::Jpn)
    } else if lower.contains("_kor") {
        Some(Region::Kor)
    } else if lower.contains("_twn") {
        Some(Region::Twn)
    } else if lower.contains("_chn") {
        Some(Region::Chn)
    } else {
        None
    };

    let model = if lower.contains("new3ds") {
        Some(ConsoleModel::New3ds)
    } else if lower.contains("old3ds") {
        Some(ConsoleModel::Old3ds)
    } else {
        None
    };

    (region, model)
}

fn classify_homebrew_app(name: &str) -> (AppCategory, &'static str) {
    let lower = name.trim_end_matches(".3dsx").to_ascii_lowercase();
    match lower.as_str() {
        "aura" => (AppCategory::Modern, "Aura 3DS Glass Prism Launcher"),
        "universal-updater" => (AppCategory::Modern, "On-console homebrew & CFW updater"),
        "checkpoint" => (AppCategory::Modern, "Modern 3DS/DS save manager"),
        "anemone3ds" => (AppCategory::Modern, "Modern theme & splash manager"),
        "ftpd" => (AppCategory::Modern, "Modern FTP server"),
        "godmode9" => (AppCategory::Modern, "System NAND & SD tool"),
        "homebrew_launcher" => (AppCategory::Modern, "Homebrew Launcher wrapper"),
        "nimbus" => (AppCategory::Modern, "Pretendo account switcher"),
        "emunand9" => (
            AppCategory::Legacy,
            "Legacy 2016 EmuNAND tool (replaced by GodMode9)",
        ),
        "menuhax_manager" => (AppCategory::Legacy, "Legacy MenuHax installer"),
        "pastacfw" | "minipasta" => (AppCategory::Legacy, "Legacy 2015/2016 CFW loader"),
        "sysupdater" | "safesysupdater" | "sysupdater-julian20" => (
            AppCategory::Legacy,
            "Dangerous legacy firmware downgrader — do not run",
        ),
        "ftbrony" => (AppCategory::Legacy, "Legacy FTP tool (replaced by FTPD)"),
        "installmii" => (AppCategory::Legacy, "Legacy homebrew downloader"),
        "ciangel" => (AppCategory::Legacy, "Defunct CDN CIA downloader"),
        "reinand" => (AppCategory::Legacy, "Legacy ReiNand launcher"),
        "3ds_homemenu_extdatatool" => (AppCategory::Legacy, "Legacy HOME Menu extdata tool"),
        "installer" | "qtm" => (AppCategory::Legacy, "Legacy 2016 exploit helper"),
        "fbi" => (
            AppCategory::Other,
            "Title manager (replace with latest CIA via Finalizing Setup)",
        ),
        "gameyob" => (AppCategory::Other, "Game Boy / Game Boy Color emulator"),
        "citragb" => (AppCategory::Other, "GBA emulator"),
        "yeti3ds" => (AppCategory::Other, "3DS homebrew game"),
        _ => (AppCategory::Other, "Homebrew app"),
    }
}

fn scan_id0_folders(root: &Path) -> (Vec<Id0Entry>, Option<Region>) {
    let n3ds_dir = root.join("Nintendo 3DS");
    let Ok(entries) = fs::read_dir(&n3ds_dir) else {
        return (Vec::new(), None);
    };

    let mut remaining = MAX_SIZE_ENTRIES;
    let mut sizes_complete = true;
    let mut id0s = Vec::new();
    let mut detected_region: Option<Region> = None;

    for entry in entries.flatten() {
        let id0 = entry.file_name().to_string_lossy().into_owned();
        if !is_hex_32(&id0) {
            continue;
        }
        let id0_path = entry.path();
        if !id0_path.is_dir() {
            continue;
        }
        let (size_bytes, complete) = bounded_size(&id0_path, 0, &mut remaining);
        sizes_complete &= complete;
        let mut id1s = Vec::new();
        let mut menuhax_extdata_paths = Vec::new();

        if let Ok(sub_entries) = fs::read_dir(&id0_path) {
            for sub in sub_entries.flatten() {
                let id1 = sub.file_name().to_string_lossy().into_owned();
                if !is_hex_32(&id1) || !sub.path().is_dir() {
                    continue;
                }
                id1s.push(id1.clone());

                let ext_root = sub.path().join("extdata").join("00000000");
                if let Ok(ext_entries) = fs::read_dir(&ext_root) {
                    for ext in ext_entries.flatten() {
                        let ext_id = ext.file_name().to_string_lossy().into_owned();
                        if let Some(reg) = Region::from_extdata_id(&ext_id)
                            && ext.path().is_dir()
                        {
                            if detected_region.is_none() {
                                detected_region = Some(reg);
                            }
                            menuhax_extdata_paths.push(format!(
                                "Nintendo 3DS/{id0}/{id1}/extdata/00000000/{ext_id}"
                            ));
                        }
                    }
                }
            }
        }
        id1s.sort();
        menuhax_extdata_paths.sort();

        id0s.push(Id0Entry {
            id0,
            id1s,
            size_bytes,
            menuhax_extdata_paths,
            likely_role: NandRole::Unknown,
        });
    }

    id0s.sort_by(|a, b| a.id0.cmp(&b.id0));

    if id0s.len() == 1 {
        id0s[0].likely_role = NandRole::SingleNand;
    } else if id0s.len() >= 2 && sizes_complete {
        // Heuristic: the smaller ID0 (especially if it holds HOME Menu extdata while the other is
        // much larger with installed games) is usually the legacy 9.2.0 SysNAND, and the larger
        // folder holds EmuNAND games.
        let min_idx = id0s
            .iter()
            .enumerate()
            .min_by_key(|(_, e)| e.size_bytes)
            .map(|(idx, _)| idx);
        let max_size = id0s.iter().map(|e| e.size_bytes).max().unwrap_or(0);
        let min_size = id0s.iter().map(|e| e.size_bytes).min().unwrap_or(0);

        if let Some(idx) = min_idx
            && (max_size > min_size.saturating_mul(2)
                || !id0s[idx].menuhax_extdata_paths.is_empty())
        {
            for (i, entry) in id0s.iter_mut().enumerate() {
                entry.likely_role = if i == idx {
                    NandRole::LikelySysNand
                } else {
                    NandRole::LikelyEmuNand
                };
            }
        }
    }

    (id0s, detected_region)
}

fn scan_homebrew_apps(root: &Path) -> Vec<HomebrewApp> {
    let dir = root.join("3ds");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut apps = Vec::new();
    let mut seen = BTreeSet::new();

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("._") {
            continue;
        }
        let path = entry.path();
        if !path.is_dir() && !name.to_ascii_lowercase().ends_with(".3dsx") {
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        let (category, note) = classify_homebrew_app(&name);
        apps.push(HomebrewApp {
            rel_path: format!("3ds/{name}"),
            name,
            category,
            note: note.into(),
        });
    }
    apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    apps
}

pub fn known_title_name(low_id: &str) -> Option<&'static str> {
    match low_id {
        "000a0a00" => Some("Aura"),
        "04391700" => Some("Universal-Updater"),
        "0bcfff00" => Some("Checkpoint"),
        "0bafe000" | "000afe00" => Some("Anemone3DS"),
        "0beef500" => Some("FTPD"),
        "0d921e00" => Some("Homebrew Launcher"),
        "0f800100" => Some("FBI"),
        _ => None,
    }
}

fn scan_installed_modern_titles(root: &Path, id0_folders: &[Id0Entry]) -> Vec<String> {
    let mut found = BTreeSet::new();
    for id0_entry in id0_folders {
        for id1 in &id0_entry.id1s {
            let title_dir = root
                .join("Nintendo 3DS")
                .join(&id0_entry.id0)
                .join(id1)
                .join("title")
                .join("00040000");
            let Ok(entries) = fs::read_dir(&title_dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let low_id = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if !crate::browse::installed_app(&entry.path()) {
                    continue;
                }
                let title_name = known_title_name(&low_id);
                if let Some(name) = title_name {
                    found.insert(name.to_string());
                }
            }
        }
    }
    found.into_iter().collect()
}

fn detect_nand_backup(root: &Path) -> bool {
    for rel_dir in ["gm9/backups", "gm9/out"] {
        let Ok(entries) = fs::read_dir(root.join(rel_dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with("._") {
                continue;
            }
            if name.contains("sysnand") && name.ends_with(".bin") && entry.path().is_file() {
                return true;
            }
        }
    }
    false
}

fn detect_luma_autoboot_emunand(root: &Path) -> bool {
    let Ok(bytes) = fs::read(root.join("luma/config.ini")) else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim().eq_ignore_ascii_case("autoboot_emunand")
        {
            let val = v.trim();
            return val == "1" || val.eq_ignore_ascii_case("true");
        }
    }
    false
}

fn legacy_3ds_app_reason(stem_lower: &str) -> Option<&'static str> {
    match stem_lower {
        "sysupdater" | "safesysupdater" | "sysupdater-julian20" => {
            Some("Dangerous legacy firmware downgrader — do not run")
        }
        "emunand9" => Some("Legacy 2016 EmuNAND tool replaced by GodMode9"),
        "menuhax_manager" => Some("Legacy MenuHax installer"),
        "pastacfw" | "minipasta" => Some("Legacy 2015/2016 CFW loader"),
        "ftbrony" => Some("Legacy FTP tool replaced by FTPD"),
        "installmii" => Some("Legacy homebrew downloader"),
        "ciangel" => Some("Defunct CDN CIA downloader"),
        "reinand" => Some("Legacy ReiNand launcher"),
        "3ds_homemenu_extdatatool" => Some("Legacy HOME Menu extdata tool"),
        "installer" | "qtm" => Some("Legacy 2016 exploit helper"),
        _ => None,
    }
}

fn scan_legacy_clutter(root: &Path, luma_active: bool) -> Vec<LegacyClutterItem> {
    let candidates: &[(&str, &str)] = &[
        ("ReiNand.dat", "Legacy 2016 ReiNand CFW payload"),
        ("rei", "Legacy ReiNand firmware & patches folder"),
        (
            "arm9loaderhax.bin",
            "Legacy A9LH payload (replaced by boot.firm)",
        ),
        ("boot.cfg", "Legacy CtrBootManager configuration"),
        ("bhbl.3dsx", "Legacy boot-homebrew launcher binary"),
        ("menuhax_padcfg.bin", "Legacy MenuHax button configuration"),
        ("webkithax_tmp.bin", "Legacy browser exploit temp file"),
        (
            "updates",
            "Old 2016 firmware downgrade .cia cache — no longer needed",
        ),
        (
            "3ds Hax_2",
            "Duplicate backup copy of legacy 2016 homebrew apps",
        ),
        ("CIAngel", "Defunct 2016 CDN downloader folder"),
        ("repo.list", "Legacy homebrew repo list"),
    ];

    let mut out = Vec::new();
    for &(rel, reason) in candidates {
        let p = root.join(rel);
        if p.exists() {
            out.push(LegacyClutterItem {
                rel_path: rel.into(),
                is_dir: p.is_dir(),
                size_bytes: dir_size_bytes(&p),
                reason: reason.into(),
            });
        }
    }

    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("._") || name.starts_with('.') {
                continue;
            }
            let lower = name.to_ascii_lowercase();
            let p = entry.path();
            if lower.starts_with("ropbinpayload_menuhax_") {
                out.push(LegacyClutterItem {
                    rel_path: name,
                    is_dir: p.is_dir(),
                    size_bytes: dir_size_bytes(&p),
                    reason: "Legacy MenuHax ROP payload".into(),
                });
            } else if luma_active
                && p.is_file()
                && (name == "SafeB9SInstaller.bin"
                    || name == "otherapp.bin"
                    || (lower.starts_with("soundhax-") && lower.ends_with(".m4a")))
            {
                out.push(LegacyClutterItem {
                    rel_path: name,
                    is_dir: false,
                    size_bytes: dir_size_bytes(&p),
                    reason:
                        "Phase 1 boot9strap staging file — no longer needed once Luma3DS is active"
                            .into(),
                });
            }
        }
    }

    if let Ok(entries) = fs::read_dir(root.join("3ds")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.starts_with("._") {
                continue;
            }
            let p = entry.path();
            let lower = name.to_ascii_lowercase();
            if !p.is_dir() && !lower.ends_with(".3dsx") {
                continue;
            }
            let stem = lower.strip_suffix(".3dsx").unwrap_or(&lower);
            if let Some(reason) = legacy_3ds_app_reason(stem) {
                out.push(LegacyClutterItem {
                    rel_path: format!("3ds/{name}"),
                    is_dir: p.is_dir(),
                    size_bytes: dir_size_bytes(&p),
                    reason: reason.into(),
                });
            }
        }
    }

    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    out
}

fn find_existing_cheat_db(root: &Path) -> Option<String> {
    const CHEAT_PATHS: &[&str] = &[
        "TTMenu/usrcheat.dat",
        "_pico/usrcheat.dat",
        "_nds/akmenunext/cheats/usrcheat.dat",
        "__rpg/cheats/usrcheat.dat",
        "__aio/cheats/usrcheat.dat",
        "_dsone/usrcheat.dat",
        "_dstwo/usrcheat.dat",
        "R4iMenu/usrcheat.dat",
        "_nds/TWiLightMenu/extras/usrcheat.dat",
        "usrcheat.dat",
    ];
    for &rel in CHEAT_PATHS {
        let p = root.join(rel);
        if p.is_file() {
            return Some(rel.into());
        }
    }
    None
}

fn scan_legacy_m3_dot0_saves(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for dir_rel in ["", "Games", "roms/nds"] {
        let dir_path = if dir_rel.is_empty() {
            root.to_path_buf()
        } else {
            root.join(dir_rel)
        };
        let Ok(entries) = fs::read_dir(&dir_path) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.starts_with("._") {
                continue;
            }
            if !entry.path().is_file() {
                continue;
            }
            if let Some(stem) = name.strip_suffix(".0") {
                let has_rom = dir_path.join(format!("{stem}.nds")).is_file()
                    || dir_path.join(format!("{stem}.NDS")).is_file();
                let has_sav = dir_path.join(format!("{stem}.sav")).is_file()
                    || dir_path.join(format!("{stem}.SAV")).is_file();
                if has_rom && !has_sav {
                    let rel = if dir_rel.is_empty() {
                        name
                    } else {
                        format!("{dir_rel}/{name}")
                    };
                    found.push(rel);
                    if found.len() >= 64 {
                        found.sort();
                        return found;
                    }
                }
            }
        }
    }
    found.sort();
    found
}

fn scan_detected_kernels(root: &Path) -> (Vec<String>, Vec<String>) {
    let mut kernels = Vec::new();

    if root.join("SYSTEM/m3sakura.dat").is_file()
        || root.join("SYSTEM/G003_gba.gb").is_file()
        || root.join("SYSTEM/menu.eng").is_file()
        || root.join("SYSTEM/font").is_dir()
    {
        kernels.push("M3 Sakura".into());
    }
    if root.join("TTMenu/TTMenu.dat").is_file()
        || root.join("TTMenu/m3dldi.dat").is_file()
        || root.join("YSMenu.nds").is_file()
        || root.join("TTMenu.dat").is_file()
    {
        kernels.push("YSMenu".into());
    }
    if root.join("R4iMenu").is_dir() {
        kernels.push("R4iMenu".into());
    }
    if root.join("_nds/akmenunext").is_dir() {
        kernels.push("AKMenu-Next".into());
    }
    if root.join("_nds/TWiLightMenu").is_dir() {
        kernels.push("TWiLight Menu++".into());
    }
    if root.join("_pico/picoLoader9.bin").is_file() && !root.join("_nds/akmenunext").is_dir() {
        kernels.push("Pico-Launcher".into());
    }
    if root.join("__aio").is_dir() {
        kernels.push("AKAIO".into());
    }
    if root.join("__rpg").is_dir() {
        if root.join("akmenu4.nds").is_file() {
            kernels.push("BL2CK OS".into());
        } else {
            kernels.push("Wood R4".into());
        }
    }
    if root.join("_dsone").is_dir() {
        kernels.push("Evolution OS (DSONE)".into());
    }
    if root.join("_dstwo").is_dir() {
        kernels.push("Evolution OS (DSTWO)".into());
    }
    if root.join("EDGE.DAT").is_file() {
        kernels.push("EDGE OS".into());
    }
    if root.join("update.evo").is_file() {
        kernels.push("CycloDS Evolution".into());
    }
    if root.join("sg_system").is_dir() {
        kernels.push("Stargate 3DS".into());
    }

    // Enumerate only known replaceable kernel system files/folders so ROMs, saves,
    // /3ds, /Games, /roms, and /_pico/biosnds7.rom or usrcheat.dat are never quarantined.
    const KERNEL_SYSTEM_CANDIDATES: &[&str] = &[
        "SYSTEM",
        "TTMenu",
        "R4iMenu",
        "moonshl2",
        "__rpg",
        "__aio",
        "_dsone",
        "_dstwo",
        "sg_system",
        "_nds/akmenunext",
        "_nds/TWiLightMenu",
        "_nds/nds-bootstrap.nds",
        "_nds/nds-bootstrap-hb-release.nds",
        "_nds/nds-bootstrap-release.nds",
        "_pico/picoLoader7.bin",
        "_pico/picoLoader9.bin",
        "_pico/aplist.bin",
        "_pico/patchlist.bin",
        "_pico/savelist.bin",
        "_pico/themes",
        "_picoboot.nds",
        "_ds_menu.dat",
        "_dsmenu.dat",
        "_DS_MENU.DAT",
        "_DSMENU.DAT",
        "_ds_menu.sys",
        "boot.nds",
        "BOOT.NDS",
        "boot.eng",
        "boot.gb",
        "boot.jp",
        "loader.eng",
        "YSMenu.nds",
        "SRESET.DAT",
        "R4.dat",
        "r4.dat",
        "TTMenu.dat",
        "ttmenu.dat",
        "akmenu4.nds",
        "dsedgei.dat",
        "SCFW.SC",
        "scfw.sc",
        "EDGE.DAT",
        "ezds.dat",
        "update.evo",
        "system",
    ];

    let mut seen = BTreeSet::new();
    let mut paths = Vec::new();
    for &rel in KERNEL_SYSTEM_CANDIDATES {
        let p = root.join(rel);
        if p.exists() && seen.insert(rel.to_string()) {
            paths.push(rel.to_string());
        }
    }

    (kernels, paths)
}

/// Performs a read-only inspection of an SD card or flashcart directory with auto-detection.
pub fn inspect_card(root: &Path) -> Result<CardReport, CoreError> {
    inspect_card_for_target(root, None)
}

fn read_uf2_board_info(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(2)
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines.join(" · "))
    }
}

/// Keep the root identity opaque across JS IPC (inode numbers can exceed 2^53).
pub fn root_token(root: &Path) -> Result<String, CoreError> {
    let meta = fs::symlink_metadata(root).map_err(|e| CoreError::new(ErrorCode::Io,e.to_string()))?;
    if !meta.is_dir() {
        return Err(CoreError::new(ErrorCode::InvalidPathReference,"Choose a real card directory."));
    }
    #[cfg(unix)] {
        use std::os::unix::fs::MetadataExt;
        let key = format!("{:x}-{:x}",meta.dev(),meta.ino());
        #[cfg(target_os = "macos")]
        if root.parent()==Some(Path::new("/Volumes")) {
            // FAT roots often reuse inode 2 and a reinserted reader may get the same BSD device.
            let output=std::process::Command::new("/usr/sbin/diskutil")
                .args(["info","-plist"]).arg(root).output().map_err(|e|CoreError::new(ErrorCode::Io,e.to_string()))?;
            if !output.status.success() {return Err(CoreError::new(ErrorCode::Io,"Could not confirm the mounted volume."))}
            let plist=String::from_utf8_lossy(&output.stdout);
            if let Some(uuid)=plist.split_once("<key>VolumeUUID</key>")
                .and_then(|(_,v)|v.trim_start().strip_prefix("<string>")).and_then(|s|s.split_once("</string>")).map(|x|x.0) {
                let hashed=crate::sha256_hex(uuid.to_ascii_lowercase().as_bytes());
                return Ok(format!("{key}.{}",&hashed[..16]));
            }
        }
        Ok(key)
    }
    #[cfg(not(unix))] {
        let created = meta.created().map_err(|e| CoreError::new(ErrorCode::Io,e.to_string()))?;
        Ok(format!("{created:?}"))
    }
}

pub fn empty_setup_root(root: &Path) -> bool {
    fs::read_dir(root).is_ok_and(|mut entries| entries.all(|entry| {
        entry.is_ok_and(|item| matches!(item.file_name().to_str(),
            Some(".DS_Store" | ".Spotlight-V100" | ".fseventsd")) &&
            item.file_type().is_ok_and(|kind| !kind.is_symlink()))
    }))
}

pub fn detect_card_target(root: &Path) -> DeviceTarget {
    let markers = TargetMarkers::read(root);
    let legacy = !markers.is_console() && fs::read_dir(root).is_ok_and(|mut entries| {
        entries.any(|entry| entry.is_ok_and(|item| {
            let (region,model) = parse_menuhax_ropbin(&item.file_name().to_string_lossy());
            region.is_some() || model.is_some()
        }))
    });
    markers.target(root, legacy)
}

struct TargetMarkers {
    has_n3ds_dir: bool,
    has_boot_firm: bool,
    has_a9lh_payload: bool,
    has_reinand_files: bool,
    m3_has_sakura: bool,
    m3_has_sakura_or_shim: bool,
    m3_has_ysmenu: bool,
    dspico_has_picoboot: bool,
    dspico_has_loader: bool,
    is_uf2_bootloader: bool,
    has_menuhax_config: bool,
}

impl TargetMarkers {
    fn read(root: &Path) -> Self {
        let has_n3ds_dir = root.join("Nintendo 3DS").is_dir();
        let has_boot_firm = root.join("boot.firm").is_file();
        let has_a9lh_payload = root.join("arm9loaderhax.bin").is_file();
        let has_reinand_files = root.join("ReiNand.dat").is_file() || root.join("rei").is_dir();
        let m3_has_sakura = root.join("SYSTEM/G003_gba.gb").is_file()
            || root.join("SYSTEM/font").is_dir()
            || root.join("SYSTEM/menu.eng").is_file()
            || root.join("SYSTEM/m3sakura.dat").is_file();
        let m3_has_sakura_or_shim = m3_has_sakura || root.join("SYSTEM/g6dsload.eng").is_file();
        let m3_has_ysmenu =
            root.join("TTMenu/m3dldi.dat").is_file() || root.join("YSMenu.nds").is_file();
        let dspico_has_picoboot = root.join("_picoboot.nds").is_file();
        let dspico_has_loader = root.join("_pico/picoLoader7.bin").is_file()
            && root.join("_pico/picoLoader9.bin").is_file();
        let is_uf2_bootloader = root.join("INFO_UF2.TXT").is_file();
        Self {
            has_n3ds_dir,
            has_boot_firm,
            has_a9lh_payload,
            has_reinand_files,
            m3_has_sakura,
            m3_has_sakura_or_shim,
            m3_has_ysmenu,
            dspico_has_picoboot,
            dspico_has_loader,
            is_uf2_bootloader,
            has_menuhax_config: root.join("menuhax_padcfg.bin").is_file(),
        }
    }

    fn is_console(&self) -> bool {
        self.has_n3ds_dir
            || self.has_boot_firm
            || self.has_reinand_files
            || self.has_a9lh_payload
            || self.has_menuhax_config
    }

    fn target(&self, root: &Path, has_menuhax_ropbin: bool) -> DeviceTarget {
        if self.is_console() || has_menuhax_ropbin {
            DeviceTarget::Nintendo3ds
        } else if self.is_uf2_bootloader {
            DeviceTarget::DspicoUf2
        } else if root.join("_dstwo").is_dir() {
            DeviceTarget::SupercardDstwo
        } else if root.join("_dsone").is_dir()
            || root.join("SCFW.SC").is_file()
            || root.join("scfw.sc").is_file()
        {
            DeviceTarget::SupercardDsone
        } else if root.join("R4iMenu").is_dir() {
            DeviceTarget::DsttiDemon
        } else if root.join("__aio").is_dir() {
            DeviceTarget::Acekard2i
        } else if root.join("sg_system").is_dir() {
            DeviceTarget::Stargate3ds
        } else if root.join("EDGE.DAT").is_file() || root.join("update.evo").is_file() {
            DeviceTarget::CyclodsEdge
        } else if root.join("ezds.dat").is_file() {
            DeviceTarget::EzflashParallel
        } else if self.m3_has_sakura_or_shim || self.m3_has_ysmenu {
            DeviceTarget::M3dsReal
        } else if root.join("TTMenu").is_dir()
            && (root.join("R4.dat").is_file() || root.join("r4.dat").is_file())
        {
            DeviceTarget::DsttiDemon
        } else if root.join("TTMenu").is_dir()
            || root.join("TTMenu.dat").is_file()
            || root.join("ttmenu.dat").is_file()
        {
            DeviceTarget::DsttiClone
        } else if (root.join("_picoboot.nds").is_file() && root.join("_ds_menu.dat").is_file())
            || (root.join("__rpg").is_dir() && root.join("_DSMENU.DAT").is_file())
        {
            DeviceTarget::Ace3dsR4ils
        } else if root.join("__rpg").is_dir() && root.join("akmenu4.nds").is_file() {
            DeviceTarget::Bl2ckClone
        } else if self.dspico_has_picoboot || self.dspico_has_loader {
            DeviceTarget::DspicoSd
        } else if root.join("__rpg").is_dir() {
            DeviceTarget::Ace3dsR4ils
        } else {
            DeviceTarget::Unknown
        }
    }
}

/// Performs a read-only inspection of a volume, optionally overriding the target device profile.
pub fn inspect_card_for_target(
    root: &Path,
    target_override: Option<DeviceTarget>,
) -> Result<CardReport, CoreError> {
    if !root.is_dir() {
        return Err(CoreError::new(
            ErrorCode::NotFound,
            format!("SD card path does not exist: {}", root.display()),
        ));
    }

    let token = root_token(root)?;
    let markers = TargetMarkers::read(root);
    let TargetMarkers {
        has_n3ds_dir,
        has_boot_firm,
        has_a9lh_payload,
        has_reinand_files,
        m3_has_sakura,
        m3_has_sakura_or_shim,
        m3_has_ysmenu,
        dspico_has_picoboot,
        dspico_has_loader,
        is_uf2_bootloader,
        ..
    } = markers;
    let boot_firm_path = root.join("boot.firm");
    let has_boot_3dsx = root.join("boot.3dsx").is_file();
    let has_luma_config =
        root.join("luma/config.ini").is_file() || root.join("luma/config.bin").is_file();
    let luma_autoboot_emunand = detect_luma_autoboot_emunand(root);
    let has_boot9strap_files = root.join("boot9strap/boot9strap.firm").is_file();
    let gm9_firm_path = root.join("luma/payloads/GodMode9.firm");
    let has_godmode9 = gm9_firm_path.is_file();
    let has_aura_3dsx =
        root.join("3ds/Aura/Aura.3dsx").is_file() || root.join("3ds/Aura.3dsx").is_file();
    let has_aura_cia_staged = root.join("cias/Aura.cia").is_file();
    let has_aura_twl_bridge = root.join("_aura/AURA_TWL_BRIDGE.nds").is_file();
    let has_finalize_staged = root.join("finalize.romfs").is_file()
        && root.join("luma/payloads/x_finalize_helper.firm").is_file();
    let has_finalize_script = root.join("gm9/scripts/finalize.gm9").is_file();
    let has_nand_backup = detect_nand_backup(root);

    let has_ctrbootmanager = root.join("boot.cfg").is_file();

    let mut menuhax_region: Option<Region> = None;
    let mut menuhax_model: Option<ConsoleModel> = None;
    let mut has_menuhax_ropbin = false;

    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let (reg, mdl) = parse_menuhax_ropbin(&name);
            if reg.is_some() || mdl.is_some() {
                has_menuhax_ropbin = true;
                if menuhax_region.is_none() {
                    menuhax_region = reg;
                }
                if menuhax_model.is_none() {
                    menuhax_model = mdl;
                }
            }
        }
    }

    let has_menuhax_files = has_menuhax_ropbin || markers.has_menuhax_config;
    let luma_version = if has_boot_firm {
        read_luma_version(&boot_firm_path)
    } else {
        None
    };
    let godmode9_version = if has_godmode9 {
        read_godmode9_version(&gm9_firm_path)
    } else {
        None
    };

    let (id0_folders, extdata_region) = scan_id0_folders(root);
    let region = menuhax_region.or(extdata_region).unwrap_or(Region::Unknown);
    let model = menuhax_model.unwrap_or(ConsoleModel::Unknown);
    let has_emunand_split = id0_folders.len() >= 2 || root.join("rei/emunand").is_dir();
    let likely_emunand_migrated = has_boot_firm
        && has_luma_config
        && has_godmode9
        && !has_reinand_files
        && !root.join("rei/emunand").is_dir()
        && id0_folders.len() >= 2;

    let homebrew_apps = scan_homebrew_apps(root);
    let installed_modern_titles = scan_installed_modern_titles(root, &id0_folders);
    let has_aura_cia_installed = installed_modern_titles.iter().any(|t| t == "Aura");
    let legacy_clutter = scan_legacy_clutter(root, has_boot_firm && has_luma_config);

    // M3DS Real & DSpico / UF2 markers
    let m3_has_pico = root.join("_picoboot.nds").is_file()
        && root.join("_pico/picoLoader9.bin").is_file()
        && m3_has_sakura_or_shim;

    let has_akmenu = root.join("_nds/akmenunext").is_dir();

    let (detected_kernels, detected_kernel_paths) = scan_detected_kernels(root);
    let cheat_db_rel_path = find_existing_cheat_db(root);
    let legacy_m3_dot0_saves = scan_legacy_m3_dot0_saves(root);

    let is_uf2_bootloader = is_uf2_bootloader && !markers.is_console() && !has_menuhax_ropbin;
    let info_uf2_path = root.join("INFO_UF2.TXT");
    let uf2_board_info = if is_uf2_bootloader {
        read_uf2_board_info(&info_uf2_path)
    } else {
        None
    };

    let is_3ds_card = markers.is_console() || has_menuhax_ropbin;

    let detected_target = markers.target(root, has_menuhax_ropbin);

    let target = match target_override {
        Some(t) if t != DeviceTarget::Unknown => t,
        _ => detected_target,
    };

    let cfw = if has_boot_firm {
        CfwKind::Luma3ds
    } else if has_reinand_files {
        CfwKind::ReiNand
    } else if has_a9lh_payload {
        CfwKind::Arm9LoaderHax
    } else if has_menuhax_files {
        CfwKind::MenuHaxOnly
    } else if has_n3ds_dir {
        CfwKind::Stock
    } else {
        CfwKind::Unknown
    };

    let has_universal_updater = homebrew_apps
        .iter()
        .any(|a| a.name.eq_ignore_ascii_case("Universal-Updater"))
        || installed_modern_titles
            .iter()
            .any(|t| t == "Universal-Updater");

    let recommended_track = if !is_3ds_card {
        RecommendedTrack::NotA3dsCard
    } else if has_boot_firm {
        if has_emunand_split && !likely_emunand_migrated {
            RecommendedTrack::MoveEmuNandPending
        } else if !has_universal_updater || !has_godmode9 {
            RecommendedTrack::FinalizePending
        } else {
            RecommendedTrack::LumaUpdate
        }
    } else if has_a9lh_payload && (has_menuhax_files || has_reinand_files) {
        RecommendedTrack::NeedsHardwareCheck
    } else if has_a9lh_payload {
        RecommendedTrack::A9lhToB9sMigration
    } else {
        RecommendedTrack::SoundhaxMigration
    };

    let mut warnings = Vec::new();
    if homebrew_apps.iter().any(|a| {
        matches!(
            a.name.to_ascii_lowercase().as_str(),
            "sysupdater" | "safesysupdater" | "sysupdater-julian20"
        )
    }) {
        warnings.push(
            "Legacy firmware downgraders (sysUpdater) are on this card — do not launch them on your 3DS."
                .into(),
        );
    }
    if has_emunand_split && has_boot_firm {
        if likely_emunand_migrated {
            warnings.push(
                "An extra pre-migration Nintendo 3DS ID0 folder is still on the card (optional leftover after Move EmuNAND)."
                    .into(),
            );
        } else {
            warnings.push(
                "Luma3DS is present, but multiple Nintendo 3DS ID0 folders (EmuNAND split) are still on the card."
                    .into(),
            );
        }
    }
    if has_a9lh_payload && has_menuhax_files && !has_boot_firm {
        warnings.push(
            "Both MenuHax and arm9loaderhax.bin were found. Run the 5-second 'boot without SD' check to confirm whether A9LH is installed."
                .into(),
        );
    }
    if luma_autoboot_emunand {
        warnings.push(
            "Luma3DS is set to Autoboot EmuNAND (System Settings will show 'Emu'). Hold (Select) on boot and uncheck 'Autoboot EmuNAND' to boot into SysNAND ('Sys')."
                .into(),
        );
    }

    let mut summary = match recommended_track {
        RecommendedTrack::NotA3dsCard => {
            "This folder does not look like a Nintendo 3DS SD card.".into()
        }
        RecommendedTrack::NeedsHardwareCheck => {
            "Legacy ReiNand + MenuHax setup detected (with arm9loaderhax.bin). Confirm whether the 3DS boots without the SD card to choose the safe upgrade path.".into()
        }
        RecommendedTrack::SoundhaxMigration => {
            "Legacy MenuHax / ReiNand setup ready to upgrade to boot9strap + Luma3DS via Soundhax.".into()
        }
        RecommendedTrack::A9lhToB9sMigration => {
            "Legacy arm9loaderhax (A9LH) payload detected. Follow the A9LH-to-B9S upgrade path before modernizing.".into()
        }
        RecommendedTrack::MoveEmuNandPending => {
            "Luma3DS is installed, and an EmuNAND split is still present. Stage GodMode9 to move EmuNAND to SysNAND.".into()
        }
        RecommendedTrack::FinalizePending => {
            if has_finalize_script {
                "Luma3DS + GodMode9 are active and finalize.gm9 is staged on the card. Launch GodMode9 (hold Start) and run Home -> Scripts... -> finalize to install modern homebrew CIAs.".into()
            } else {
                "boot9strap + Luma3DS detected, but modern homebrew (Universal-Updater / GodMode9) is incomplete. Run Finalize & Cleanup.".into()
            }
        }
        RecommendedTrack::LumaUpdate => {
            let luma_ver = luma_version
                .as_deref()
                .map(|v| format!("v{v}"))
                .unwrap_or_else(|| "installed".into());
            let gm9_note = match godmode9_version.as_deref() {
                Some(v) => format!(" + GodMode9 v{v}"),
                None if has_godmode9 => " + GodMode9".into(),
                None => String::new(),
            };
            let aura_note = if has_aura_3dsx || has_aura_cia_installed {
                " Aura is on this card."
            } else {
                ""
            };
            format!("Modern Luma3DS ({luma_ver}){gm9_note} setup detected.{aura_note}")
        }
    };

    let active_kernels_note = if detected_kernels.is_empty() {
        String::new()
    } else {
        format!(" Active kernels found: {}.", detected_kernels.join(", "))
    };

    match target {
        DeviceTarget::Nintendo3ds if !is_3ds_card => {
            summary = "No existing Nintendo 3DS folder detected yet. You can prepare a fresh Luma3DS + GodMode9 SD card for an already-modded 3DS, or boot the console once with this SD inserted first to initialize /Nintendo 3DS.".into();
        }
        DeviceTarget::M3dsReal => {
            summary = if has_akmenu && m3_has_sakura_or_shim && dspico_has_loader {
                "M3DS Real card with AKMenu-Next + Pico-Loader detected. You can update or cleanly switch kernels below.".into()
            } else if m3_has_sakura && m3_has_ysmenu {
                "M3DS Real card with M3 Sakura + YSMenu Dual-Boot detected. Update or switch cleanly to AKMenu-Next or Pico-Launcher.".into()
            } else if m3_has_ysmenu {
                "M3DS Real card with YSMenu detected. Update or switch cleanly between Sakura, AKMenu-Next, and Pico-Launcher.".into()
            } else if m3_has_pico {
                "M3DS Real card with Pico-Launcher detected. Update or switch cleanly to AKMenu-Next or Sakura + YSMenu.".into()
            } else if m3_has_sakura {
                "M3DS Real card with M3 Sakura detected (add YSMenu for late DS game compatibility, or migrate to AKMenu-Next / Pico-Launcher)."
                    .into()
            } else {
                "No M3DS Real kernel detected yet. Choose M3 Sakura + YSMenu Dual-Boot, YSMenu Standalone, AKMenu-Next, or Pico-Launcher to set it up."
                    .into()
            };
        }
        DeviceTarget::M3iZeroG003 => {
            summary = format!(
                "M3i Zero [GMP-Z003] profile selected. Use M3-G003 Pico-Launcher, AKMenu-Next, or Sakura + Pico-Launcher (do not install YSMenu on GMP-Z003).{active_kernels_note}"
            );
        }
        DeviceTarget::DspicoSd => {
            summary = if has_akmenu && dspico_has_picoboot && dspico_has_loader {
                "DSpico microSD setup detected (AKMenu-Next + Pico-Loader). Update to latest or switch cleanly to Pico-Launcher."
                    .into()
            } else if dspico_has_picoboot && dspico_has_loader {
                "DSpico microSD setup detected (Pico-Launcher + Pico-Loader). Update to latest or switch cleanly to AKMenu-Next."
                    .into()
            } else {
                "DSpico microSD card ready for Pico-Launcher or AKMenu-Next + Pico-Loader setup."
                    .into()
            };
        }
        DeviceTarget::DspicoUf2 => {
            summary =
                "RP2040 UF2 bootloader (RPI-RP2) detected. Flash Hybrid FW, Devkit FW, or a custom local .uf2 (e.g. self-built WRFUxxed)."
                    .into();
        }
        DeviceTarget::Ace3dsR4ils => {
            summary = format!(
                "Ace3DS+ / Ace3DS X / R4iLS profile selected. Supports Ace WoodR4 1.62, AKMenu-Next, and Pico-Launcher.{active_kernels_note}"
            );
        }
        DeviceTarget::DsttiDemon => {
            summary = format!(
                "DSTTi DEMON-HW profile selected (r4isdhc.com 2014+, r4i-sdhc.com, r4i-gold.eu). Choose timebomb-free R4iMenu, YSMenu 7.06, AKMenu-Next, or Pico-Launcher.{active_kernels_note}"
            );
        }
        DeviceTarget::DsttiClone => {
            summary = format!(
                "DSTT / DSTTi Clone profile selected. Supports RetroGameFan YSMenu 7.06, AKMenu-Next, and Pico-Launcher.{active_kernels_note}"
            );
        }
        DeviceTarget::R4idsCn => {
            summary = format!(
                "R4i Gold 3DS RTS / R4 Ultra (r4ids.cn) profile selected. Supports official Wood R4 1.64 (with RTS), AKMenu-Next, and Pico-Launcher.{active_kernels_note}"
            );
        }
        DeviceTarget::Acekard2i => {
            summary = format!(
                "Acekard 2 / 2.1 / 2i profile selected. Supports AKAIO 1.9.0 and Pico-Launcher.{active_kernels_note}"
            );
        }
        DeviceTarget::Bl2ckClone => {
            summary = format!(
                "BL2CK Clone (Acekard/R4iTT clone) profile selected. Use BL2CK 1.31.0, AKMenu-Next, or Pico-Launcher (never install YSMenu).{active_kernels_note}"
            );
        }
        DeviceTarget::R4Original => {
            summary = format!(
                "Original R4 / M3 Simply profile selected (max 2 GB non-SDHC microSD). Supports Wood R4 1.62, AKMenu-Next, and Pico-Launcher.{active_kernels_note}"
            );
        }
        DeviceTarget::SupercardDsone => {
            summary = format!(
                "SuperCard DSONE SDHC / DSONEi profile selected. Supports Evolution OS SP6 (with RTS), AKMenu-Next, and Pico-Launcher / YSMenu.{active_kernels_note}"
            );
        }
        DeviceTarget::SupercardDstwo => {
            summary = format!(
                "SuperCard DSTWO profile selected. Supports Evolution OS 1.14 with GBA/SNES CPU plugins.{active_kernels_note}"
            );
        }
        DeviceTarget::EzflashParallel => {
            summary = format!(
                "EZ-Flash Parallel profile selected. Update to Kernel 1.06+ (required to avoid save-patch brick bug) or install AKMenu-Next.{active_kernels_note}"
            );
        }
        DeviceTarget::CyclodsEdge => {
            summary = format!(
                "CycloDS Evolution / EDGE profile selected. Pair stock OS 2.3 with AKMenu-Next + nds-bootstrap for late DS titles.{active_kernels_note}"
            );
        }
        DeviceTarget::Stargate3ds => {
            summary = format!(
                "Stargate 3DS DS-mode profile selected (includes built-in ntrboot).{active_kernels_note}"
            );
        }
        DeviceTarget::Unknown if !is_3ds_card => {
            summary =
                "We couldn't automatically detect a 3DS or flashcart kernel on this card. Pick your console or flashcart below to see all safe options."
                    .into();
        }
        _ => {}
    }

    // Finder and Spotlight metadata can appear immediately after formatting.
    // Any other entry (including hidden saves), or a failed read, rules out empty setup.
    let is_empty = detected_target == DeviceTarget::Unknown && empty_setup_root(root);
    if token != root_token(root)? {
        return Err(CoreError::new(ErrorCode::UnsupportedState,"Card changed during inspection. Refresh drives."));
    }
    Ok(CardReport {
        root_token: token,
        is_empty,
        card_path: root.display().to_string(),
        target,
        detected_target,
        is_3ds_card,
        m3_has_sakura,
        m3_has_ysmenu,
        m3_has_pico,
        dspico_has_picoboot,
        dspico_has_loader,
        has_akmenu,
        is_uf2_bootloader,
        uf2_board_info,
        detected_kernels,
        detected_kernel_paths,
        cheat_db_rel_path,
        legacy_m3_dot0_saves,
        cfw,
        luma_version,
        godmode9_version,
        has_aura_3dsx,
        has_aura_cia_staged,
        has_aura_cia_installed,
        has_aura_twl_bridge,
        has_boot_firm,
        has_boot_3dsx,
        has_luma_config,
        luma_autoboot_emunand,
        has_boot9strap_files,
        has_godmode9,
        has_finalize_staged,
        has_finalize_script,
        has_nand_backup,
        has_a9lh_payload,
        has_menuhax_files,
        has_ctrbootmanager,
        has_reinand_files,
        has_emunand_split,
        likely_emunand_migrated,
        region,
        model,
        id0_folders,
        homebrew_apps,
        installed_modern_titles,
        legacy_clutter,
        recommended_track,
        summary,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn size_scan_bounds_entries_and_depth_before_inferring_nand_roles() {
        let temp = tempfile::tempdir().unwrap();
        let small = temp.path().join("Nintendo 3DS").join("a".repeat(32));
        let large = temp.path().join("Nintendo 3DS").join("b".repeat(32));
        std::fs::create_dir_all(&small).unwrap();
        std::fs::create_dir_all(&large).unwrap();
        std::fs::write(small.join("a"), [1]).unwrap();
        std::fs::write(large.join("b"), [2; 10]).unwrap();
        assert_eq!(super::bounded_size(&large, 0, &mut 1), (0, false));
        assert_eq!(super::bounded_size(&large, 0, &mut 2), (10, true));
        std::fs::create_dir_all(small.join("deep/".repeat(25))).unwrap();
        assert!(!super::bounded_size(&small, 0, &mut 100).1);
        let (ids, _) = super::scan_id0_folders(temp.path());
        assert_eq!(ids.len(), 2);
        assert!(ids.iter().all(|id| id.likely_role == super::NandRole::Unknown));
    }

    use super::*;
    use tempfile::tempdir;

    fn make_2016_reinand_card(root: &Path) {
        fs::write(root.join("ReiNand.dat"), b"reinand").unwrap();
        fs::create_dir_all(root.join("rei/emunand")).unwrap();
        fs::write(root.join("arm9loaderhax.bin"), b"a9lh").unwrap();
        fs::write(root.join("boot.cfg"), b"boot_config").unwrap();
        fs::write(root.join("bhbl.3dsx"), b"bhbl").unwrap();
        fs::write(root.join("boot.3dsx"), b"ctr").unwrap();
        fs::write(root.join("menuhax_padcfg.bin"), vec![0u8; 16]).unwrap();
        fs::write(
            root.join("ropbinpayload_menuhax_EUR12288_new3ds.bin"),
            vec![0u8; 64],
        )
        .unwrap();

        let sys_id0 = "a9def58231467d96fef0909d6ea9986d";
        let emu_id0 = "b99e56cebafd3b20234cf74e835d32d9";
        let id1 = "0123456789abcdef0123456789abcdef";

        fs::create_dir_all(root.join(format!(
            "Nintendo 3DS/{sys_id0}/{id1}/extdata/00000000/00000098"
        )))
        .unwrap();
        fs::write(
            root.join(format!(
                "Nintendo 3DS/{sys_id0}/{id1}/extdata/00000000/00000098/00000001"
            )),
            vec![1u8; 128],
        )
        .unwrap();
        fs::create_dir_all(root.join(format!("Nintendo 3DS/{emu_id0}/{id1}/title"))).unwrap();
        fs::write(
            root.join(format!("Nintendo 3DS/{emu_id0}/{id1}/title/game.app")),
            vec![2u8; 4096],
        )
        .unwrap();

        fs::create_dir_all(root.join("3ds/FBI")).unwrap();
        fs::create_dir_all(root.join("3ds/sysUpdater")).unwrap();
        fs::create_dir_all(root.join("3ds/GameYob")).unwrap();
        fs::create_dir_all(root.join("updates")).unwrap();
        fs::write(root.join("updates/0004001000022000.cia"), vec![0u8; 32]).unwrap();
    }

    #[test]
    fn detects_2016_eur_n3ds_reinand_setup() {
        let dir = tempdir().unwrap();
        make_2016_reinand_card(dir.path());

        let report = inspect_card(dir.path()).unwrap();
        assert!(report.is_3ds_card);
        assert_eq!(report.cfw, CfwKind::ReiNand);
        assert_eq!(report.region, Region::Eur);
        assert_eq!(report.model, ConsoleModel::New3ds);
        assert!(report.has_emunand_split);
        assert!(report.has_a9lh_payload);
        assert!(report.has_menuhax_files);
        assert_eq!(
            report.recommended_track,
            RecommendedTrack::NeedsHardwareCheck
        );
        assert_eq!(report.id0_folders.len(), 2);

        let sys = report
            .id0_folders
            .iter()
            .find(|e| e.id0 == "a9def58231467d96fef0909d6ea9986d")
            .unwrap();
        assert_eq!(sys.likely_role, NandRole::LikelySysNand);
        assert_eq!(
            sys.menuhax_extdata_paths,
            vec![
                "Nintendo 3DS/a9def58231467d96fef0909d6ea9986d/0123456789abcdef0123456789abcdef/extdata/00000000/00000098"
            ]
        );
    }

    #[test]
    fn detects_modern_luma_and_version() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(
            "Nintendo 3DS/0123456789abcdef0123456789abcdef/0123456789abcdef0123456789abcdef",
        ))
        .unwrap();
        fs::write(
            dir.path().join("boot.firm"),
            b"\x00\x01Luma3DS v13.5\x00payload",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("luma/payloads")).unwrap();
        fs::write(dir.path().join("luma/payloads/GodMode9.firm"), b"gm9").unwrap();
        fs::create_dir_all(dir.path().join("3ds/Universal-Updater")).unwrap();

        let report = inspect_card(dir.path()).unwrap();
        assert_eq!(report.cfw, CfwKind::Luma3ds);
        assert_eq!(report.luma_version.as_deref(), Some("13.5"));
        assert!(!report.has_luma_config);
        assert!(!report.has_emunand_split);
        assert_eq!(report.recommended_track, RecommendedTrack::LumaUpdate);

        fs::write(dir.path().join("luma/config.ini"), b"[meta]\n").unwrap();
        let report_with_cfg = inspect_card(dir.path()).unwrap();
        assert!(report_with_cfg.has_luma_config);
    }

    #[test]
    fn detects_a9lh_only_card() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Nintendo 3DS")).unwrap();
        fs::write(dir.path().join("arm9loaderhax.bin"), b"a9lh").unwrap();

        let report = inspect_card(dir.path()).unwrap();
        assert_eq!(report.cfw, CfwKind::Arm9LoaderHax);
        assert_eq!(
            report.recommended_track,
            RecommendedTrack::A9lhToB9sMigration
        );
    }

    #[test]
    fn parses_real_luma_version_past_format_string() {
        let bytes = b"header\0Luma3DS v%d.%d\0Luma3DS v13.5 configuration\0tail";
        assert_eq!(
            parse_luma_version_from_bytes(bytes).as_deref(),
            Some("13.5")
        );
    }

    #[test]
    fn detects_installed_modern_cias_nand_backup_and_legacy_3ds_apps() {
        let dir = tempdir().unwrap();
        let sys_id0 = "a9def58231467d96fef0909d6ea9986d";
        let main_id0 = "b99e56cebafd3b20234cf74e835d32d9";
        let id1 = "0123456789abcdef0123456789abcdef";

        fs::create_dir_all(dir.path().join(format!("Nintendo 3DS/{sys_id0}/{id1}"))).unwrap();
        fs::create_dir_all(
            dir.path()
                .join(format!("Nintendo 3DS/{main_id0}/{id1}/title/00040000")),
        )
        .unwrap();
        fs::write(
            dir.path().join("boot.firm"),
            b"Luma3DS v%d.%d\0Luma3DS v13.5 configuration",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("luma/payloads")).unwrap();
        fs::write(dir.path().join("luma/config.ini"), b"[meta]\n").unwrap();
        fs::write(dir.path().join("luma/payloads/GodMode9.firm"), b"gm9").unwrap();
        fs::create_dir_all(dir.path().join("gm9/scripts")).unwrap();
        fs::write(dir.path().join("gm9/scripts/finalize.gm9"), b"# finalize").unwrap();

        // Phase 1 staging leftovers and /3ds apps
        fs::write(dir.path().join("SafeB9SInstaller.bin"), b"b9s").unwrap();
        fs::write(dir.path().join("otherapp.bin"), b"other").unwrap();
        fs::write(dir.path().join("soundhax-eur-n3ds.m4a"), b"m4a").unwrap();
        fs::create_dir_all(dir.path().join("3ds/sysUpdater")).unwrap();
        fs::create_dir_all(dir.path().join("3ds/EmuNAND9")).unwrap();
        fs::create_dir_all(dir.path().join("3ds/FBI")).unwrap();
        fs::create_dir_all(dir.path().join("3ds/GameYob")).unwrap();

        let pre_finalize = inspect_card(dir.path()).unwrap();
        assert_eq!(pre_finalize.luma_version.as_deref(), Some("13.5"));
        assert!(pre_finalize.likely_emunand_migrated);
        assert!(pre_finalize.has_finalize_script);
        assert!(!pre_finalize.has_nand_backup);
        assert_eq!(
            pre_finalize.recommended_track,
            RecommendedTrack::FinalizePending
        );
        let clutter_paths: Vec<_> = pre_finalize
            .legacy_clutter
            .iter()
            .map(|c| c.rel_path.as_str())
            .collect();
        assert!(clutter_paths.contains(&"3ds/sysUpdater"));
        assert!(clutter_paths.contains(&"3ds/EmuNAND9"));
        assert!(clutter_paths.contains(&"SafeB9SInstaller.bin"));
        assert!(clutter_paths.contains(&"otherapp.bin"));
        assert!(clutter_paths.contains(&"soundhax-eur-n3ds.m4a"));
        assert!(!clutter_paths.contains(&"3ds/FBI"));
        assert!(!clutter_paths.contains(&"3ds/GameYob"));

        // Install modern CIAs + NAND backup into gm9/out
        for tid in [
            "04391700", "0bcfff00", "0bafe000", "0beef500", "0d921e00", "0f800100",
        ] {
            let content = dir.path().join(format!("Nintendo 3DS/{main_id0}/{id1}/title/00040000/{tid}/content"));
            fs::create_dir_all(&content).unwrap();
            fs::write(content.join("00000000.app"), b"title").unwrap();
        }
        fs::create_dir_all(dir.path().join("gm9/backups")).unwrap();
        fs::write(
            dir.path().join("gm9/backups/261214_123456_sysnand_000.bin"),
            b"nand",
        )
        .unwrap();

        let post_finalize = inspect_card(dir.path()).unwrap();
        assert!(post_finalize.has_nand_backup);
        assert!(!post_finalize.luma_autoboot_emunand);
        assert_eq!(
            post_finalize.recommended_track,
            RecommendedTrack::LumaUpdate
        );
        assert_eq!(
            post_finalize.installed_modern_titles,
            vec![
                "Anemone3DS",
                "Checkpoint",
                "FBI",
                "FTPD",
                "Homebrew Launcher",
                "Universal-Updater",
            ]
        );
    }

    #[test]
    fn detects_nand_backup_in_out_and_luma_autoboot_emunand() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Nintendo 3DS")).unwrap();
        fs::write(dir.path().join("boot.firm"), b"Luma3DS v13.5 configuration").unwrap();
        fs::create_dir_all(dir.path().join("luma")).unwrap();
        fs::write(
            dir.path().join("luma/config.ini"),
            b"[boot]\nautoboot_emunand = 1\n",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("gm9/out")).unwrap();
        fs::write(
            dir.path().join("gm9/out/261214_123456_sysnand_000.bin"),
            b"nand",
        )
        .unwrap();

        let report_on = inspect_card(dir.path()).unwrap();
        assert!(report_on.has_nand_backup);
        assert!(report_on.luma_autoboot_emunand);
        assert!(
            report_on
                .warnings
                .iter()
                .any(|w| w.contains("Autoboot EmuNAND"))
        );

        fs::write(
            dir.path().join("luma/config.ini"),
            b"[boot]\nautoboot_emunand = 0\n",
        )
        .unwrap();
        let report_off = inspect_card(dir.path()).unwrap();
        assert!(!report_off.luma_autoboot_emunand);
    }

    #[test]
    fn console_selection_preserves_the_volume_target() {
        let card = tempdir().unwrap();
        fs::create_dir(card.path().join("Nintendo 3DS")).unwrap();
        fs::write(card.path().join("_picoboot.nds"), b"").unwrap();
        assert_eq!(detect_card_target(card.path()), DeviceTarget::Nintendo3ds);
        let report = serde_json::to_value(inspect_card(card.path()).unwrap()).unwrap();
        assert_eq!(report["target"], "nintendo_3ds");
        assert_eq!(report["detected_target"], "nintendo_3ds");
        for name in ["nintendo3ds", "nintendo_3ds"] {
            let target: DeviceTarget = serde_json::from_value(name.into()).unwrap();
            assert_eq!(target, DeviceTarget::Nintendo3ds);
        }
    }

    #[test]
    fn empty_card_requires_positive_evidence() {
        let card = tempdir().unwrap();
        let root = card.path();
        assert!(inspect_card(root).unwrap().is_empty);
        fs::write(root.join(".DS_Store"), b"").unwrap();
        assert!(inspect_card(root).unwrap().is_empty);
        fs::write(root.join(".hidden-save"), b"progress").unwrap();
        let unknown = inspect_card(root).unwrap();
        assert_eq!(unknown.target, DeviceTarget::Unknown);
        assert!(!unknown.is_empty);
        fs::create_dir(root.join("Nintendo 3DS")).unwrap();
        let configured = inspect_card(root).unwrap();
        assert_eq!(configured.target, DeviceTarget::Nintendo3ds);
        assert!(!configured.is_empty);
    }

    #[test]
    fn detects_m3ds_real_dspico_sd_uf2_and_override() {
        // Repurposed card with only /3ds/*.3ds -> Unknown unless overridden
        let spare = tempdir().unwrap();
        fs::create_dir_all(spare.path().join("3ds")).unwrap();
        fs::write(spare.path().join("3ds/game.3ds"), b"rom").unwrap();
        let spare_auto = inspect_card(spare.path()).unwrap();
        assert_eq!(spare_auto.detected_target, DeviceTarget::Unknown);
        assert_eq!(spare_auto.target, DeviceTarget::Unknown);

        let spare_m3 = inspect_card_for_target(spare.path(), Some(DeviceTarget::M3dsReal)).unwrap();
        assert_eq!(spare_m3.detected_target, DeviceTarget::Unknown);
        assert_eq!(spare_m3.target, DeviceTarget::M3dsReal);

        // M3 Sakura + YSMenu Dual-Boot
        let m3 = tempdir().unwrap();
        fs::create_dir_all(m3.path().join("SYSTEM/font")).unwrap();
        fs::write(m3.path().join("SYSTEM/g6dsload.eng"), b"sakura").unwrap();
        fs::create_dir_all(m3.path().join("TTMenu")).unwrap();
        fs::write(m3.path().join("TTMenu/m3dldi.dat"), b"dldi").unwrap();
        let m3_report = inspect_card(m3.path()).unwrap();
        assert_eq!(m3_report.detected_target, DeviceTarget::M3dsReal);
        assert!(m3_report.m3_has_sakura);
        assert!(m3_report.m3_has_ysmenu);

        // DSpico microSD
        let dsp_sd = tempdir().unwrap();
        fs::write(dsp_sd.path().join("_picoboot.nds"), b"nds").unwrap();
        fs::create_dir_all(dsp_sd.path().join("_pico")).unwrap();
        fs::write(dsp_sd.path().join("_pico/picoLoader7.bin"), b"7").unwrap();
        fs::write(dsp_sd.path().join("_pico/picoLoader9.bin"), b"9").unwrap();
        let sd_report = inspect_card(dsp_sd.path()).unwrap();
        assert_eq!(sd_report.detected_target, DeviceTarget::DspicoSd);
        assert!(sd_report.dspico_has_picoboot);
        assert!(sd_report.dspico_has_loader);

        // DSpico RPI-RP2 UF2 bootloader
        let uf2 = tempdir().unwrap();
        fs::write(
            uf2.path().join("INFO_UF2.TXT"),
            b"UF2 Bootloader v3.0\nModel: Raspberry Pi RP2\nBoard-ID: RPI-RP2\n",
        )
        .unwrap();
        let uf2_report = inspect_card(uf2.path()).unwrap();
        assert_eq!(uf2_report.detected_target, DeviceTarget::DspicoUf2);
        assert!(uf2_report.is_uf2_bootloader);
        assert!(
            uf2_report
                .uf2_board_info
                .as_deref()
                .unwrap()
                .contains("UF2 Bootloader")
        );

        // AKMenu-Next on M3DS Real
        let m3_ak = tempdir().unwrap();
        fs::create_dir_all(m3_ak.path().join("SYSTEM")).unwrap();
        fs::write(m3_ak.path().join("SYSTEM/g6dsload.eng"), b"shim").unwrap();
        fs::create_dir_all(m3_ak.path().join("_nds/akmenunext")).unwrap();
        let m3_ak_report = inspect_card(m3_ak.path()).unwrap();
        assert_eq!(m3_ak_report.detected_target, DeviceTarget::M3dsReal);
        assert!(m3_ak_report.has_akmenu);

        // AKMenu-Next on DSpico microSD
        let dsp_ak = tempdir().unwrap();
        fs::write(dsp_ak.path().join("_picoboot.nds"), b"akmenu").unwrap();
        fs::create_dir_all(dsp_ak.path().join("_pico")).unwrap();
        fs::write(dsp_ak.path().join("_pico/picoLoader7.bin"), b"7").unwrap();
        fs::write(dsp_ak.path().join("_pico/picoLoader9.bin"), b"9").unwrap();
        fs::create_dir_all(dsp_ak.path().join("_nds/akmenunext")).unwrap();
        let dsp_ak_report = inspect_card(dsp_ak.path()).unwrap();
        assert_eq!(dsp_ak_report.detected_target, DeviceTarget::DspicoSd);
        assert!(dsp_ak_report.has_akmenu);
        assert!(
            dsp_ak_report
                .detected_kernels
                .contains(&"AKMenu-Next".to_string())
        );

        // Ace3DS+ / R4iLS + usrcheat.dat
        let ace = tempdir().unwrap();
        fs::create_dir_all(ace.path().join("__rpg/cheats")).unwrap();
        fs::write(ace.path().join("_DSMENU.DAT"), b"wood").unwrap();
        fs::write(ace.path().join("__rpg/cheats/usrcheat.dat"), b"cheats").unwrap();
        let ace_report = inspect_card(ace.path()).unwrap();
        assert_eq!(ace_report.detected_target, DeviceTarget::Ace3dsR4ils);
        assert_eq!(
            ace_report.cheat_db_rel_path.as_deref(),
            Some("__rpg/cheats/usrcheat.dat")
        );

        // DSTTi DEMON R4iMenu
        let demon = tempdir().unwrap();
        fs::create_dir_all(demon.path().join("R4iMenu")).unwrap();
        fs::write(demon.path().join("R4.dat"), b"r4").unwrap();
        let demon_report = inspect_card(demon.path()).unwrap();
        assert_eq!(demon_report.detected_target, DeviceTarget::DsttiDemon);
        assert!(
            demon_report
                .detected_kernels
                .contains(&"R4iMenu".to_string())
        );

        // SuperCard DSONE & DSTWO
        let dsone = tempdir().unwrap();
        fs::create_dir_all(dsone.path().join("_dsone")).unwrap();
        assert_eq!(
            inspect_card(dsone.path()).unwrap().detected_target,
            DeviceTarget::SupercardDsone
        );
        let dstwo = tempdir().unwrap();
        fs::create_dir_all(dstwo.path().join("_dstwo")).unwrap();
        assert_eq!(
            inspect_card(dstwo.path()).unwrap().detected_target,
            DeviceTarget::SupercardDstwo
        );

        // Legacy M3 .0 save paired with .nds
        let m3_saves = tempdir().unwrap();
        fs::create_dir_all(m3_saves.path().join("Games")).unwrap();
        fs::write(m3_saves.path().join("Games/Mario.nds"), b"nds").unwrap();
        fs::write(m3_saves.path().join("Games/Mario.0"), b"save0").unwrap();
        let m3_save_rep = inspect_card(m3_saves.path()).unwrap();
        assert_eq!(m3_save_rep.legacy_m3_dot0_saves, vec!["Games/Mario.0"]);
    }

    #[test]
    fn detects_godmode9_version_and_aura_3ds_artifacts() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("boot.firm"), b"Luma3DS v13.3.3 payload").unwrap();
        fs::create_dir_all(dir.path().join("luma/payloads")).unwrap();
        fs::write(
            dir.path().join("luma/payloads/GodMode9.firm"),
            b"bin GodMode9 v%s placeholder then GodMode9 v2.1.1\0",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("luma")).unwrap();
        fs::write(
            dir.path().join("luma/config.ini"),
            b"autoboot_emunand = 0\n",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("3ds/Aura")).unwrap();
        fs::write(dir.path().join("3ds/Aura/Aura.3dsx"), b"3DSX").unwrap();
        fs::create_dir_all(dir.path().join("cias")).unwrap();
        fs::write(dir.path().join("cias/Aura.cia"), b"CIA").unwrap();
        fs::create_dir_all(dir.path().join("_aura")).unwrap();
        fs::write(dir.path().join("_aura/AURA_TWL_BRIDGE.nds"), b"BRIDGE").unwrap();
        let id0 = "0123456789abcdef0123456789abcdef";
        let id1 = "fedcba9876543210fedcba9876543210";
        fs::create_dir_all(
            dir.path()
                .join("Nintendo 3DS")
                .join(id0)
                .join(id1)
                .join("title/00040000/000a0a00/content"),
        )
        .unwrap();
        fs::create_dir_all(
            dir.path()
                .join("Nintendo 3DS")
                .join(id0)
                .join(id1)
                .join("title/00040000/04391700/content"),
        )
        .unwrap();
        fs::write(dir.path().join(format!("Nintendo 3DS/{id0}/{id1}/title/00040000/000a0a00/content/00000000.app")), b"title").unwrap();
        fs::write(dir.path().join(format!("Nintendo 3DS/{id0}/{id1}/title/00040000/04391700/content/00000000.app")), b"title").unwrap();

        let report = inspect_card(dir.path()).unwrap();
        assert_eq!(report.luma_version.as_deref(), Some("13.3.3"));
        assert_eq!(report.godmode9_version.as_deref(), Some("2.1.1"));
        assert!(report.has_aura_3dsx);
        assert!(report.has_aura_cia_staged);
        assert!(report.has_aura_cia_installed);
        assert!(report.has_aura_twl_bridge);
        assert!(report.installed_modern_titles.contains(&"Aura".to_string()));
        assert_eq!(report.recommended_track, RecommendedTrack::LumaUpdate);
        assert!(report.summary.contains("GodMode9 v2.1.1"));
        assert!(report.summary.contains("Aura is on this card"));
    }
}
