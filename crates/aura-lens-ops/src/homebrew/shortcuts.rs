//! Read only. Return button assignments and tool names, never a full config or PIN.
use super::{Device, DeviceTarget, Path, Serialize, parse, read_presence};
use aura_lens_core::{inspect::known_title_name, profiles, switcher};
use std::collections::BTreeSet;

#[derive(Default, Serialize)]
pub struct ShortcutScan {
    apps: BTreeSet<String>,
    luma: bool,
    rosalina: Option<String>,
    payloads: Vec<String>,
    bootstrap: bool,
    nds_combo: Option<String>,
    lite: bool,
    quick: Vec<(String, u16, bool)>,
    enhanced: bool,
    warnings: Vec<String>,
}

fn ini(bytes: &[u8], section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    let mut found = None;
    for line in String::from_utf8_lossy(bytes).lines() {
        let line = line
            .split([';', '#'])
            .next()?
            .trim()
            .trim_start_matches('\u{feff}');
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case(section)
        } else if inside
            && let Some((name, value)) = line.split_once('=')
            && name.trim().eq_ignore_ascii_case(key)
        {
            found = Some(value.trim().chars().take(80).collect());
        }
    }
    found
}

fn read_config(
    dev: &mut Device,
    path: &str,
    section: &str,
    key: &str,
    warnings: &mut Vec<String>,
) -> Option<String> {
    match dev.get(path, 128 * 1024) {
        Ok(bytes) => bytes.and_then(|b| ini(&b, section, key)),
        Err(_) => {
            warnings.push(format!(
                "Couldn’t read {path}. Check the shortcut on the device."
            ));
            Some(String::new())
        }
    }
}
// Encrypted 3DS content can only be named by the optional Aura index or
// our title catalog. Never count an index entry without installed content.
fn indexed_utility(name: &str, code: &str) -> Option<String> {
    match (name, code) {
        ("BigBlueMenu", _) => Some("BigBlueMenu".into()),
        (_, "CTR-P-CFBI") => Some("FBI".into()),
        (_, "CTR-H-ANGEL") => Some("CIAngel".into()),
        (_, "HWC-P-COIN") => Some("Play Coins (HWC-P-COIN)".into()),
        _ if code.starts_with("CTR-H-") || code.starts_with("CTR-HB-") => {
            Some(if name.is_empty() { code } else { name }.to_owned())
        }
        _ => None,
    }
}

