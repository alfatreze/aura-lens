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
    /// Only identifies the reader. A known layout is still required on the card.
    UsbReader,
    /// Generic USB storage is never assumed to contain a card.
    UsbStorage,
    /// RP2 boot ROM transport, pending independent board-file validation.
    UsbBootloader,
    #[default]
    Unknown,
}

impl MediaKind {
    pub(super) fn fixed_drive(self) -> bool {
        matches!(
            self,
            Self::Unknown
                | Self::Nvme
                | Self::Ssd
                | Self::HardDrive
                | Self::ExternalDrive
                | Self::UsbStorage
                | Self::UsbBootloader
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
        let words = product
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        let has = |needle: &str| words.contains(&needle);
        let reader = has("cardreader")
            || has("sdreader")
            || (has("reader")
                && [
                    "card",
                    "cards",
                    "sd",
                    "sdhc",
                    "sdxc",
                    "microsd",
                    "mmc",
                    "multicard",
                ]
                .iter()
                .any(|w| has(w)))
            || ((has("sd") || has("sdhc") || has("sdxc") || has("microsd"))
                && (has("mmc") || has("crw")));
        // Never consult a mount label, capacity or partition name as hardware
        // evidence. A USB bridge can expose the drive model through SCSI.
        let kind = if bus == Some("Secure Digital")
            || header.contains("<class AppleSDXCBlockStorageDevice,")
        {
            MediaKind::Sd
        } else if header.contains("<class IONVMeBlockStorageDevice,")
            || bus == Some("NVMe")
            || has("nvme")
        {
            MediaKind::Nvme
        } else if medium == Some("Rotational") || has("hdd") {
            MediaKind::HardDrive
        } else if has("ssd") || (medium == Some("Solid State") && removable != Some("Yes")) {
            MediaKind::Ssd
        } else if bus == Some("USB")
            && matches!(product.trim(), "rp2" | "rp2 boot" | "rp2 bootloader")
        {
            MediaKind::UsbBootloader
        } else if bus == Some("USB") && removable == Some("Yes") {
            if reader {
                MediaKind::UsbReader
            } else {
                MediaKind::UsbStorage
            }
        } else if location == Some("External") && removable == Some("No") {
            MediaKind::ExternalDrive
        } else {
            MediaKind::Unknown
        };
        for name in tree.lines().filter_map(|line| {
            line.trim_start_matches([' ', '|'])
                .strip_prefix("\"BSD Name\" = \"")?
                .strip_suffix('"')
        }) {
            // Ambiguous device names in the same registry snapshot are unsafe.
            disks
                .entry(name)
                .and_modify(|previous| {
                    if *previous != kind {
                        *previous = MediaKind::Unknown;
                    }
                })
                .or_insert(kind);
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
            if (!kind.fixed_drive() || kind == MediaKind::UsbBootloader)
                && (!matches!(attrs.split([',', ')']).next(), Some("msdos" | "exfat"))
                    || attrs.split([',', ')']).any(|s| s.trim() == "read-only"))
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
        assert_eq!(
            reader[Path::new("/Volumes/SD Card")],
            MediaKind::ExternalDrive
        );
    }

    #[test]
    fn usb_product_evidence_never_turns_a_generic_drive_into_an_sd_card() {
        let path = Path::new("/Volumes/N3DS");
        let probe = |model: &str, removable: &str, fs: &str| {
            let tree = format!(
                r#"+-o IOBlockStorageServices  <class IOBlockStorageServices, id 1>
  |   "Protocol Characteristics" = {{"Physical Interconnect"="USB","Physical Interconnect Location"="External"}}
  |   "Device Characteristics" = {{"Product Name"="{model}"}}
  +-o IOBlockStorageDriver
      |   "Removable" = {removable}
      |   "BSD Name" = "disk6s1""#
            );
            classify(
                &tree,
                &format!("/dev/disk6s1 on /Volumes/N3DS ({fs}, local)"),
            )
            .get(path)
            .copied()
        };
        for model in [
            "USB3.0 CRW-SD",
            "SD/MMC Card Reader",
            "SDXC Reader",
            "CardReader",
        ] {
            assert_eq!(probe(model, "Yes", "msdos"), Some(MediaKind::UsbReader));
            assert_ne!(probe(model, "No", "msdos"), Some(MediaKind::UsbReader));
            assert!(probe(model, "Yes", "apfs").is_none());
            assert!(probe(model, "Yes", "msdos, read-only").is_none());
        }
        for (model, expected) in [
            ("SD", MediaKind::UsbStorage),
            ("Flash Disk", MediaKind::UsbStorage),
            ("Portable SSD", MediaKind::Ssd),
            ("NVMe USB Card Reader", MediaKind::Nvme),
            ("NVME enclosure", MediaKind::Nvme),
            ("RP2", MediaKind::UsbBootloader),
        ] {
            let kind = probe(model, "Yes", "exfat").unwrap();
            assert_eq!(kind, expected);
            assert!(kind.fixed_drive());
        }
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
