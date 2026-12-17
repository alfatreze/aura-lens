use crate::error::{CoreError, ErrorCode};
use crate::inspect::{AppCategory, dir_size_bytes, inspect_card};
use crate::verify::validate_rel_path;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

const MAX_SCAN_ENTRIES: usize = 8_000;
const MAX_SCAN_DEPTH: usize = 6;
const MAX_CONFIG_BYTES: u64 = 256 * 1024;

/// A title folder may be a save-only remnant after uninstalling a CIA.
pub fn installed_app(title_dir: &Path) -> bool {
    let content = title_dir.join("content");
    if ![title_dir, &content].iter().all(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())) {
        return false;
    }
    fs::read_dir(content).is_ok_and(|entries| entries.flatten().any(|entry| {
        entry.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            && entry.file_type().is_ok_and(|kind| kind.is_file())
            && entry.metadata().is_ok_and(|meta| meta.len() > 0)
    }))
}

#[cfg(test)]
#[test]
fn distinguishes_installed_app_from_save_only_directory() {
    let root = tempfile::tempdir().unwrap();
    let title = root.path().join("00040000/0f800100");
    fs::create_dir_all(title.join("data")).unwrap();
    assert!(!installed_app(&title));
    fs::create_dir_all(title.join("content")).unwrap();
    fs::write(title.join("content/00000000.app"), []).unwrap();
    assert!(!installed_app(&title));
    fs::write(title.join("content/00000000.APP"), b"content").unwrap();
    assert!(installed_app(&title));
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameEntry {
    pub name: String,
    pub filename: String,
    pub rel_path: String,
    pub platform: String,
    pub format: String,
    pub size_bytes: u64,
    pub internal_title: Option<String>,
    pub has_save: bool,
    pub save_rel_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomebrewItem {
    pub name: String,
    pub rel_path: String,
    pub kind: String,
    pub category: String,
    pub size_bytes: u64,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraFeatureItem {
    pub name: String,
    pub rel_path: String,
    pub kind: String,
    pub size_bytes: u64,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingKind {
    Boolean,
    Choice { options: Vec<String> },
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditableSetting {
    pub key: String,
    pub label: String,
    pub description: String,
    pub kind: SettingKind,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigFileEntry {
    pub rel_path: String,
    pub title: String,
    pub kind: String,
    pub size_bytes: u64,
    pub summary: String,
    pub settings: Vec<EditableSetting>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardInventory {
    pub card_path: String,
    pub games: Vec<GameEntry>,
    #[serde(default)]
    pub installed_paths: BTreeMap<String, String>,
    pub installed_3ds_title_count: u32,
    pub homebrew: Vec<HomebrewItem>,
    pub extras: Vec<ExtraFeatureItem>,
    pub configs: Vec<ConfigFileEntry>,
    pub truncated: bool,
}

/// Validates that `rel_path` points to a safe, editable text/config file outside protected dirs.
pub fn validate_editable_config_path(rel_path: &str) -> Result<(), CoreError> {
    validate_rel_path(rel_path)?;
    let segments: Vec<&str> = rel_path.trim().split('/').collect();
    let first_lower = segments[0].to_ascii_lowercase();
    if matches!(first_lower.as_str(), "nintendo 3ds" | "boot9strap" | "dcim") {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Refusing to edit protected directory path: {rel_path}"),
        ));
    }

    let lower = rel_path.trim().to_ascii_lowercase();
    let allowed_ext = [".ini", ".cfg", ".json", ".txt", ".conf"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    if !allowed_ext {
        return Err(CoreError::new(
            ErrorCode::InvalidPathReference,
            format!("Only .ini, .cfg, .json, .txt, or .conf files can be edited: {rel_path}"),
        ));
    }
    Ok(())
}

/// Applies key/value updates to an INI string in place while preserving comments, section headers,
/// spacing style, and untouched keys.
pub fn apply_ini_updates(original: &str, updates: &[(String, String)]) -> String {
    if updates.is_empty() {
        return original.to_string();
    }
    let line_ending = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = original.ends_with('\n');
    let body = original
        .strip_suffix("\r\n")
        .or_else(|| original.strip_suffix('\n'))
        .unwrap_or(original);
    let mut applied = vec![false; updates.len()];
    let mut out_lines = Vec::new();

    for raw_line in body.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let trimmed = line.trim();
        let mut replaced = None;

        if !trimmed.is_empty()
            && !trimmed.starts_with(';')
            && !trimmed.starts_with('#')
            && !trimmed.starts_with('[')
            && let Some((lhs, _rhs)) = line.split_once('=')
        {
            let key_trimmed = lhs.trim();
            for (idx, (k, v)) in updates.iter().enumerate() {
                if key_trimmed.eq_ignore_ascii_case(k) {
                    let eq_pos = line.find('=').unwrap_or(lhs.len());
                    let after_eq = &line[eq_pos + 1..];
                    let pad = if after_eq.starts_with(' ') { " " } else { "" };
                    replaced = Some(format!("{lhs}={pad}{v}"));
                    applied[idx] = true;
                    break;
                }
            }
        }

        out_lines.push(replaced.unwrap_or_else(|| line.to_string()));
    }

    for (idx, (k, v)) in updates.iter().enumerate() {
        if !applied[idx] {
            out_lines.push(format!("{k} = {v}"));
        }
    }

    let mut joined = out_lines.join(line_ending);
    if trailing_newline {
        joined.push_str(line_ending);
    }
    joined
}

fn should_skip_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || name.starts_with("._")
        || matches!(
            lower.as_str(),
            ".spotlight-v100"
                | ".fseventsd"
                | ".trashes"
                | "system volume information"
                | "nintendo 3ds"
                | "dcim"
        )
}

fn rom_platform_and_format(ext_lower: &str) -> Option<(&'static str, String)> {
    let platform = match ext_lower {
        "nds" | "dsi" | "srl" => "NDS",
        "3ds" | "cia" | "cci" | "cxi" => "3DS",
        "gba" => "GBA",
        "gbc" => "GBC",
        "gb" => "GB",
        "nes" => "NES",
        "sfc" | "smc" => "SNES",
        "gen" | "md" => "Genesis",
        "sms" => "SMS",
        "gg" => "GG",
        "pce" => "PCE",
        _ => return None,
    };
    Some((platform, format!(".{ext_lower}")))
}

fn is_ds_launcher_rel(rel_lower: &str, file_lower: &str) -> bool {
    if !rel_lower.contains('/') {
        return matches!(
            file_lower,
            "_picoboot.nds"
                | "ysmenu.nds"
                | "default.nds"
                | "ttmenu.nds"
                | "_ds_mshl.nds"
                | "boot.nds"
        );
    }
    rel_lower.starts_with("homebrew/")
        || rel_lower.starts_with("moonshl2/")
        || rel_lower.starts_with("3ds/")
        || rel_lower == "_aura/aura_twl_bridge.nds"
}

fn read_nds_internal_title(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hdr = [0u8; 16];
    if file.read_exact(&mut hdr).is_err() {
        return None;
    }
    let title_raw: String = hdr[0..12]
        .iter()
        .take_while(|&&b| b != 0)
        .filter(|&&b| b.is_ascii_graphic() || b == b' ')
        .map(|&b| b as char)
        .collect();
    let title = title_raw.trim();
    if title.len() < 2 {
        return None;
    }
    let code_raw: String = hdr[12..16]
        .iter()
        .take_while(|&&b| b != 0)
        .filter(|&&b| b.is_ascii_alphanumeric())
        .map(|&b| b as char)
        .collect();
    if code_raw.len() == 4 {
        Some(format!("{title} [{code_raw}]"))
    } else {
        Some(title.to_string())
    }
}

fn normalize_bool_value(val: &str) -> String {
    let lower = val.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "1" | "true" | "yes" | "on") {
        "1".into()
    } else {
        "0".into()
    }
}

fn parse_ini_kv_pairs(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('#')
            || trimmed.starts_with('[')
        {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            pairs.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    pairs
}

fn parse_luma_config_settings(text: &str) -> Vec<EditableSetting> {
    let kvs = parse_ini_kv_pairs(text);
    let specs: &[(&str, &str, &str, SettingKind)] = &[
        (
            "autoboot_emunand",
            "Autoboot EmuNAND",
            "Off (0) boots directly into SysNAND (recommended). On (1) boots EmuNAND.",
            SettingKind::Boolean,
        ),
        (
            "show_system_settings_string",
            "System label",
            "Show which system is running in System Settings.",
            SettingKind::Boolean,
        ),
        (
            "enable_external_firm_and_modules",
            "Custom system modules",
            "Load additional system files at startup.",
            SettingKind::Boolean,
        ),
        (
            "show_nand",
            "Show NAND or user string in System Settings",
            "Prefixes System Settings firmware version with 'Sys' or 'Emu'.",
            SettingKind::Boolean,
        ),
        (
            "enable_loading_ext_firms_and_modules",
            "Enable loading external FIRMs and modules",
            "Loads custom modules/sysmodules from /luma/sysmodules.",
            SettingKind::Boolean,
        ),
        (
            "enable_game_patching",
            "Enable game patching",
            "Applies LayeredFS ROM hacks, language patches, and mods from /luma/titles.",
            SettingKind::Boolean,
        ),
        (
            "show_gba_boot_screen",
            "Show GBA boot screen in patched AGB_FIRM",
            "Displays the classic Game Boy Advance splash before GBA VC titles.",
            SettingKind::Boolean,
        ),
        (
            "splash_position",
            "Splash screen position",
            "Controls custom /luma/splash.bin display during boot.",
            SettingKind::Choice {
                options: Vec::new(),
            },
        ),
    ];

    let mut out = Vec::new();
    for (key, label, desc, kind_tmpl) in specs {
        let Some((_, raw_val)) = kvs.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) else {
            continue;
        };
        let (kind, value) = match kind_tmpl {
            SettingKind::Boolean => (SettingKind::Boolean, normalize_bool_value(raw_val)),
            SettingKind::Choice { .. } => (
                SettingKind::Choice {
                    options: vec![
                        "off".into(),
                        "before payloads".into(),
                        "after payloads".into(),
                    ],
                },
                raw_val.clone(),
            ),
            SettingKind::Text => (SettingKind::Text, raw_val.clone()),
        };
        out.push(EditableSetting {
            key: (*key).into(),
            label: (*label).into(),
            description: (*desc).into(),
            kind,
            value,
        });
    }
    out
}

fn parse_ysmenu_config_settings(text: &str) -> Vec<EditableSetting> {
    let kvs = parse_ini_kv_pairs(text);
    let specs: &[(&str, &str, &str)] = &[
        (
            "AUTO_BOOT",
            "Autoboot ROM path",
            "Optional ROM path loaded automatically on YSMenu startup (leave blank for menu).",
        ),
        (
            "DMA",
            "DMA mode",
            "Direct Memory Access transfer mode for NDS ROM loading.",
        ),
        (
            "RESET",
            "Soft-reset toggle",
            "Enables returning to YSMenu from games with L+R+A+B+X+Y.",
        ),
        (
            "SOFT_RESET",
            "Soft-reset enabled",
            "Enables soft-reset key combo inside compatible games.",
        ),
        (
            "CHEAT",
            "Cheat engine enabled",
            "Applies selected cheats from /TTMenu/usrcheat.dat before launching games.",
        ),
    ];

    let mut out = Vec::new();
    for (key, label, desc) in specs {
        let Some((actual_key, raw_val)) = kvs.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))
        else {
            continue;
        };
        let lower = raw_val.trim().to_ascii_lowercase();
        let is_bool = matches!(lower.as_str(), "0" | "1" | "true" | "false" | "on" | "off");
        let (kind, value) = if *key != "AUTO_BOOT" && is_bool {
            let normalized = if matches!(lower.as_str(), "1" | "true" | "on") {
                "true".into()
            } else {
                "false".into()
            };
            let is_binary = matches!(lower.as_str(), "0" | "1");
            if is_binary {
                (SettingKind::Boolean, normalize_bool_value(raw_val))
            } else {
                (
                    SettingKind::Choice {
                        options: vec!["true".into(), "false".into()],
                    },
                    normalized,
                )
            }
        } else {
            (SettingKind::Text, raw_val.clone())
        };
        out.push(EditableSetting {
            key: actual_key.clone(),
            label: (*label).into(),
            description: (*desc).into(),
            kind,
            value,
        });
    }
    out
}

fn classify_config_file(
    rel_path: &str,
    size_bytes: u64,
    abs_path: &Path,
) -> Option<ConfigFileEntry> {
    if size_bytes > MAX_CONFIG_BYTES {
        return None;
    }
    let lower = rel_path.to_ascii_lowercase();
    let text = fs::read_to_string(abs_path).ok()?;

    if lower == "luma/config.ini" {
        let settings = parse_luma_config_settings(&text);
        let summary = if settings.is_empty() {
            "Luma3DS configuration INI".into()
        } else {
            format!("Luma3DS settings ({} quick toggles)", settings.len())
        };
        return Some(ConfigFileEntry {
            rel_path: rel_path.into(),
            title: "Luma3DS Configuration".into(),
            kind: "luma_ini".into(),
            size_bytes,
            summary,
            settings,
        });
    }

    if lower == "ttmenu/ysmenu.ini" {
        let settings = parse_ysmenu_config_settings(&text);
        let summary = if settings.is_empty() {
            "YSMenu configuration INI".into()
        } else {
            format!("YSMenu options ({} editable keys)", settings.len())
        };
        return Some(ConfigFileEntry {
            rel_path: rel_path.into(),
            title: "YSMenu Configuration".into(),
            kind: "ysmenu_ini".into(),
            size_bytes,
            summary,
            settings,
        });
    }

    if lower == "_pico/config.json"
        || (lower.starts_with("_pico/themes/") && lower.ends_with("/theme.json"))
    {
        let title = if lower == "_pico/config.json" {
            "Pico-Launcher Config".into()
        } else {
            let theme_name = Path::new(rel_path)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Theme");
            format!("Pico Theme ({theme_name})")
        };
        return Some(ConfigFileEntry {
            rel_path: rel_path.into(),
            title,
            kind: "json".into(),
            size_bytes,
            summary: "JSON configuration file".into(),
            settings: Vec::new(),
        });
    }

    let is_known_ini_or_text = (lower.starts_with("system/") && lower.ends_with(".ini"))
        || lower == "boot.cfg"
        || lower == "game_config.txt"
        || lower == "luma/customversion_sys.txt"
        || (lower.ends_with(".ini") && !lower.contains("backup") && !lower.contains("journal"));
    if is_known_ini_or_text {
        let kind = if lower.ends_with(".ini") {
            "ini"
        } else {
            "text"
        };
        let filename = Path::new(rel_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(rel_path);
        return Some(ConfigFileEntry {
            rel_path: rel_path.into(),
            title: filename.to_string(),
            kind: kind.into(),
            size_bytes,
            summary: "Editable configuration file".into(),
            settings: Vec::new(),
        });
    }

    None
}

fn scan_dcim_summary(root: &Path) -> Option<ExtraFeatureItem> {
    let dcim = root.join("DCIM");
    if !dcim.is_dir() {
        return None;
    }
    let mut photo_count = 0u64;
    let mut total_bytes = 0u64;
    if let Ok(sub_dirs) = fs::read_dir(&dcim) {
        for dir in sub_dirs.flatten() {
            if !dir.path().is_dir() {
                continue;
            }
            if let Ok(files) = fs::read_dir(dir.path()) {
                for f in files.flatten() {
                    let name = f.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.starts_with("._") {
                        continue;
                    }
                    if (name.ends_with(".jpg")
                        || name.ends_with(".jpeg")
                        || name.ends_with(".mpo")
                        || name.ends_with(".png"))
                        && let Ok(meta) = f.metadata()
                        && meta.is_file()
                    {
                        photo_count += 1;
                        total_bytes = total_bytes.saturating_add(meta.len());
                    }
                }
            }
        }
    }
    if photo_count == 0 {
        return None;
    }
    Some(ExtraFeatureItem {
        name: "3DS Camera Photos & Screenshots".into(),
        rel_path: "DCIM".into(),
        kind: "media".into(),
        size_bytes: total_bytes,
        detail: format!(
            "{photo_count} photo{} in /DCIM",
            if photo_count == 1 { "" } else { "s" }
        ),
    })
}

fn scan_checkpoint_saves(root: &Path) -> Vec<ExtraFeatureItem> {
    let saves_dir = root.join("3ds/Checkpoint/saves");
    let Ok(entries) = fs::read_dir(&saves_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("._") {
            continue;
        }
        let p = entry.path();
        if p.is_dir() {
            out.push(ExtraFeatureItem {
                name: name.clone(),
                rel_path: format!("3ds/Checkpoint/saves/{name}"),
                kind: "save".into(),
                size_bytes: dir_size_bytes(&p),
                detail: "Checkpoint save backup folder".into(),
            });
        }
    }
    out
}

/// Performs a bounded, read-only browse scan of an SD card or flashcart directory.
pub fn browse_card(root: &Path) -> Result<CardInventory, CoreError> {
    if !root.is_dir() {
        return Err(CoreError::new(
            ErrorCode::NotFound,
            format!("SD card path does not exist: {}", root.display()),
        ));
    }

    let report = inspect_card(root)?;

    let mut installed_paths = BTreeMap::new();
    for id0 in &report.id0_folders {
        for id1 in &id0.id1s {
            let tdir = root
                .join("Nintendo 3DS")
                .join(&id0.id0)
                .join(id1)
                .join("title")
                .join("00040000");
            if let Ok(entries) = fs::read_dir(&tdir) {
                for entry in entries.flatten() {
                    let low = entry.file_name().to_string_lossy().into_owned();
                    if low.len() == 8
                        && low.bytes().all(|b| b.is_ascii_hexdigit())
                        && installed_app(&entry.path())
                    {
                        installed_paths
                            .entry(low.to_ascii_lowercase())
                            .or_insert_with(|| {
                                format!("Nintendo 3DS/{}/{id1}/title/00040000/{low}", id0.id0)
                            });
                    }
                }
            }
        }
    }
    let installed_3ds_title_count = installed_paths.len() as u32;

    let mut games = Vec::new();
    let mut homebrew = Vec::new();
    let mut extras = Vec::new();
    let mut configs = Vec::new();
    let mut paired_saves = BTreeSet::new();
    let mut standalone_saves: Vec<(String, String, u64)> = Vec::new();

    for app in &report.homebrew_apps {
        let cat = match app.category {
            AppCategory::Modern => "modern",
            AppCategory::Legacy => "legacy",
            AppCategory::Other => "other",
        };
        homebrew.push(HomebrewItem {
            name: app.name.clone(),
            rel_path: app.rel_path.clone(),
            kind: "3ds_app".into(),
            category: cat.into(),
            size_bytes: dir_size_bytes(&root.join(&app.rel_path)),
            note: app.note.clone(),
        });
    }

    for cia in &report.installed_modern_titles {
        homebrew.push(HomebrewItem {
            name: cia.clone(),
            rel_path: "Nintendo 3DS".into(),
            kind: "3ds_cia".into(),
            category: "modern".into(),
            size_bytes: 0,
            note: "Installed HOME Menu title (.cia)".into(),
        });
    }

    if let Some(dcim_item) = scan_dcim_summary(root) {
        extras.push(dcim_item);
    }
    extras.extend(scan_checkpoint_saves(root));

    for theme_dir_rel in ["Themes", "_pico/themes"] {
        let dir = root.join(theme_dir_rel);
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name.starts_with("._") {
                    continue;
                }
                let p = entry.path();
                if p.is_dir() {
                    extras.push(ExtraFeatureItem {
                        name: name.clone(),
                        rel_path: format!("{theme_dir_rel}/{name}"),
                        kind: "theme".into(),
                        size_bytes: dir_size_bytes(&p),
                        detail: format!("Theme folder in /{theme_dir_rel}"),
                    });
                }
            }
        }
    }

    // Walk remaining directories cleanly up to bounded depth and entry count.
    let mut scanned_entries = 0usize;
    let mut truncated = false;
    let mut stack: Vec<(std::path::PathBuf, String, usize)> =
        vec![(root.to_path_buf(), String::new(), 0)];

    while let Some((abs_dir, rel_dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&abs_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if scanned_entries >= MAX_SCAN_ENTRIES {
                truncated = true;
                break;
            }
            scanned_entries += 1;

            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.starts_with("._") {
                continue;
            }
            let abs_path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&abs_path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel_path = if rel_dir.is_empty() {
                name.clone()
            } else {
                format!("{rel_dir}/{name}")
            };

            if meta.is_dir() {
                if !should_skip_dir(&name) && depth < MAX_SCAN_DEPTH {
                    stack.push((abs_path, rel_path, depth + 1));
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }

            let size_bytes = meta.len();
            let rel_lower = rel_path.to_ascii_lowercase();
            let file_lower = name.to_ascii_lowercase();
            let ext_lower = Path::new(&name)
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();

            if let Some(cfg) = classify_config_file(&rel_path, size_bytes, &abs_path) {
                configs.push(cfg);
            }

            if rel_lower.starts_with("luma/payloads/") && ext_lower == "firm" {
                homebrew.push(HomebrewItem {
                    name: name.clone(),
                    rel_path: rel_path.clone(),
                    kind: "firm_payload".into(),
                    category: "modern".into(),
                    size_bytes,
                    note: "Luma3DS chainloader payload (.firm)".into(),
                });
                continue;
            }

            if rel_lower.starts_with("gm9/scripts/") && ext_lower == "gm9" {
                homebrew.push(HomebrewItem {
                    name: name.clone(),
                    rel_path: rel_path.clone(),
                    kind: "gm9_script".into(),
                    category: "modern".into(),
                    size_bytes,
                    note: "GodMode9 automation script".into(),
                });
                continue;
            }

            if (rel_lower.starts_with("gm9/backups/") || rel_lower.starts_with("gm9/out/"))
                && (file_lower.contains("sysnand") && ext_lower == "bin"
                    || (file_lower.contains("essential") && ext_lower == "exefs")
                    || (file_lower.contains("sysnand") && file_lower.ends_with(".bin.sha")))
            {
                extras.push(ExtraFeatureItem {
                    name: name.clone(),
                    rel_path: rel_path.clone(),
                    kind: "nand_backup".into(),
                    size_bytes,
                    detail: "GodMode9 NAND / essential backup".into(),
                });
                continue;
            }

            if rel_lower.starts_with("luma/backups/") {
                extras.push(ExtraFeatureItem {
                    name: name.clone(),
                    rel_path: rel_path.clone(),
                    kind: "nand_backup".into(),
                    size_bytes,
                    detail: "Luma3DS / hardware OTP & boot9 backup".into(),
                });
                continue;
            }

            if file_lower == "usrcheat.dat" || file_lower == "cheat_en.db" {
                extras.push(ExtraFeatureItem {
                    name: name.clone(),
                    rel_path: rel_path.clone(),
                    kind: "cheat_db".into(),
                    size_bytes,
                    detail: "Flashcart cheat database".into(),
                });
                continue;
            }

            if matches!(
                file_lower.as_str(),
                "biosnds7.rom" | "bios7.bin" | "bios9.bin" | "gba_bios.bin"
            ) {
                extras.push(ExtraFeatureItem {
                    name: name.clone(),
                    rel_path: rel_path.clone(),
                    kind: "bios".into(),
                    size_bytes,
                    detail: "Console BIOS file".into(),
                });
                continue;
            }

            if rel_lower.starts_with("luma/splash") && ext_lower == "bin" {
                extras.push(ExtraFeatureItem {
                    name: name.clone(),
                    rel_path: rel_path.clone(),
                    kind: "theme".into(),
                    size_bytes,
                    detail: "Luma3DS custom boot splash".into(),
                });
                continue;
            }

            if matches!(ext_lower.as_str(), "sav" | "dsv" | "sav1" | "sav2" | "sav3") {
                standalone_saves.push((name, rel_path, size_bytes));
                continue;
            }

            if let Some((platform, format)) = rom_platform_and_format(&ext_lower) {
                if ext_lower == "nds" && is_ds_launcher_rel(&rel_lower, &file_lower) {
                    homebrew.push(HomebrewItem {
                        name: name.clone(),
                        rel_path: rel_path.clone(),
                        kind: "ds_homebrew".into(),
                        category: "modern".into(),
                        size_bytes,
                        note: if rel_lower == "_aura/aura_twl_bridge.nds" {
                            "Helps Aura launch Nintendo DS games on the 3DS."
                        } else {
                            "Flashcart menu or homebrew launcher (.nds)"
                        }
                        .into(),
                    });
                    continue;
                }

                let internal_title = if matches!(ext_lower.as_str(), "nds" | "dsi" | "srl") {
                    read_nds_internal_title(&abs_path)
                } else {
                    None
                };
                let display_name = Path::new(&name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&name)
                    .to_string();
                games.push(GameEntry {
                    name: display_name,
                    filename: name,
                    rel_path,
                    platform: platform.into(),
                    format,
                    size_bytes,
                    internal_title,
                    has_save: false,
                    save_rel_path: None,
                });
            }
        }
        if truncated {
            break;
        }
    }

    // Match by full relative path once instead of rescanning a directory for every game.
    let saves: BTreeMap<_, _> = standalone_saves
        .iter()
        .map(|(_, path, _)| (path.to_ascii_lowercase(), path))
        .collect();
    for game in &mut games {
        for ext in ["sav", "dsv"] {
            let key = Path::new(&game.rel_path)
                .with_extension(ext)
                .to_string_lossy()
                .to_ascii_lowercase();
            if let Some(path) = saves.get(&key) {
                game.save_rel_path = Some((*path).clone());
                game.has_save = true;
                paired_saves.insert(key);
                break;
            }
        }
    }
    for (name, rel_path, size_bytes) in standalone_saves {
        if !paired_saves.contains(&rel_path.to_ascii_lowercase()) {
            extras.push(ExtraFeatureItem {
                name,
                rel_path,
                kind: "save".into(),
                size_bytes,
                detail: "Standalone save file".into(),
            });
        }
    }

    games.sort_by(|a, b| {
        a.platform.cmp(&b.platform).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    homebrew.sort_by(|a, b| {
        a.kind.cmp(&b.kind).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    extras.sort_by(|a, b| {
        a.kind.cmp(&b.kind).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    configs.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    Ok(CardInventory {
        card_path: root.display().to_string(),
        games,
        installed_paths,
        installed_3ds_title_count,
        homebrew,
        extras,
        configs,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn browses_games_saves_homebrew_configs_and_extras() {
        let dir = tempdir().unwrap();

        // .nds ROM + internal header + paired .sav
        fs::create_dir_all(dir.path().join("Games")).unwrap();
        let mut nds_bytes = vec![0u8; 64];
        nds_bytes[0..12].copy_from_slice(b"MARIO KART  ");
        nds_bytes[12..16].copy_from_slice(b"AMCE");
        fs::write(dir.path().join("Games/MarioKartDS.nds"), &nds_bytes).unwrap();
        fs::write(dir.path().join("Games/MarioKartDS.sav"), vec![0u8; 512]).unwrap();

        // .3ds and .gba ROMs
        fs::create_dir_all(dir.path().join("3ds")).unwrap();
        fs::write(dir.path().join("3ds/NewLeaf.3ds"), vec![1u8; 1024]).unwrap();
        fs::create_dir_all(dir.path().join("roms/gba")).unwrap();
        fs::write(dir.path().join("roms/gba/MinishCap.gba"), vec![2u8; 256]).unwrap();

        // Root DS launcher & 3ds homebrew
        fs::write(dir.path().join("YSMenu.nds"), vec![0u8; 32]).unwrap();
        fs::create_dir_all(dir.path().join("3ds/GameYob")).unwrap();

        // Luma config + payload + NAND backup + Theme + DCIM
        fs::create_dir_all(dir.path().join("luma/payloads")).unwrap();
        fs::write(dir.path().join("boot.firm"), b"Luma3DS v13.5 configuration").unwrap();
        fs::write(
            dir.path().join("luma/config.ini"),
            "; comment\n[boot]\nautoboot_emunand = 1\nshow_nand = 1\n",
        )
        .unwrap();
        fs::write(dir.path().join("luma/payloads/GodMode9.firm"), b"gm9").unwrap();

        fs::create_dir_all(dir.path().join("TTMenu")).unwrap();
        fs::write(
            dir.path().join("TTMenu/YSMenu.ini"),
            "[YSMENU]\nDMA=true\nCHEAT=false\n",
        )
        .unwrap();

        fs::create_dir_all(dir.path().join("gm9/backups")).unwrap();
        fs::write(
            dir.path().join("gm9/backups/261214_sysnand_000.bin"),
            b"nand",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("Themes/Emerald")).unwrap();
        fs::create_dir_all(dir.path().join("DCIM/100NIN03")).unwrap();
        fs::write(dir.path().join("DCIM/100NIN03/HNI_0001.JPG"), b"jpg").unwrap();

        let inv = browse_card(dir.path()).unwrap();
        assert_eq!(inv.games.len(), 3);
        let mk = inv
            .games
            .iter()
            .find(|g| g.filename == "MarioKartDS.nds")
            .unwrap();
        assert_eq!(mk.platform, "NDS");
        assert_eq!(mk.internal_title.as_deref(), Some("MARIO KART [AMCE]"));
        assert!(mk.has_save);
        assert_eq!(mk.save_rel_path.as_deref(), Some("Games/MarioKartDS.sav"));

        assert!(inv.games.iter().any(|g| g.platform == "3DS"));
        assert!(inv.games.iter().any(|g| g.platform == "GBA"));
        assert!(inv.homebrew.iter().any(|h| h.name == "YSMenu.nds"));
        assert!(inv.homebrew.iter().any(|h| h.name == "GodMode9.firm"));
        assert!(inv.extras.iter().any(|e| e.kind == "nand_backup"));
        assert!(inv.extras.iter().any(|e| e.kind == "theme"));
        assert!(inv.extras.iter().any(|e| e.kind == "media"));

        let luma_cfg = inv
            .configs
            .iter()
            .find(|c| c.rel_path == "luma/config.ini")
            .unwrap();
        assert_eq!(luma_cfg.settings.len(), 2);
        assert_eq!(luma_cfg.settings[0].key, "autoboot_emunand");
        assert_eq!(luma_cfg.settings[0].value, "1");

        let ys_cfg = inv
            .configs
            .iter()
            .find(|c| c.rel_path == "TTMenu/YSMenu.ini")
            .unwrap();
        assert_eq!(ys_cfg.settings.len(), 2);
    }

    #[test]
    fn ini_update_and_config_path_safety() {
        let original = "; Luma config\n[boot]\nautoboot_emunand = 1\nshow_nand = 1\n";
        let updated = apply_ini_updates(original, &[("autoboot_emunand".into(), "0".into())]);
        assert_eq!(
            updated,
            "; Luma config\n[boot]\nautoboot_emunand = 0\nshow_nand = 1\n"
        );

        assert!(validate_editable_config_path("luma/config.ini").is_ok());
        assert!(validate_editable_config_path("TTMenu/YSMenu.ini").is_ok());
        assert!(validate_editable_config_path("Nintendo 3DS/foo/bar.ini").is_err());
        assert!(validate_editable_config_path("boot.firm").is_err());
        assert!(validate_editable_config_path("../etc/passwd").is_err());
    }
}
