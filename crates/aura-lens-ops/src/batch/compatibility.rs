//! Read-only hints for a validated file. Never grant a transfer, install, or launch.
//! A local SD copy cannot prove the bridge has been installed into NAND.
use super::{DeviceTarget, Result, directory, mount, validate_nds};
use crate::{ds_support, profiles::FOREIGN_SAVE_RECOVERY_SUFFIXES};
use aura_lens_core::{
    PROFILES_MANIFEST_REL, ShellFamily, SwitcherConfig, UserProfile, canonicalize_rom_path,
    default_owner_profile, enumerate_legacy_crc8_ds_sav_rel_paths,
    parse_profiles_manifest_with_warnings, resolve_effective_ds_sav_rel_path, sha256_hex,
    validate_switcher_config,
};
use serde::Serialize;
use std::{collections::BTreeMap, fs, io::Read, path::Path};

#[derive(Clone, Debug, Serialize)]
pub struct Assessment {
    pub launch: &'static str,
    pub detail: &'static str,
    pub player: Option<String>,
    pub save: &'static str,
    pub save_path: Option<String>,
    pub save_label: &'static str,
    pub attention: bool,
}

impl Assessment {
    fn new(launch: &'static str, detail: &'static str, save: &'static str) -> Self {
        Self {
            launch,
            detail,
            save,
            save_path: None,
            save_label: "Check first",
            player: None,
            attention: true,
        }
    }
    pub(super) fn installer() -> Self {
        Self {
            attention: false,
            save_label: "Managed by 3DS",
            ..Self::new(
                "Install on 3DS",
                "Only the installer is copied. Confirm installation on your console and check model support there.",
                "The console manages encrypted saves. A CIA alone cannot identify the player or an existing save.",
            )
        }
    }
}

fn size(root: &Path, rel: &str) -> Result<Option<u64>> {
    directory(root, rel, false)?;
    match fs::symlink_metadata(root.join(rel)) {
        Ok(m) if m.is_file() => Ok(Some(m.len())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err("Could not verify the card file.".into()),
    }
}

fn bytes(root: &Path, rel: &str, limit: u64) -> Result<Option<Vec<u8>>> {
    let Some(n) = size(root, rel)? else {
        return Ok(None);
    };
    let bad = "Could not read the card file.";
    if n > limit {
        return Err(bad.into());
    }
    let mut data = Vec::new();
    fs::File::open(root.join(rel))
        .and_then(|f| f.take(n + 1).read_to_end(&mut data))
        .map_err(|_| bad)?;
    if data.len() as u64 != n {
        return Err(bad.into());
    }
    Ok(Some(data))
}

fn active(root: &Path) -> Option<UserProfile> {
    for suffix in [".bak", ".tmp", ".lens-bak", ".lens-part"] {
        if size(root, &format!("{PROFILES_MANIFEST_REL}{suffix}"))
            .ok()?
            .is_some()
        {
            return None;
        }
    }
    let Some(raw) = bytes(root, PROFILES_MANIFEST_REL, 256 << 10).ok()? else {
        return Some(default_owner_profile());
    };
    let (manifest, warnings) =
        parse_profiles_manifest_with_warnings(std::str::from_utf8(&raw).ok()?).ok()?;
    if !warnings.is_empty() {
        return None;
    }
    manifest
        .profiles
        .into_iter()
        .find(|p| p.uid8 == manifest.active_uid)
}

// A generic LAUNCHER.nds is not evidence that the card uses Aura profiles.
fn lite_on_card(root: &Path) -> bool {
    let mut paths = vec!["LAUNCHER.nds".to_owned()];
    if let Ok(Some(data)) = bytes(root, "_switcher/config.json", 262144)
        && let Ok(mut config) = serde_json::from_slice::<SwitcherConfig>(&data)
        && validate_switcher_config(&mut config).is_ok()
    {
        paths.extend(
            config
                .shells
                .into_iter()
                .filter(|s| s.family == ShellFamily::AuraLite)
                .map(|s| s.nds_path.trim_start_matches('/').to_owned()),
        );
    }
    let Ok((len, hash)) = ds_support::bundled_identity("LAUNCHER.nds") else {
        return false;
    };
    paths.into_iter().any(|path| {
        size(root, &path).ok().flatten() == Some(len)
            && bytes(root, &path, 16 << 20)
                .ok()
                .flatten()
                .is_some_and(|b| sha256_hex(&b) == hash)
    })
}

// Same code byte order and size classes as Aura's LookupSize. Parse the verified
// database once per selection rather than scanning the SD once per ROM.
fn size_table(raw: &[u8]) -> BTreeMap<u32, u64> {
    const SIZES: [u64; 11] = [
        0, 512, 8192, 65536, 131072, 262144, 524288, 1048576, 8388608, 16777216, 67108864,
    ];
    std::str::from_utf8(raw)
        .unwrap_or("")
        .lines()
        .filter_map(|line| {
            let (key, kind) = line.trim_start().strip_prefix("{0x")?.split_once(',')?;
            let kind = kind.trim_start().strip_prefix("0x")?.split_once('}')?.0;
            Some((
                u32::from_str_radix(key, 16).ok()?,
                *SIZES.get(usize::from_str_radix(kind, 16).ok()?)?,
            ))
        })
        .collect()
}

pub(super) struct Context<'a> {
    root: Option<&'a Path>,
    console: bool,
    player: Option<UserProfile>,
    launch: &'static str,
    detail: &'static str,
    sizes: BTreeMap<u32, u64>,
    files_ready: bool,
}

