mod identity;
mod media;
use aura_lens_core::{DeviceTarget, inspect::detect_card_target};
pub use identity::*;
pub use media::MediaKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use sysinfo::Disks;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub root_token: String,
    pub scope_id: String,
    pub setup_eligible: bool,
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

// A copied INFO_UF2.TXT or renamed drive must never enable firmware actions.
fn verified_uf2(root: &Path, name: &str, kind: MediaKind) -> bool {
    use std::io::Read;
    if kind != MediaKind::UsbBootloader || !name.eq_ignore_ascii_case("RPI-RP2") {
        return false;
    }
    let marker = root.join("INFO_UF2.TXT");
    if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() <= 4096) {
        return false;
    }
    let mut text = String::new();
    if fs::File::open(marker)
        .and_then(|f| f.take(4097).read_to_string(&mut text))
        .is_err()
        || text.len() > 4096
        || !text.starts_with("UF2 Bootloader ")
    {
        return false;
    }
    let mut board_ids = text
        .lines()
        .filter_map(|line| line.strip_prefix("Board-ID:"));
    board_ids.next().is_some_and(|id| id.trim() == "RPI-RP2")
        && board_ids.next().is_none()
        && detect_card_target(root) == DeviceTarget::DspicoUf2
}

fn detect_volume_target(root: &Path, volume_name: &str, kind: MediaKind) -> DeviceTarget {
    if kind.fixed_drive() {
        return if verified_uf2(root, volume_name, kind) {
            DeviceTarget::DspicoUf2
        } else {
            DeviceTarget::Unknown
        };
    }
    match detect_card_target(root) {
        DeviceTarget::DspicoUf2 => DeviceTarget::Unknown,
        target => target,
    }
}

fn display_identity(path: &Path, kind: MediaKind) -> (String, String, bool) {
    if kind.fixed_drive() && kind != MediaKind::UsbBootloader {
        return (
            String::new(),
            aura_lens_core::sha256_hex(path.as_os_str().as_encoded_bytes())[..16].to_owned(),
            false,
        );
    }
    let token = aura_lens_core::inspect::root_token(path).unwrap_or_default();
    let scope = token
        .split_once('.')
        .map(|(_, scope)| scope.to_string())
        .unwrap_or_else(|| aura_lens_core::sha256_hex(token.as_bytes())[..16].to_string());
    let eligible = !token.is_empty()
        && kind == MediaKind::Sd
        && aura_lens_core::inspect::empty_setup_root(path);
    (token, scope, eligible)
}

fn should_skip_mount(mount: &Path) -> bool {
    let s = mount.to_string_lossy();
    if s == "/" || s.starts_with("/System/Volumes") || s.starts_with("/private") {
        return true;
    }
    if cfg!(target_os = "macos") {
        let name = mount.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if mount.parent() != Some(Path::new("/Volumes"))
            || name.starts_with('.')
            || !fs::symlink_metadata(mount).is_ok_and(|m| m.is_dir())
            || fs::canonicalize(mount).ok().as_deref() != Some(mount)
        {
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
        let (root_token, scope_id, setup_eligible) = display_identity(mount, media_kind);
        out.push(VolumeInfo {
            root_token,
            scope_id,
            setup_eligible,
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
            let (root_token, scope_id, setup_eligible) = display_identity(&p, media_kind);
            out.push(VolumeInfo {
                root_token,
                scope_id,
                setup_eligible,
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

    let names = out
        .iter()
        .map(|v| v.name.to_lowercase())
        .collect::<Vec<_>>();
    for v in &mut out {
        if names
            .iter()
            .filter(|n| **n == v.name.to_lowercase())
            .count()
            > 1
        {
            v.name = format!("{} · {}", v.name, &v.scope_id[..6]);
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
    let token = aura_lens_core::inspect::root_token(Path::new(path)).map_err(|e| e.message)?;
    eject_selected(path, &token)
}

pub fn eject_selected(path: &str, expected_token: &str) -> Result<String, String> {
    let target = Path::new(path);
    if !target.exists() {
        return Err(format!("Volume path does not exist: {path}"));
    }
    #[cfg(target_os = "macos")]
    {
        if should_skip_mount(target)
            || !list_volumes().iter().any(|v| {
                v.path == path
                    && (!v.media_kind.fixed_drive() || v.detected_target == DeviceTarget::DspicoUf2)
            })
        {
            return Err(
                "Only a directly mounted card or verified firmware volume can be ejected.".into(),
            );
        }
        let _guard = crate::executor::VolumeWriteGuard::lock_for_eject(target)?;
        if expected_token.is_empty()
            || aura_lens_core::inspect::root_token(target).map_err(|e| e.message)? != expected_token
        {
            return Err("The card changed before eject. Refresh drives.".into());
        }
        let output = Command::new("/usr/sbin/diskutil")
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
        assert_eq!(
            detect_volume_target(root, "BACKUP", MediaKind::Unknown),
            DeviceTarget::Unknown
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
        assert_eq!(
            detect_volume_target(root, "BACKUP", MediaKind::UsbStorage),
            DeviceTarget::Unknown
        );
        assert_eq!(
            detect_volume_target(root, "CARD", MediaKind::UsbReader),
            DeviceTarget::Nintendo3ds
        );
        let empty = tempfile::tempdir().unwrap();
        assert!(!display_identity(empty.path(), MediaKind::UsbReader).2);
        let marker = root.join("INFO_UF2.TXT");
        fs::write(&marker, b"").unwrap();
        assert!(!verified_uf2(root, "RPI-RP2", MediaKind::UsbBootloader));
        let valid = b"UF2 Bootloader v3.0\r\nModel: Raspberry Pi RP2\r\nBoard-ID: RPI-RP2\r\n";
        fs::write(&marker, valid).unwrap();
        for kind in [
            MediaKind::ExternalDrive,
            MediaKind::UsbStorage,
            MediaKind::Unknown,
            MediaKind::Nvme,
        ] {
            assert_eq!(
                detect_volume_target(root, "RPI-RP2", kind),
                DeviceTarget::Unknown
            );
        }
        // An SD with copied firmware files and real console content remains
        // a console card. Its label must never turn it into a firmware volume.
        assert_eq!(
            detect_volume_target(root, "RPI-RP2", MediaKind::Sd),
            DeviceTarget::Nintendo3ds
        );
        assert!(!verified_uf2(root, "RPI-RP2", MediaKind::UsbBootloader));
        fs::remove_dir(root.join("Nintendo 3DS")).unwrap();
        fs::remove_file(root.join("_picoboot.nds")).unwrap();
        assert_eq!(
            detect_volume_target(root, "RPI-RP2", MediaKind::UsbBootloader),
            DeviceTarget::DspicoUf2
        );
        fs::write(
            &marker,
            b"UF2 Bootloader v3.0\nBoard-ID: RPI-RP2\nBoard-ID: other\n",
        )
        .unwrap();
        assert!(!verified_uf2(root, "RPI-RP2", MediaKind::UsbBootloader));
        #[cfg(unix)]
        {
            fs::remove_file(&marker).unwrap();
            fs::write(empty.path().join("info"), valid).unwrap();
            std::os::unix::fs::symlink(empty.path().join("info"), &marker).unwrap();
            assert!(!verified_uf2(root, "RPI-RP2", MediaKind::UsbBootloader));
        }
        assert_eq!(
            detect_volume_target(root, "BACKUP", MediaKind::ExternalDrive),
            DeviceTarget::Unknown
        );
    }
}
