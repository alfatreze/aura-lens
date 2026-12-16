mod media;
use aura_lens_core::{DeviceTarget, inspect::detect_card_target};
pub use media::MediaKind;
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
    #[serde(default)]
    pub media_kind: MediaKind,
    pub has_3ds_markers: bool,
    pub detected_target: DeviceTarget,
}

fn detect_volume_target(root: &Path, volume_name: &str, kind: MediaKind) -> DeviceTarget {
    if kind.fixed_drive() {
        return if volume_name.eq_ignore_ascii_case("RPI-RP2") && root.join("INFO_UF2.TXT").is_file()
        {
            DeviceTarget::DspicoUf2
        } else {
            DeviceTarget::Unknown
        };
    }
    detect_card_target(root)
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
    let media = media::mounted_media();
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
                .unwrap_or("Volume")
                .to_string()
        } else {
            name
        };
        let media_kind = media.get(mount).copied().unwrap_or_default();
        let detected_target = detect_volume_target(mount, &display_name, media_kind);
        out.push(VolumeInfo {
            name: display_name,
            path: mount.display().to_string(),
            total_bytes: disk.total_space(),
            available_bytes: disk.available_space(),
            media_kind,
            is_removable: disk.is_removable(),
            has_3ds_markers: detected_target == DeviceTarget::Nintendo3ds,
            detected_target,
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
            let media_kind = media.get(&p).copied().unwrap_or_default();
            let detected_target = detect_volume_target(&p, &name, media_kind);
            out.push(VolumeInfo {
                name,
                path: p.display().to_string(),
                total_bytes: 0,
                available_bytes: 0,
                media_kind,
                is_removable: !media_kind.fixed_drive(),
                has_3ds_markers: detected_target == DeviceTarget::Nintendo3ds,
                detected_target,
            });
        }
    }

    out.sort_by(|a, b| {
        let a_known = a.detected_target != DeviceTarget::Unknown;
        let b_known = b.detected_target != DeviceTarget::Unknown;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_drives_are_not_cards_and_labels_do_not_prove_a_role() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(
            detect_volume_target(root, "N3DS", MediaKind::Sd),
            DeviceTarget::Unknown
        );
        fs::create_dir(root.join("Nintendo 3DS")).unwrap();
        fs::write(root.join("_picoboot.nds"), b"").unwrap();
        assert_eq!(
            detect_volume_target(root, "OTHER", MediaKind::Sd),
            DeviceTarget::Nintendo3ds
        );
        for kind in [
            MediaKind::Nvme,
            MediaKind::Ssd,
            MediaKind::HardDrive,
            MediaKind::ExternalDrive,
        ] {
            assert_eq!(
                detect_volume_target(root, "BACKUP", kind),
                DeviceTarget::Unknown
            );
            assert_eq!(
                detect_volume_target(root, "RPI-RP2", kind),
                DeviceTarget::Unknown
            );
        }
        fs::write(root.join("INFO_UF2.TXT"), b"").unwrap();
        assert_eq!(
            detect_volume_target(root, "RPI-RP2", MediaKind::ExternalDrive),
            DeviceTarget::DspicoUf2
        );
        assert_eq!(
            detect_volume_target(root, "BACKUP", MediaKind::ExternalDrive),
            DeviceTarget::Unknown
        );
    }
}
