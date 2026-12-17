use super::{ActiveVolumeJobs, run_tracked_blocking_job};
use aura_lens_core::{
    DeviceTarget, ShellFamily, SwitcherConfig,
    inspect::{detect_card_target, root_token},
    validate_switcher_config,
    verify::resolve_confined_card_path,
};
use aura_lens_ops::{ds_support::bundled_file, volumes::check_reviewed_root};
use serde::Serialize;
use std::{fs, io::Read, path::Path};
use tauri::{AppHandle, Manager, State};

#[derive(Serialize)]
pub struct Versions {
    files: Vec<Component>,
}
#[derive(Serialize)]
struct Component {
    label: &'static str,
    path: String,
    status: &'static str,
}

// A different file is not proof of an upgrade. Never infer HOME Menu state from a CIA on the SD.
fn compare(root: &Path, path: &str, expected: &[u8]) -> &'static str {
    let Ok(target) = resolve_confined_card_path(root, path) else {
        return "unknown";
    };
    match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing",
        Ok(m) if m.is_file() => {
            if m.len() != expected.len() as u64 {
                return "different";
            }
            let mut data = Vec::new();
            match fs::File::open(target).and_then(|f| f.take(m.len() + 1).read_to_end(&mut data)) {
                Ok(_) if data == expected => "same",
                Ok(_) => "different",
                Err(_) => "unknown",
            }
        }
        _ => "unknown",
    }
}

fn lite_locations(root: &Path) -> Result<Vec<String>, String> {
    let conf = resolve_confined_card_path(root, "_switcher/config.json")?;
    let mut list = Vec::<String>::new();
    match fs::symlink_metadata(&conf) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Ok(m) if m.is_file() && m.len() <= 262144 => {
            let mut bytes = Vec::new();
            fs::File::open(&conf)
                .and_then(|f| f.take(262145).read_to_end(&mut bytes))
                .map_err(|e| e.to_string())?;
            if bytes.len() > 262144 {
                return Err("Switcher configuration too large.".into());
            }
            let mut cfg: SwitcherConfig = serde_json::from_slice(&bytes)
                .map_err(|_| "Review the Lumen configuration first.")?;
            validate_switcher_config(&mut cfg).map_err(|e| e.message)?;
            for shell in cfg.shells {
                if shell.family != ShellFamily::AuraLite {
                    continue;
                }
                let name = shell.nds_path.trim_start_matches('/');
                if !list.iter().any(|p| p.eq_ignore_ascii_case(name)) {
                    list.push(name.to_owned())
                }
            }
        }
        _ => return Err("Check the Lumen configuration on the card.".into()),
    }
    if list.is_empty() {
        list.push("LAUNCHER.nds".to_owned())
    }
    Ok(list)
}

fn inspect(root: &Path, bundle: &Path, token: &str) -> Result<Versions, String> {
    let check = || {
        check_reviewed_root(root)?;
        if token.is_empty() || root_token(root).map_err(|e| e.message)? != token {
            return Err("The card changed. Refresh the card first.".into());
        }
        Ok::<(), String>(())
    };
    check()?;
    let mut files = vec![];
    match detect_card_target(root) {
        DeviceTarget::Unknown | DeviceTarget::DspicoUf2 => {
            return Err("Select an identified SD card.".into());
        }
        DeviceTarget::Nintendo3ds => {
            for (label, path, name) in [
                (
                    "Aura · Homebrew Launcher",
                    "3ds/Aura/Aura.3dsx",
                    "Aura.3dsx",
                ),
                ("Aura · CIA installer", "cias/Aura.cia", "Aura.cia"),
                (
                    "DS bridge · SD copy",
                    "_aura/AURA_TWL_BRIDGE.nds",
                    "AURA_TWL_BRIDGE.nds",
                ),
            ] {
                let bytes = bundled_file(bundle, name)?;
                let mut status = compare(root, path, &bytes);
                let mut path = path;
                if name == "Aura.3dsx" && status == "missing" {
                    let alternate = "3ds/Aura.3dsx";
                    let other = compare(root, alternate, &bytes);
                    if other != "missing" {
                        path = alternate;
                        status = other
                    }
                }
                files.push(Component {
                    label,
                    path: path.into(),
                    status,
                });
            }
        }
        _ => {
            let bytes = bundled_file(bundle, "LAUNCHER.nds")?;
            for path in lite_locations(root)? {
                let mut status = compare(root, &path, &bytes);
                if path.eq_ignore_ascii_case("LAUNCHER.nds") && status == "different" {
                    status = "unknown";
                }
                files.push(Component {
                    label: "Aura Lite",
                    path,
                    status,
                });
            }
        }
    }
    check()?;
    Ok(Versions { files })
}

#[tauri::command]
pub async fn launcher_versions(
    app: AppHandle,
    jobs: State<'_, ActiveVolumeJobs>,
    card_path: String,
    token: String,
) -> Result<Versions, String> {
    let bundle = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("ds");
    let path = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "read_ds_status", Some(30), move || {
        inspect(Path::new(&path), &bundle, &token)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_actual_bytes_and_refuses_links() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        assert_eq!(compare(root, "3ds/test.3dsx", b"123"), "missing");
        fs::write(root.join("file.nds"), b"123").unwrap();
        assert_eq!(compare(root, "file.nds", b"123"), "same");
        assert_eq!(compare(root, "file.nds", b"124"), "different");
        assert_eq!(compare(root, "../file.nds", b"124"), "unknown");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("file.nds"), root.join("link.nds")).unwrap();
            assert_eq!(compare(root, "link.nds", b"123"), "unknown");
        }
        assert_eq!(lite_locations(root).unwrap(), ["LAUNCHER.nds"]);
        fs::create_dir(root.join("_switcher")).unwrap();
        fs::write(root.join("_switcher/config.json"), "invalid").unwrap();
        assert!(lite_locations(root).is_err());
    }
}