impl<'a> Context<'a> {
    pub(super) fn load(root: Option<&'a Path>, target: DeviceTarget) -> Self {
        let console = target == DeviceTarget::Nintendo3ds;
        let mut info = Self {
            root,
            console,
            player: None,
            launch: "Check on 3DS",
            detail: "Air Sync cannot verify DS support on the receiving console.",
            sizes: BTreeMap::new(),
            files_ready: false,
        };
        let Some(r) = root else { return info };
        if !console {
            if lite_on_card(r) {
                info.launch = "Aura Lite detected";
                info.detail = "Choose Aura Lite on the flashcart. Its loader and the console determine game compatibility.";
                info.player = active(r);
                info.files_ready = true;
            } else {
                info.launch = "Check flashcart menu";
                info.detail = "Lens could not verify Aura Lite. Check the active flashcart menu and its supported game folders.";
            }
            return info;
        }
        info.player = active(r);
        if [
            "_aura/backups/nds-bootstrap.tx.json",
            "_aura/backups/nds-bootstrap.ini.bak",
        ]
        .iter()
        .any(|p| !matches!(size(r, p), Ok(None)))
        {
            info.launch = "Check DS recovery";
            info.detail = "Resolve the previous DS settings backup in Aura before launching.";
            return info;
        }
        let db = bytes(r, ds_support::DB, 1 << 20)
            .ok()
            .flatten()
            .filter(|d| sha256_hex(d) == ds_support::DB_SHA);
        if let Some(raw) = &db {
            info.sizes = size_table(raw);
        }
        if !matches!(size(r,"boot.firm"),Ok(Some(n)) if n>0) {
            info.launch = "Check system setup";
            info.detail =
                "Lens could not verify boot.firm on this SD. Check Software → System setup.";
        } else if db.is_none()
            || !bytes(r, ds_support::BOOT, 16 << 20)
                .ok()
                .flatten()
                .is_some_and(|b| ds_support::compatible_bootstrap(&b))
        {
            info.launch = "Check DS setup";
            info.detail = "Lens could not verify nds-bootstrap and the save-size table. Review DS game support.";
        } else {
            info.launch = "Check bridge on 3DS";
            info.files_ready = true;
            info.detail = match bytes(r, ds_support::ROUTE, 64).ok().flatten().as_deref() {
                Some(b"card\n") => {
                    "This card prefers Slot-1. Choose Aura to play the SD copy. Check that the DS bridge is installed on the 3DS."
                }
                _ => {
                    "The SD runtime is present. Open Aura and confirm the DS bridge is installed on your 3DS."
                }
            };
        }
        info
    }

