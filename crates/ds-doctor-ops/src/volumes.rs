use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use sysinfo::Disks;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub name: String,
    pub path: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub is_removable: bool,
    pub has_3ds_markers: bool,
    pub detected_target: String,
}

fn detect_volume_target(root: &Path, volume_name: &str) -> &'static str {
    if root.join("INFO_UF2.TXT").is_file() || volume_name.eq_ignore_ascii_case("RPI-RP2") {
        return "dspico_uf2";
    }
    if root.join("Nintendo 3DS").is_dir()
        || root.join("boot.firm").is_file()
        || root.join("ReiNand.dat").is_file()
        || root.join("arm9loaderhax.bin").is_file()
    {
        return "nintendo_3ds";
    }
    if root.join("_dstwo").is_dir() {
        return "supercard_dstwo";
    }
    if root.join("_dsone").is_dir()
        || root.join("SCFW.SC").is_file()
        || root.join("scfw.sc").is_file()
    {
        return "supercard_dsone";
    }
    if root.join("R4iMenu").is_dir() {
        return "dstti_demon";
    }
    if root.join("__aio").is_dir() {
        return "acekard2i";
    }
    if root.join("sg_system").is_dir() {
        return "stargate3ds";
    }
    if root.join("EDGE.DAT").is_file() || root.join("update.evo").is_file() {
        return "cyclods_edge";
    }
    if root.join("ezds.dat").is_file() {
        return "ezflash_parallel";
    }
    if root.join("SYSTEM/g6dsload.eng").is_file()
        || root.join("TTMenu/m3dldi.dat").is_file()
        || root.join("YSMenu.nds").is_file()
    {
        return "m3ds_real";
    }
    if root.join("TTMenu").is_dir()
        && (root.join("R4.dat").is_file() || root.join("r4.dat").is_file())
    {
        return "dstti_demon";
    }
    if root.join("TTMenu").is_dir()
        || root.join("TTMenu.dat").is_file()
        || root.join("ttmenu.dat").is_file()
    {
        return "dstti_clone";
    }
    if (root.join("_picoboot.nds").is_file() && root.join("_ds_menu.dat").is_file())
        || root.join("__rpg").is_dir()
    {
        return "ace3ds_r4ils";
    }
    if root.join("_picoboot.nds").is_file() || root.join("_pico/picoLoader9.bin").is_file() {
        return "dspico_sd";
    }
    "unknown"
}

fn should_skip_mount(mount: &Path) -> bool {
    let s = mount.to_string_lossy();
    if s == "/" || s.starts_with("/System/Volumes") || s.starts_with("/private") {
        return true;
    }
    if cfg!(target_os = "macos") {
        let name = mount.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "Macintosh HD" || name.starts_with('.') {
            return true;
        }
    }
    false
}

/// Lists mounted removable / external volumes (read-only).
pub fn list_volumes() -> Vec<VolumeInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut seen_paths: BTreeSet<PathBuf> = BTreeSet::new();
    let mut out = Vec::new();

    for disk in &disks {
        let mount = disk.mount_point();
        if should_skip_mount(mount) {
            continue;
        }
        #[cfg(target_os = "macos")]
        {
            if !mount.starts_with("/Volumes") {
                continue;
            }
        }
        if !mount.is_dir() {
            continue;
        }
        let canon = fs::canonicalize(mount).unwrap_or_else(|_| mount.to_path_buf());
        if !seen_paths.insert(canon) {
            continue;
        }
        let name = disk.name().to_string_lossy().into_owned();
        let display_name = if name.trim().is_empty() {
            mount
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("SD Card")
                .to_string()
        } else {
            name
        };
        let detected_target = detect_volume_target(mount, &display_name);
        out.push(VolumeInfo {
            name: display_name,
            path: mount.display().to_string(),
            total_bytes: disk.total_space(),
            available_bytes: disk.available_space(),
            is_removable: disk.is_removable(),
            has_3ds_markers: detected_target == "nintendo_3ds",
            detected_target: detected_target.into(),
        });
    }

    #[cfg(target_os = "macos")]
    if let Ok(entries) = fs::read_dir("/Volumes") {
        for entry in entries.flatten() {
            let p = entry.path();
            if should_skip_mount(&p) || !p.is_dir() {
                continue;
            }
            let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            if !seen_paths.insert(canon) {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Volume")
                .to_string();
            let detected_target = detect_volume_target(&p, &name);
            out.push(VolumeInfo {
                name,
                path: p.display().to_string(),
                total_bytes: 0,
                available_bytes: 0,
                is_removable: true,
                has_3ds_markers: detected_target == "nintendo_3ds",
                detected_target: detected_target.into(),
            });
        }
    }

    out.sort_by(|a, b| {
        let a_known = a.detected_target != "unknown";
        let b_known = b.detected_target != "unknown";
        b_known.cmp(&a_known).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    out
}

/// Safely ejects a removable volume on macOS via `diskutil eject`.
pub fn eject_volume(path: &str) -> Result<String, String> {
    let target = Path::new(path);
    if !target.exists() {
        return Err(format!("Volume path does not exist: {path}"));
    }
    #[cfg(target_os = "macos")]
    {
        if !target.starts_with("/Volumes/") {
            return Err("Refusing to eject a path outside /Volumes/.".into());
        }
        let output = Command::new("diskutil")
            .args(["eject", path])
            .output()
            .map_err(|e| format!("Failed to invoke diskutil: {e}"))?;
        if output.status.success() {
            let msg = String::from_utf8_lossy(&output.stdout).trim().to_string();
            Ok(if msg.is_empty() {
                format!("Safely ejected {path}")
            } else {
                msg
            })
        } else {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("diskutil eject failed with status {}", output.status)
            } else {
                err
            })
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Safe eject is currently implemented for macOS; please eject from your OS file manager.".into())
    }
}

/// Reveals a file or directory in macOS Finder (`open -R`).
pub fn reveal_in_finder(path: &str) -> Result<(), String> {
    let target = Path::new(path);
    if !target.exists() {
        return Err(format!("Path does not exist: {path}"));
    }
    #[cfg(target_os = "macos")]
    {
        let status = Command::new("open")
            .args(["-R", path])
            .status()
            .map_err(|e| format!("Failed invoking Finder: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Finder exited with status {status}"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("Reveal in Finder is currently implemented for macOS.".into())
    }
}