pub fn shortcut_scan(
    cache: &Path,
    path: &Path,
    target: DeviceTarget,
    wifi: Option<String>,
) -> Result<ShortcutScan, String> {
    let console = wifi.is_some() || target == DeviceTarget::Nintendo3ds;
    let mut dev = if let Some(address) = wifi {
        Device::connect(&address)?
    } else {
        if !path.is_dir() || matches!(target, DeviceTarget::Unknown | DeviceTarget::DspicoUf2) {
            return Err("Choose a connected console SD or flashcart.".into());
        }
        Device::Local(path.into())
    };
    let mut out = ShortcutScan::default();
    let presence = read_presence(&mut dev, console)?;
    let catalog = std::fs::read(cache.join("community.json"))
        .ok()
        .and_then(|b| parse(&b).ok())
        .unwrap_or_default();
    let index = if console {
        dev.get("_aura/library_index.bin", 16 * 1024 * 1024)
            .ok()
            .flatten()
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let indexed: std::collections::BTreeMap<_, _> = crate::library::index_rows(&index)
        .into_iter()
        .filter(|r| matches!(r.platform, 0 | 2) && r.id >> 32 == 0x40000)
        .filter_map(|r| indexed_utility(&r.name, &r.code).map(|name| (r.id & 0xffff_ffff, name)))
        .collect();
    for code in presence.installed {
        if let Some(name) = known_title_name(&format!("{code:08x}")) {
            out.apps.insert(name.to_owned());
        } else if let Some(name) = indexed.get(&code) {
            out.apps.insert(name.clone());
        } else {
            let mut candidates = catalog
                .iter()
                .filter(|a| a.ids.iter().any(|id| id.checked_mul(256) == Some(code)));
            if let Some(app) = candidates.next()
                && candidates.next().is_none()
            {
                out.apps.insert(app.title.clone());
            }
        }
    }
    for file in presence.files {
        if file.to_ascii_lowercase().ends_with(".cia") {
            continue;
        }
        if let Some(name) = Path::new(&file).file_stem().and_then(|n| n.to_str()) {
            out.apps.insert(name.to_string());
        }
    }
    let root = dev.list("")?;
    let has = |file: &str| {
        root.iter()
            .any(|e| !e.dir && e.size > 0 && e.name.eq_ignore_ascii_case(file))
    };
    if console {
        if dev.exists("_aura/AURA_TWL_BRIDGE.nds")? {
            out.apps.insert("Aura TWL Bridge".into());
        }
        if presence.menu {
            out.apps.insert("boot.3dsx".into());
        }
        out.luma = has("boot.firm")
            && (dev.exists("luma/config.ini")? || dev.exists("luma/config.bin")?);
        if out.luma {
            out.rosalina = read_config(
                &mut dev,
                "luma/config.ini",
                "[rosalina]",
                "rosalina_menu_combo",
                &mut out.warnings,
            );
            out.payloads = dev
                .list("luma/payloads")?
                .into_iter()
                .filter(|e| {
                    !e.dir
                        && e.size > 0
                        && !e.name.starts_with('.')
                        && e.name.to_lowercase().ends_with(".firm")
                })
                .map(|e| e.name)
                .collect();
            out.payloads.sort();
        }
    } else {
        let boot = switcher::boot_entry_rel_path(target);
        out.lite = has("Aura Lite.nds")
            || has("AuraLite.nds")
            || has("Aura-Lite.nds")
            || (has(boot)
                && dev
                    .get(boot, 16 * 1024 * 1024)
                    .ok()
                    .flatten()
                    .is_some_and(|b| {
                        b.get(..12).is_some_and(|h| {
                            String::from_utf8_lossy(h)
                                .to_ascii_lowercase()
                                .starts_with("aura lite")
                        })
                    }));
        let p7 = dev.get("_pico/picoLoader7.bin", 1024 * 1024).ok().flatten();
        if let Some(bytes) = p7
            && let Some(p9) = dev
                .list("_pico")?
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case("picoLoader9.bin") && !f.dir)
        {
            out.enhanced =
                aura_lens_core::parse_pico_loader_7_header(&bytes, p9.size, bytes.len() as u64)
                    .is_ok_and(|info| info.has_ple1 && info.ple1_safe_entry);
        }
        if out.enhanced {
            match dev.get("_aura/profiles/profiles.json", 256 * 1024) {
                Ok(Some(data)) => {
                    match profiles::parse_profiles_manifest(&String::from_utf8_lossy(&data)) {
                        Ok(players) => {
                            for p in players.profiles {
                                out.quick.push((
                                    p.display_name,
                                    p.exit_combo_keys,
                                    p.uid8 == players.active_uid,
                                ))
                            }
                        }
                        Err(_) => out
                            .warnings
                            .push("Couldn’t read player shortcuts. Check Profiles.".into()),
                    }
                }
                Ok(None) => out.quick.push((
                    "Default player".into(),
                    aura_lens_core::AURA_DEFAULT_QUICK_RETURN,
                    true,
                )),
                Err(_) => out.warnings.push("Couldn’t read player shortcuts.".into()),
            }
        }
    }
    if root
        .iter()
        .any(|e| e.dir && e.name.eq_ignore_ascii_case("_nds"))
    {
        let entries = dev.list("_nds")?;
        out.bootstrap = entries.iter().any(|e| {
            !e.dir
                && e.size > 0
                && matches!(
                    e.name.to_ascii_lowercase().as_str(),
                    "nds-bootstrap-release.nds" | "nds-bootstrap-nightly.nds" | "nds-bootstrap.nds"
                )
        });
        if out.bootstrap {
            out.nds_combo = read_config(
                &mut dev,
                "_nds/nds-bootstrap.ini",
                "[NDS-BOOTSTRAP]",
                "HOTKEY",
                &mut out.warnings,
            )
        }
        if entries
            .iter()
            .any(|e| e.dir && e.name.eq_ignore_ascii_case("TWiLightMenu"))
            && has("BOOT.NDS")
        {
            out.apps.insert("TWiLight Menu++".into());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn legacy_apps_use_the_index_without_treating_games_as_utilities() {
        assert_eq!(
            indexed_utility("CTR-P-CFBI", "CTR-P-CFBI").as_deref(),
            Some("FBI")
        );
        assert_eq!(
            indexed_utility("BigBlueMenu", "").as_deref(),
            Some("BigBlueMenu")
        );
        assert_eq!(indexed_utility("Game", "CTR-P-ABCD"), None);
    }
    #[test]
    fn shortcut_scan_uses_config_and_ignores_installers() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for dir in [
            "Nintendo 3DS/00000000000000000000000000000000",
            "luma/payloads",
            "3ds",
            "cias",
            "_nds",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in [
            "boot.firm",
            "luma/payloads/GodMode9.firm",
            "luma/payloads/._old.firm",
            "3ds/Aura.3dsx",
            "cias/FBI.cia",
            "_nds/nds-bootstrap-release.nds",
        ] {
            fs::write(root.join(file), b"test").unwrap();
        }
        fs::write(root.join("luma/config.ini"),"[rosalina]\r\n;rosalina_menu_combo=A\r\nrosalina_menu_combo = R + Up + X ; custom\n[boot]\nrosalina_menu_combo=B").unwrap();
        fs::write(
            root.join("_nds/nds-bootstrap.ini"),
            "[NDS-BOOTSTRAP]\nHOTKEY=284",
        )
        .unwrap();
        let scan = shortcut_scan(root, root, DeviceTarget::Nintendo3ds, None).unwrap();
        assert_eq!(scan.rosalina.as_deref(), Some("R + Up + X"));
        assert_eq!(scan.payloads, ["GodMode9.firm"]);
        assert_eq!(scan.nds_combo.as_deref(), Some("284"));
        assert_eq!(scan.apps.into_iter().collect::<Vec<_>>(), ["Aura"]);
    }
    #[test]
    fn shortcuts_flashcart_does_not_infer_luma_or_quick_return() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("_picoboot.nds"), b"Aura Lite   test").unwrap();
        let scan = shortcut_scan(tmp.path(), tmp.path(), DeviceTarget::DspicoSd, None).unwrap();
        assert!(scan.lite && !scan.luma && !scan.enhanced && scan.quick.is_empty());
    }
}