    pub(super) fn assess(&self, rom: &str, header: &[u8]) -> Assessment {
        let code: [u8; 4] = header[12..16].try_into().unwrap();
        if header[18] == 3 {
            return Assessment::new(
                "DSi only",
                "Aura’s DS launch path does not support DSi-only titles. Check the title and loader on a compatible system.",
                "Depends on the DSi launcher and system.",
            );
        }
        if !code
            .iter()
            .all(|n| n.is_ascii_uppercase() || n.is_ascii_digit())
        {
            return Assessment::new(
                "Check homebrew loader",
                "Aura’s DS game launcher needs a four-character retail game code. For homebrew use a compatible launcher.",
                "Homebrew can use its own data folder.",
            );
        }
        if self.console
            && (!rom.starts_with("roms/nds/") && !rom.starts_with("nds/")
                || rom.len() + 1 > 251
                || rom.contains([':', '\\', '\r', '\n']))
        {
            return Assessment::new(
                "Outside Aura’s game paths",
                "Use a shorter filename inside /roms/nds or /nds. Moving the ROM may change the associated save.",
                "Check Profiles before moving the game.",
            );
        }
        let mut out = Assessment::new(
            self.launch,
            self.detail,
            "Check the player and save slot on the receiving 3DS.",
        );
        let Some(root) = self.root else { return out };
        if !self.console && !self.files_ready {
            out.save = "The flashcart menu determines the save location and player.";
            return out;
        }
        let Some(player) = &self.player else {
            out.save = "Could not verify the active player. Review Profiles before launching.";
            if self.files_ready {
                out.launch = "Check profiles";
            }
            return out;
        };
        out.player = Some(player.display_name.clone());
        let id = std::str::from_utf8(&code).unwrap();
        let Ok(path) = resolve_effective_ds_sav_rel_path(player.is_owner, &player.uid8, id, rom)
        else {
            out.save = "Cannot resolve a safe save location for this path.";
            if self.files_ready {
                out.launch = "Check save path";
            }
            return out;
        };
        let expected = self.sizes.get(&u32::from_le_bytes(code)).copied();
        let save = save_status(root, player, rom, id, &path, expected, self.console);
        match save {
            Ok((label, note, uses_file)) => {
                out.save = note;
                out.save_label = label;
                out.attention = !self.files_ready;
                if uses_file {
                    out.save_path = Some(path)
                }
            }
            Err(issue) => {
                if self.files_ready {
                    out.launch = "Check save first"
                }
                out.save = issue;
            }
        }
        out
    }
}

/// Return the slot label, explanation and whether the slot uses a save file.
fn save_status(
    root: &Path,
    player: &UserProfile,
    rom: &str,
    code: &str,
    path: &str,
    expected: Option<u64>,
    console: bool,
) -> std::result::Result<(&'static str, &'static str, bool), &'static str> {
    let unknown = "The save location is unavailable. Check Profiles before playing.";
    let probe = |rel: &str| size(root, rel).map_err(|_| unknown);
    let present = probe(path)?;
    // The path and all its ancestors were just checked. Sidecars are leaf
    // siblings. Avoid walking every ancestor again for each suffix on FAT.
    for suffix in [
        ".bak",
        ".part",
        ".part.sha256",
        ".bak.sha256",
        ".meta.bak",
        ".meta.part",
        ".sha256",
    ]
    .iter()
    .chain(FOREIGN_SAVE_RECOVERY_SUFFIXES.iter())
    {
        if present.is_some() && *suffix == ".sha256" {
            continue;
        }
        match fs::symlink_metadata(root.join(format!("{path}{suffix}"))) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err("Unfinished save operation. Review recovery in Profiles first."),
        }
    }
    if !player.is_owner
        && let Some(data) = bytes(root, &format!("{path}.meta"), 514).map_err(|_| unknown)?
    {
        let canon = canonicalize_rom_path(rom).map_err(|_| unknown)?;
        if std::str::from_utf8(&data)
            .ok()
            .map(|s| s.trim_end_matches(['\r', '\n']))
            != Some(canon.as_str())
        {
            return Err("This save belongs to another ROM. Check Profiles before playing.");
        }
    }
    if let Some(n) = present {
        if n == 0 || expected.is_some_and(|len| len > n) {
            return Err("The existing save may be incomplete. Back it up and check Profiles.");
        }
        return Ok((
            "Default slot found",
            "Check the selected slot before playing. Lens has not checked the contents of this save.",
            true,
        ));
    }
    if player.is_owner {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let other = if folder.is_empty() {
            format!("saves/{name}")
        } else {
            format!("{folder}/saves/{name}")
        };
        if probe(&other)?.is_some() {
            return Err("An existing file in saves/ needs review before using the default slot.");
        }
    } else {
        for old in
            enumerate_legacy_crc8_ds_sav_rel_paths(&player.uid8, code, rom).map_err(|_| unknown)?
        {
            if probe(&old)?.is_some() {
                return Err("An older profile save needs review in Aura before playing.");
            }
        }
    }
    match expected {
        Some(0) => Ok((
            "No standard save",
            "The save-size table lists no standard save file for this game.",
            false,
        )),
        None if console => {
            Err("No default save found. Aura needs a known save size or an existing valid save.")
        }
        _ => Ok((
            "Default slot expected",
            "Changing the player or slot changes the expected save location.",
            true,
        )),
    }
}

