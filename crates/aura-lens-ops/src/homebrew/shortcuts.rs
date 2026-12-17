//! Read only. Return button assignments and tool names, never a full config or PIN.
use super::{Device, DeviceTarget, Path, Serialize};
use aura_lens_core::{profiles, switcher};

#[derive(Default, Serialize)]
pub struct ShortcutScan {
    console: bool,
    twilight: bool,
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
pub fn shortcut_scan(
    path: &Path,
    target: DeviceTarget,
    wifi: Option<String>,
    link_key: Option<&str>,
) -> Result<ShortcutScan, String> {
    let console = wifi.is_some() || target == DeviceTarget::Nintendo3ds;
    let mut dev = if let Some(address) = wifi {
        super::receiver(&address, link_key)?
    } else {
        if !path.is_dir() || matches!(target, DeviceTarget::Unknown | DeviceTarget::DspicoUf2) {
            return Err("Choose a connected console SD or flashcart.".into());
        }
        Device::Local(path.into())
    };
    let mut out = ShortcutScan {
        console,
        ..Default::default()
    };
    if matches!(dev, Device::Secure(_)) {
        dev.console_id()?;
    }
    let root = dev.list("")?;
    let has = |file: &str| {
        root.iter()
            .any(|e| !e.dir && e.size > 0 && e.name.eq_ignore_ascii_case(file))
    };
    if console {
        out.luma = has("boot.firm")
            && (dev.exists("luma/config.ini")? || dev.exists("luma/config.bin")?);
        if out.luma {
            if !dev.exists("luma/config.ini")? && dev.exists("luma/config.bin")? {
                out.warnings.push(
                    "Legacy Luma config.bin detected. Check the Rosalina shortcut on the console."
                        .into(),
                );
                out.rosalina = Some(String::new());
            } else {
                out.rosalina = read_config(
                    &mut dev,
                    "luma/config.ini",
                    "[rosalina]",
                    "rosalina_menu_combo",
                    &mut out.warnings,
                );
            }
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
            out.twilight = true;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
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
        let scan = shortcut_scan(root, DeviceTarget::Nintendo3ds, None, None).unwrap();
        assert_eq!(scan.rosalina.as_deref(), Some("R + Up + X"));
        assert_eq!(scan.payloads, ["GodMode9.firm"]);
        assert_eq!(scan.nds_combo.as_deref(), Some("284"));
        assert!(scan.console && !scan.twilight);
    }
    #[test]
    fn stock_card_ignores_stale_config_and_software() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("luma")).unwrap();
        fs::write(
            root.join("luma/config.ini"),
            "[rosalina]\nrosalina_menu_combo=L+X",
        )
        .unwrap();
        fs::write(root.join("3ds"), "not a directory").unwrap();
        let scan = shortcut_scan(root, DeviceTarget::Nintendo3ds, None, None).unwrap();
        assert!(scan.console && !scan.luma && scan.rosalina.is_none() && scan.payloads.is_empty());
    }
    #[test]
    fn shortcuts_flashcart_does_not_infer_luma_or_quick_return() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("_picoboot.nds"), b"Aura Lite   test").unwrap();
        let scan = shortcut_scan(tmp.path(), DeviceTarget::DspicoSd, None, None).unwrap();
        assert!(scan.lite && !scan.luma && !scan.enhanced && scan.quick.is_empty());
    }
}
