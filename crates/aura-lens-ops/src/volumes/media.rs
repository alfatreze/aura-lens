//! Join macOS mount points to physical storage. Reading this metadata never
//! requires opening files on a mounted device.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Sd,
    Nvme,
    Ssd,
    HardDrive,
    ExternalDrive,
    UsbStorage,
    #[default]
    Unknown,
}

impl MediaKind {
    pub(super) fn fixed_drive(self) -> bool {
        matches!(
            self,
            Self::Unknown | Self::Nvme | Self::Ssd | Self::HardDrive | Self::ExternalDrive
        )
    }
}

#[cfg(target_os = "macos")]
pub(super) fn mounted_media() -> BTreeMap<PathBuf, MediaKind> {
    use std::process::Command;
    // One snapshot per refresh, rather than a process per disk. Only retain
    // media classifications. Do not log or persist the hardware registry.
    let Ok(registry) = Command::new("/usr/sbin/ioreg")
        .args(["-rlc", "IOBlockStorageDevice", "-w0", "-d", "10"])
        .output()
    else {
        return BTreeMap::new();
    };
    let Ok(mounts) = Command::new("/sbin/mount").output() else {
        return BTreeMap::new();
    };
    if !registry.status.success() || !mounts.status.success() {
        return BTreeMap::new();
    }
    classify(
        &String::from_utf8_lossy(&registry.stdout),
        &String::from_utf8_lossy(&mounts.stdout),
    )
}

#[cfg(not(target_os = "macos"))]
pub(super) fn mounted_media() -> BTreeMap<PathBuf, MediaKind> {
    BTreeMap::new()
}

#[cfg(any(target_os = "macos", test))]
fn classify(registry: &str, mounts: &str) -> BTreeMap<PathBuf, MediaKind> {
    let mut disks = BTreeMap::new();
    // Each top-level subtree is a different physical device. A partition or
    // synthesized APFS disk can have a different BSD number from its parent.
    for tree in registry.split("\n+-o ").filter(|s| !s.is_empty()) {
        let header = tree.lines().next().unwrap_or_default();
        let properties = tree
            .lines()
            .take_while(|line| !line.starts_with("  +-o "))
            .collect::<Vec<_>>();
        let field = |key: &str, attr: &str| {
            let line = properties
                .iter()
                .find(|line| line.trim_start_matches([' ', '|']).starts_with(key))?;
            line.split_once(attr)?
                .1
                .split_once('"')
                .map(|(value, _)| value)
        };
        let bus = field(
            "\"Protocol Characteristics\"",
            "\"Physical Interconnect\"=\"",
        );
        let location = field(
            "\"Protocol Characteristics\"",
            "\"Physical Interconnect Location\"=\"",
        );
        let medium = field("\"Device Characteristics\"", "\"Medium Type\"=\"");
        let product = field("\"Device Characteristics\"", "\"Product Name\"=\"")
            .unwrap_or("")
            .to_ascii_lowercase();
        let removable = tree.lines().find_map(|line| {
            line.trim_start_matches([' ', '|'])
                .strip_prefix("\"Removable\" = ")
        });
        let kind = if bus == Some("Secure Digital")
            || header.contains("<class AppleSDXCBlockStorageDevice,")
        {
            MediaKind::Sd
        } else if header.contains("<class IONVMeBlockStorageDevice,") || bus == Some("NVMe") {
            MediaKind::Nvme
        } else if medium == Some("Solid State") && removable != Some("Yes") {
            MediaKind::Ssd
        } else if medium == Some("Rotational") {
            MediaKind::HardDrive
        } else if bus == Some("USB")
            && (product.contains("card reader")
                || product.contains("sd reader")
                || product.contains("sd/mmc"))
        {
            // A multi-format reader does not establish which media was inserted.
            MediaKind::UsbStorage
        } else if location == Some("External") && removable == Some("No") {
            MediaKind::ExternalDrive
        } else if bus == Some("USB") && removable == Some("Yes") {
            MediaKind::UsbStorage
        } else {
            MediaKind::Unknown
        };
        for name in tree.lines().filter_map(|line| {
            line.trim_start_matches([' ', '|'])
                .strip_prefix("\"BSD Name\" = \"")?
                .strip_suffix('"')
        }) {
            disks.insert(name, kind);
        }
    }
    mounts
        .lines()
        .filter_map(|line| {
            let (disk, rest) = line.strip_prefix("/dev/")?.split_once(" on ")?;
            let (mount, attrs) = rest.rsplit_once(" (")?;
            if !mount.starts_with("/Volumes/") {
                return None;
            }
            let kind = *disks.get(disk)?;
            if !kind.fixed_drive()
                && !matches!(attrs.split([',', ')']).next(), Some("msdos" | "exfat"))
            {
                return None;
            }
            Some((PathBuf::from(mount), kind))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn separates_reader_and_fixed_bridge_using_exact_partition_names() {
        let registry = r#"+-o AppleSDXCBlockStorageDevice  <class AppleSDXCBlockStorageDevice, id 1>
  |   "Protocol Characteristics" = {"Physical Interconnect"="Secure Digital","Physical Interconnect Location"="Internal"}
  +-o IOBlockStorageDriver
      |   "Removable" = Yes
      |   "BSD Name" = "disk5s1"
+-o IOBlockStorageServices  <class IOBlockStorageServices, id 2>
  |   "Protocol Characteristics" = {"Physical Interconnect"="USB","Physical Interconnect Location"="External"}
  |   "Device Characteristics" = {"Product Name"="ASM246X"}
  +-o IOBlockStorageDriver
      |   "Removable" = No
      |   "BSD Name" = "disk4s2"
      |   "BSD Name" = "disk7s1""#;
        let mounts = "/dev/disk4s2 on /Volumes/SD Card (exfat, local)\n/dev/disk5s1 on /Volumes/SSD (msdos, local)\n/dev/disk7s1 on /Volumes/Data (2) (apfs, local)\n/dev/disk4s22 on /Volumes/Missing (apfs, local)";
        let found = classify(registry, mounts);
        assert_eq!(found.len(), 3);
        assert_eq!(
            found[Path::new("/Volumes/SD Card")],
            MediaKind::ExternalDrive
        );
        assert_eq!(
            found[Path::new("/Volumes/Data (2)")],
            MediaKind::ExternalDrive
        );
        assert_eq!(found[Path::new("/Volumes/SSD")], MediaKind::Sd);
        assert!(classify("", mounts).is_empty());
        for fs in ["apfs", "hfs", "smbfs", "nfs", "webdav"] {
            let mount = format!("/dev/disk5s1 on /Volumes/Unknown ({fs}, local)");
            assert!(classify(registry, &mount).is_empty());
        }
        let reader = classify(&registry.replace("ASM246X", "SD/MMC Card Reader"), mounts);
        assert_eq!(reader[Path::new("/Volumes/SD Card")], MediaKind::UsbStorage);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "read-only check of live macOS mount metadata"]
    fn show_mounted_media() {
        for (path, kind) in mounted_media() {
            println!("{} {kind:?}", path.display());
        }
    }
}