/// Read the same header and context as a batch review without hashing a large
/// ROM on each library click. No new file or executable plan is created.
pub fn on_card(root: &Path, rel: &str) -> Result<Assessment> {
    let card = mount(root)?;
    if !rel.to_ascii_lowercase().ends_with(".nds") {
        return Err("Choose a DS game.".into());
    }
    let n = size(root, rel)?.ok_or("Game no longer on the card.")?;
    let mut header = [0; 512];
    fs::File::open(root.join(rel))
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(|_| "Could not read the DS game.")?;
    validate_nds(&header, n)?;
    let result = Context::load(Some(root), card.target).assess(rel, &header);
    if mount(root)? != card {
        return Err("Reconnect the original card.".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn console_first_launch_requires_a_known_size_and_no_conflicting_save() {
        let tmp = tempfile::tempdir().unwrap();
        let card = tmp.path();
        let owner = default_owner_profile();
        let rel = "roms/nds/demo.sav";
        let probe = |expected| {
            save_status(
                card,
                &owner,
                "roms/nds/demo.nds",
                "ABCD",
                rel,
                expected,
                true,
            )
        };
        assert!(probe(None).is_err());
        assert_eq!(probe(Some(0)).unwrap().0, "No standard save");
        assert_eq!(probe(Some(8192)).unwrap().0, "Default slot expected");
        assert!(!card.join("roms").exists());

        fs::create_dir_all(card.join("roms/nds/saves")).unwrap();
        fs::write(card.join("roms/nds/saves/demo.sav"), b"keep").unwrap();
        assert!(probe(Some(8192)).unwrap_err().contains("saves/"));
        fs::write(card.join(rel), b"too small").unwrap();
        assert!(probe(Some(8192)).unwrap_err().contains("incomplete"));
        fs::write(card.join(rel), [0; 8192]).unwrap();
        assert_eq!(probe(Some(8192)).unwrap().0, "Default slot found");
        assert_eq!(probe(None).unwrap().0, "Default slot found");
        assert_eq!(
            fs::read(card.join("roms/nds/saves/demo.sav")).unwrap(),
            b"keep"
        );
    }

    #[cfg(unix)]
    #[test]
    fn linked_save_folder_is_never_used_for_a_player() {
        let tmp = tempfile::tempdir().unwrap();
        let card = tmp.path();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("demo.sav"), [0; 8192]).unwrap();
        fs::create_dir(card.join("roms")).unwrap();
        std::os::unix::fs::symlink(outside.path(), card.join("roms/nds")).unwrap();
        assert!(
            save_status(
                card,
                &default_owner_profile(),
                "roms/nds/demo.nds",
                "ABCD",
                "roms/nds/demo.sav",
                Some(8192),
                true
            )
            .is_err()
        );
    }

    #[test]
    fn size_table_matches_auras_little_endian_codes_and_class_bounds() {
        let sizes = size_table(
            b"\t{0x44434241, 0x00000002},\n{0x12345678, 0xFFFFFFFF},\n{0x12345679, 0x00},\n",
        );
        assert_eq!(sizes.get(&u32::from_le_bytes(*b"ABCD")), Some(&8192));
        assert_eq!(sizes.get(&0x12345678), None);
        assert_eq!(sizes.get(&0x12345679), Some(&0));
    }
}
