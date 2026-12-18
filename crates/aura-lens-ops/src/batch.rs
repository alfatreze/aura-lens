//! Reviewed game transfers. Both transports use the same immutable plan. Only
//! the native host holds the plan used to execute a row.
pub mod compatibility;
use crate::{executor, push};
use aura_lens_core::{DeviceTarget, inspect::detect_card_target};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use tau_engine::{
    filetypes::{Catalog, Choices, extension_of},
    layout::{DestRequest, library_dest},
    offline_intent as omega,
    rom_header::inspect_rom_header,
};

static NEXT: AtomicU64 = AtomicU64::new(1);
type Result<T> = std::result::Result<T, String>;
const MAX_ENTRIES: usize = 20000;
const MAX_FILES: usize = 1000;

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub source: String,
    pub name: String,
    pub bytes: u64,
    pub destination: String,
    pub cia: bool,
    pub title_id: Option<String>,
    pub issue: Option<String>,
    pub compatibility: Option<compatibility::Assessment>,
    #[serde(skip)]
    hash: String,
}

impl Item {
    /// Compare with the recorded result only after transfer() succeeds.
    pub fn verified_hash(&self) -> &str {
        &self.hash
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub id: u64,
    pub items: Vec<Item>,
    pub ignored: usize,
    pub available: Option<u64>,
    pub selected_card: Option<String>,
    pub receiver: Option<String>,
    #[serde(skip)]
    mount: Option<Mount>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mount {
    pub(crate) target: DeviceTarget,
    identity: String,
}
pub(crate) fn reviewed_mount(root: &Path, expected: Option<&str>) -> Result<Mount> {
    let current = mount(root)?;
    if expected != Some(current.identity.as_str()) || current.identity.is_empty() {
        return Err("The card changed. Refresh the card and review again.".into());
    }
    Ok(current)
}

pub(crate) fn mount(root: &Path) -> Result<Mount> {
    let meta = fs::symlink_metadata(root).map_err(|_| "Reconnect the card and review again.")?;
    if !meta.is_dir() || meta.is_symlink() || root.parent().is_none() {
        return Err("Select the root of a recognized card.".into());
    }
    let target = detect_card_target(root);
    if matches!(target, DeviceTarget::Unknown | DeviceTarget::DspicoUf2) {
        return Err("Choose a recognized console SD or flashcart.".into());
    }
    let identity = aura_lens_core::inspect::root_token(root).map_err(|e| e.message)?;
    Ok(Mount { target, identity })
}

// Bounded, deterministic traversal. Never descend into hidden directories or links.
fn collect(paths: Vec<String>, catalog: &Catalog) -> Result<(BTreeSet<PathBuf>, usize)> {
    let mut files = BTreeSet::new();
    let mut stack: Vec<_> = paths.into_iter().map(|p| (PathBuf::from(p), 0)).collect();
    let mut ignored = 0;
    let mut visited = 0;
    while let Some((path, depth)) = stack.pop() {
        visited += 1;
        if visited > MAX_ENTRIES || depth > 24 || !path.is_absolute() {
            return Err("Choose a smaller folder or individual game files.".into());
        }
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{} · {e}", path.display()))?;
        if meta.is_symlink()
            || path
                .file_name()
                .is_none_or(|n| n.as_encoded_bytes().starts_with(b"."))
        {
            ignored += 1;
        } else if meta.is_dir() {
            for entry in fs::read_dir(&path).map_err(|e| format!("{} · {e}", path.display()))? {
                if visited + stack.len() >= MAX_ENTRIES {
                    return Err("This folder is too large. Select a smaller folder.".into());
                }
                stack.push((entry.map_err(|e| e.to_string())?.path(), depth + 1));
            }
        } else if meta.is_file()
            && (depth == 0
                || catalog
                    .claimants(&extension_of(&path.to_string_lossy()))
                    .iter()
                    .any(|id| matches!(*id, "nds" | "3ds")))
        {
            files.insert(fs::canonicalize(&path).map_err(|e| e.to_string())?);
            if files.len() > MAX_FILES {
                return Err("Select up to 1,000 games at a time.".into());
            }
        } else {
            ignored += 1
        }
    }
    if files.is_empty() {
        return Err("No games found. Choose .nds files or .cia packages.".into());
    }
    Ok((files, ignored))
}

fn digest(path: &Path, size: u64) -> Result<String> {
    let (exists, bytes, hash) = omega::sha256_file_if_exists(path);
    hash.filter(|_| exists && bytes == size)
        .ok_or_else(|| "Couldn’t verify this file. Check the drive and review again.".into())
}

fn header_crc(data: &[u8]) -> u16 {
    let mut crc = 0xffffu16;
    for byte in data {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xa001
            } else {
                crc >> 1
            }
        }
    }
    crc
}

pub(crate) fn validate_nds(header: &[u8], size: u64) -> Result<()> {
    if header.len() < 0x160
        || !matches!(header[0x12], 0 | 2 | 3)
        || header_crc(&header[..0x15e]).to_le_bytes() != header[0x15e..0x160]
    {
        return Err("The DS header checksum does not match. Check the original file.".into());
    }
    // Match Aura's CheckDsGame and Secure Air Sync. Neither CPU image can
    // start inside the 512-byte DS header, even with a correct header CRC.
    for p in [0x20, 0x30] {
        let offset = u32::from_le_bytes(header[p..p + 4].try_into().unwrap()) as u64;
        let len = u32::from_le_bytes(header[p + 12..p + 16].try_into().unwrap()) as u64;
        if offset < 512 || len == 0 || offset + len > size {
            return Err("Incomplete DS game. Check the original file.".into());
        }
    }
    Ok(())
}

// Keep the table bounds and content-size checks in sync with Aura's
// InspectCiaFileMetadata. No content is copied before we check the title class.
pub(crate) fn validate_cia(mut file: impl Read + io::Seek, bytes: u64) -> Result<u64> {
    let bad = "Incomplete CIA. Check the original file.";
    let mut hdr = [0; 32];
    file.rewind()
        .and_then(|_| file.read_exact(&mut hdr))
        .map_err(|_| bad)?;
    let length = |p| u32::from_le_bytes(hdr[p..p + 4].try_into().unwrap()) as u64;
    let offset = [0, 8, 12]
        .into_iter()
        .map(|p| length(p).next_multiple_of(64))
        .sum::<u64>();
    let content = u64::from_le_bytes(hdr[24..32].try_into().unwrap());
    let size = length(16);
    if !hdr.starts_with(&[0x20, 0x20, 0, 0, 0, 0])
        || length(8) == 0
        || length(12) == 0
        || !(0xb34..=1024 * 1024).contains(&size)
        || content == 0
        || offset + size.next_multiple_of(64) > bytes.saturating_sub(content)
    {
        return Err(bad.into());
    }
    let mut tmd = vec![0; size as usize];
    file.seek(io::SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(&mut tmd))
        .map_err(|_| bad)?;
    let id = u64::from_be_bytes(tmd[0x18c..0x194].try_into().unwrap());
    if id >> 32 != 0x00040000 || id as u32 == 0 {
        return Err(
            "Only base applications are supported. Updates, DLC and system titles are excluded."
                .into(),
        );
    }
    let count = u16::from_be_bytes(tmd[0x1de..0x1e0].try_into().unwrap()) as usize;
    let records = tmd.get(0xb04..0xb04 + count * 0x30).ok_or(bad)?;
    let total = records.chunks_exact(0x30).try_fold(0u64, |sum, record| {
        sum.checked_add(u64::from_be_bytes(record[8..16].try_into().unwrap()))
    });
    if count == 0 || total != Some(content) {
        return Err(bad.into());
    }
    Ok(id)
}

fn check_item(
    item: &mut Item,
    catalog: &Catalog,
    target: DeviceTarget,
    context: &compatibility::Context,
) -> Result<()> {
    let path = Path::new(&item.source);
    let ext = extension_of(&item.name);
    let platform = match ext.as_str() {
        "nds" => "nds",
        "cia" if target == DeviceTarget::Nintendo3ds => "3ds",
        "cia" => return Err("Choose a 3DS for this package.".into()),
        "3ds" | "cci" => return Err("Cartridge image. Choose an installable CIA instead.".into()),
        _ => return Err("Only DS games and 3DS CIA packages can be added here.".into()),
    };
    item.bytes = path.metadata().map_err(|e| e.to_string())?.len();
    if !(1..=push::PUSH_MAX_PAYLOAD_BYTES).contains(&item.bytes) {
        return Err("Empty file or too large for FAT32.".into());
    }
    push::validate_push_filename(&item.name)?;
    if item.name.contains('\\') || item.name.trim() != item.name {
        return Err("Rename this file before adding it.".into());
    }
    let mut header = Vec::new();
    File::open(path)
        .and_then(|f| f.take(128 * 1024).read_to_end(&mut header))
        .map_err(|e| e.to_string())?;
    let info = inspect_rom_header(&header, Some(platform));
    // Omega identifies retail codes. devkitPro homebrew, including Aura Lite,
    // can use the reserved #### marker with a normal NDS header and checksum.
    let detected = match info.as_ref().and_then(|i| i.platform_id.as_deref()) {
        None if !item.cia
            && header.len() >= 0x160
            && &header[12..16] == b"####"
            && matches!(header[0x12], 0 | 2 | 3) =>
        {
            "nds"
        }
        None => return Err("Unrecognized game header. Check this file.".into()),
        Some(id) => id,
    };
    let verdict = catalog.resolve(&item.name, Some(detected), &Choices::default());
    if detected != platform || verdict.system.as_deref() != Some(platform) {
        return Err("The file contents and extension disagree.".into());
    }
    if item.cia {
        let id = validate_cia(File::open(path).map_err(|e| e.to_string())?, item.bytes)?;
        item.title_id = Some(format!("{id:016X}"));
    } else {
        validate_nds(&header, item.bytes)?;
    }
    let rel = library_dest(&DestRequest {
        hardware_id: if target == DeviceTarget::DspicoSd {
            "dspico"
        } else {
            "aura"
        },
        folder: if item.cia {
            Some("cias")
        } else if target == DeviceTarget::DspicoSd {
            None
        } else {
            Some("roms/nds")
        },
        item_platform: Some(platform),
        file_name: &item.name,
        ..Default::default()
    })
    .ok_or("Cannot resolve game folder.")?;
    item.destination = omega::validate_intent_dest_rel(&rel)?;
    item.hash = digest(path, item.bytes)?;
    item.compatibility = Some(if item.cia {
        compatibility::Assessment::installer()
    } else {
        context.assess(&item.destination, &header)
    });
    Ok(())
}

/// Promote a staged file without replacing a file that arrived after review.
/// The same rule applies when putting a previous copy back during rollback.
pub(crate) fn rename_new(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, src, CWD, dst, RenameFlags::NOREPLACE)?;
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
    {
        fs::hard_link(src, dst)?;
        fs::remove_file(src)?;
    }
    Ok(())
}

pub(crate) fn directory(root: &Path, rel: &str, create: bool) -> Result<PathBuf> {
    if rel.contains('\\')
        || rel.split('/').any(|part| matches!(part, "" | "." | ".."))
        || Path::new(rel)
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err("Invalid card-relative destination.".into());
    }
    let mut dir = root.to_owned();
    for part in Path::new(rel).parent().unwrap().components() {
        dir.push(part);
        if create
            && let Err(e) = fs::create_dir(&dir)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e.to_string());
        }
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !m.is_symlink() => (),
            Err(e) if !create && e.kind() == io::ErrorKind::NotFound => (),
            _ => return Err("The destination folder is blocked or points elsewhere.".into()),
        }
    }
    Ok(dir)
}

fn reconcile(root: &Path, item: &Item) -> Result<()> {
    use omega::*;
    let rel = &item.destination;
    let key = root.to_string_lossy();
    let dst = directory(root, rel, false)?.join(&item.name);
    let mut card = BTreeMap::new();
    match fs::symlink_metadata(&dst) {
        Ok(m) if m.is_file() && !m.is_symlink() => {
            let sha256 = if m.len() == item.bytes {
                Some(digest(&dst, m.len())?)
            } else {
                None
            };
            card.insert(
                rel.clone(),
                ObservedCardFile {
                    rel_path: rel.clone(),
                    exists: true,
                    bytes: m.len(),
                    sha256,
                },
            );
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err("Destination is not a regular game file.".into()),
    }
    let intent = OfflineIntentRecord {
        id: item.hash.clone(),
        card_key: key.to_string(),
        card_label: key.to_string(),
        target_id: "aura".into(),
        op_kind: IntentOpKind::CopyToCard,
        title: item.name.clone(),
        source_path: Some(item.source.clone()),
        dest_rel_path: rel.clone(),
        expected_source_sha256: Some(item.hash.clone()),
        expected_card_sha256: None,
        patch_spec: None,
        status: IntentStatus::Queued,
        created_at: 0,
        updated_at: 0,
    };
    let host = BTreeMap::from([(
        item.source.clone(),
        ObservedHostFile {
            path: item.source.clone(),
            exists: true,
            bytes: item.bytes,
            sha256: Some(item.hash.clone()),
        },
    )]);
    let plan = reconcile_offline_intents(&key, &key, "aura", &[intent], &card, &host);
    match plan.items[0].verdict {
        ReconcileVerdict::Ready => Ok(()),
        ReconcileVerdict::AlreadySatisfied => Err("Already on the card. Exact match.".into()),
        _ => Err("A different file uses this name. Rename the new file or skip it.".into()),
    }
}

pub fn review(
    paths: Vec<String>,
    selected_card: Option<String>,
    receiver: Option<String>,
    mut progress: impl FnMut(&str, usize, usize),
) -> Result<Plan> {
    if selected_card.is_some() == receiver.is_some() {
        return Err("Choose one destination.".into());
    }
    let receiver = receiver
        .as_deref()
        .map(push::normalize_host_port)
        .transpose()?;
    let root = selected_card.as_deref().map(Path::new);
    let mount = root.map(mount).transpose()?;
    let target = mount
        .as_ref()
        .map_or(DeviceTarget::Nintendo3ds, |m| m.target);
    let catalog = Catalog::builtin();
    let (files, ignored) = collect(paths, &catalog)?;
    let installed = if let Some(root) = root
        && target == DeviceTarget::Nintendo3ds
        && files
            .iter()
            .any(|p| extension_of(&p.to_string_lossy()) == "cia")
    {
        let mut ids = BTreeSet::new();
        let card = aura_lens_core::inspect_card(root).map_err(|e| e.message)?;
        for entry in card.id0_folders {
            for id1 in entry.id1s {
                let relative = format!("Nintendo 3DS/{}/{id1}/title/00040000", entry.id0);
                let folder = executor::resolve_confined_card_path(root, &relative)?;
                if !folder.try_exists().map_err(|e| e.to_string())? {
                    continue;
                }
                for item in fs::read_dir(folder).map_err(|e| e.to_string())? {
                    let app = item.map_err(|e| e.to_string())?;
                    let key = app.file_name().to_string_lossy().to_ascii_lowercase();
                    if key.len() == 8
                        && key.bytes().all(|b| b.is_ascii_hexdigit())
                        && aura_lens_core::browse::installed_app(&app.path())
                    {
                        ids.insert(key);
                    }
                }
            }
        }
        ids
    } else {
        BTreeSet::new()
    };
    let context = compatibility::Context::load(
        root.filter(|_| {
            files
                .iter()
                .any(|f| extension_of(&f.to_string_lossy()) == "nds")
        }),
        target,
    );
    let total = files.len();
    let mut items = Vec::new();
    let (mut hashes, mut names, mut ids) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for path in files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Rename the file using a valid filename.")?
            .to_owned();
        progress(&name, items.len() + 1, total);
        let mut item = Item {
            source: path.display().to_string(),
            cia: extension_of(&name) == "cia",
            name,
            bytes: 0,
            destination: String::new(),
            title_id: None,
            hash: String::new(),
            issue: None,
            compatibility: None,
        };
        let mut check = || -> Result<()> {
            check_item(&mut item, &catalog, target, &context)?;
            if receiver.is_some() {
                let kind = if item.cia {
                    push::PushKind::Cia
                } else {
                    push::PushKind::NdsRom
                };
                push::check_wire_file(kind, &item.name, item.bytes)?;
            }
            if let Some(root) = root {
                reconcile(root, &item)?;
                if let Some(id) = &item.title_id
                    && installed.contains(&id[8..].to_ascii_lowercase())
                {
                    return Err("A matching title is already on this card.".into());
                }
            }
            if hashes.contains(&item.hash) {
                return Err("Duplicate in this batch.".into());
            }
            if names.contains(&item.destination.to_lowercase()) {
                return Err("Name already used in this batch. Rename this file.".into());
            }
            if let Some(id) = &item.title_id
                && !ids.insert(id.clone())
            {
                return Err("Another package for this title is already in the batch.".into());
            }
            hashes.insert(item.hash.clone());
            names.insert(item.destination.to_lowercase());
            Ok(())
        };
        let result = check();
        item.issue = result.err();
        items.push(item);
    }
    if let Some(root) = root
        && Some(self::mount(root)?) != mount
    {
        return Err("The card changed during review. Check the destination again.".into());
    }
    let available = root
        .map(|p| {
            executor::available_space_for_path(p)
                .ok_or("Cannot check card space. Reconnect and review again.")
        })
        .transpose()?;
    Ok(Plan {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        items,
        ignored,
        available,
        selected_card,
        receiver,
        mount,
    })
}

impl Plan {
    pub fn transfer(
        &self,
        index: usize,
        code: &str,
        progress: impl FnMut(u64, u64),
    ) -> Result<Option<push::PushReport>> {
        self.transfer_via(
            index,
            code,
            crate::console_saves::secure::Channel::open,
            progress,
        )
    }
    fn transfer_via(
        &self,
        index: usize,
        code: &str,
        connect: impl FnOnce(&str, &str) -> Result<crate::console_saves::secure::Channel>,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<Option<push::PushReport>> {
        let item = self.items.get(index).ok_or("Unknown transfer.")?;
        if let Some(issue) = &item.issue {
            return Err(issue.clone());
        }
        let source = Path::new(&item.source);
        if !fs::symlink_metadata(source)
            .is_ok_and(|m| m.is_file() && !m.is_symlink() && m.len() == item.bytes)
        {
            return Err("File missing or changed. Review the batch again.".into());
        }
        if let Some(receiver) = &self.receiver {
            let kind = if item.cia {
                push::PushKind::Cia
            } else {
                push::PushKind::NdsRom
            };
            return push::push_via(
                receiver,
                code,
                source,
                kind,
                item.name.clone(),
                Some(&item.hash),
                connect,
                progress,
            )
            .map(Some);
        }
        let root = Path::new(self.selected_card.as_ref().ok_or("Select a card.")?);
        let _guard = executor::VolumeWriteGuard::acquire(root)?;
        let verify_mount = || {
            if Some(mount(root)?) != self.mount {
                return Err("The card has changed. Review the batch again.".to_string());
            }
            Ok(())
        };
        verify_mount()?;
        reconcile(root, item)?;
        executor::check_space(
            item.bytes,
            executor::available_space_for_path(root).ok_or("Cannot read free space.")?,
        )?;
        let dir = directory(root, &item.destination, true)?;
        let dst = dir.join(&item.name);
        let part = dir.join(format!(
            ".lens-{}-{}-{}.part",
            std::process::id(),
            self.id,
            index
        ));
        let mut copy = || -> io::Result<()> {
            let mut reader = File::open(source)?.take(item.bytes + 1);
            let mut writer = File::create_new(&part)?;
            let stage = || -> io::Result<()> {
                let mut buf = vec![0; 256 * 1024];
                let mut done = 0;
                loop {
                    let n = reader.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    if n as u64 > item.bytes - done {
                        return Err(io::Error::other(
                            "File grew during transfer. Review the batch again.",
                        ));
                    }
                    writer.write_all(&buf[..n])?;
                    done += n as u64;
                    progress(done, item.bytes);
                }
                writer.sync_all()?;
                drop(writer);
                if digest(&part, item.bytes).map_err(io::Error::other)? != item.hash {
                    return Err(io::Error::other(
                        "File changed or verification failed. Review the batch again.",
                    ));
                }
                verify_mount().map_err(io::Error::other)?;
                directory(root, &item.destination, false).map_err(io::Error::other)?;
                rename_new(&part, &dst)?;
                Ok(())
            };
            let result = stage();
            if result.is_err()
                && verify_mount().is_ok()
                && directory(root, &item.destination, false).is_ok()
            {
                let _ = fs::remove_file(&part);
            }
            result
        };
        copy().map_err(|e| format!("Couldn’t copy {}. {e}", item.name))?;
        Ok(None)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn rejects_non_relative_destinations_before_creating_directories() {
        let temp = tempfile::tempdir().unwrap();
        for path in [
            "",
            "/",
            "/roms/test.nds",
            "../test.nds",
            "roms/../test.nds",
            "roms/./test.nds",
            r"roms\test.nds",
        ] {
            assert!(directory(temp.path(), path, false).is_err());
        }
        assert!(directory(temp.path(), "roms/../test.nds", true).is_err());
        assert!(!temp.path().join("roms").exists());
    }

    pub(crate) fn make_nds(suffix: u8) -> Vec<u8> {
        let mut data = vec![0; 65536];
        data[..4].copy_from_slice(b"Demo");
        data[12..16].copy_from_slice(b"ABCE");
        data[0x15e] = 1;
        for i in [0x20, 0x30] {
            data[i + 1] = 4;
            data[i + 12] = 32;
        }
        let crc = header_crc(&data[..0x15e]);
        data[0x15e..0x160].copy_from_slice(&crc.to_le_bytes());
        data[4000] = suffix;
        data
    }
    #[test]
    fn rejects_ds_images_overlapping_the_header() {
        for p in [0x20, 0x30] {
            let mut game = make_nds(0);
            game[p..p + 4].copy_from_slice(&352u32.to_le_bytes());
            let crc = header_crc(&game[..0x15e]);
            game[0x15e..0x160].copy_from_slice(&crc.to_le_bytes());
            assert!(validate_nds(&game, game.len() as u64).is_err());
        }
    }

    pub(crate) fn make_cia(id: u64) -> Vec<u8> {
        let mut data = vec![0; 0x3000];
        for (off, n) in [(0, 0x2020u32), (8, 64), (12, 64), (16, 0xb34), (24, 128)] {
            data[off..off + 4].copy_from_slice(&n.to_le_bytes());
        }
        let tmd = 0x20c0;
        data[tmd + 0x1de..tmd + 0x1e0].copy_from_slice(&1u16.to_be_bytes());
        data[tmd + 0xb0c..tmd + 0xb14].copy_from_slice(&128u64.to_be_bytes());
        data[0x224c..0x2254].copy_from_slice(&id.to_be_bytes());
        data
    }
    #[test]
    fn rejects_damaged_content_tables_and_unsafe_names_on_both_transports() {
        for (off, value) in [
            (16, 0),
            (0x20c0 + 0x1df, 0),
            (0x20c0 + 0x1df, 2),
            (0x20c0 + 0xb13, 1),
        ] {
            let mut cia = make_cia(0x000400000a0a0000);
            cia[off] = value;
            assert!(validate_cia(io::Cursor::new(&cia), cia.len() as u64).is_err());
        }
        let tmp = fixture();
        let file = tmp.path().join("in/CON.nds");
        fs::write(&file, make_nds(0)).unwrap();
        for (local, remote) in [
            (Some(tmp.path().display().to_string()), None),
            (None, Some("192.168.1.1:5002".into())),
        ] {
            let plan = review(
                vec![file.display().to_string()],
                local,
                remote,
                |_, _, _| {},
            )
            .unwrap();
            assert!(plan.items[0].issue.as_ref().unwrap().contains("reserved"));
        }
    }
    fn card(d: &Path) -> Plan {
        review(
            vec![d.join("in").display().to_string()],
            Some(d.display().to_string()),
            None,
            |_, _, _| {},
        )
        .unwrap()
    }
    fn fixture() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::create_dir(d.join("in")).unwrap();
        fs::write(d.join("in/a.nds"), make_nds(1)).unwrap();
        fs::write(d.join("in/b.cia"), make_cia(0x000400000a0a0000)).unwrap();
        fs::write(d.join("_picoboot.nds"), "demo").unwrap();
        tmp
    }
    #[test]
    fn compatibility_is_separate_from_transfer_on_card_and_air() {
        let tmp = fixture();
        let d = tmp.path();
        let air = review(
            vec![d.join("in").display().to_string()],
            None,
            Some("192.168.1.1:5002".into()),
            |_, _, _| {},
        )
        .unwrap();
        let ds = air.items[0].compatibility.as_ref().unwrap();
        assert_eq!(ds.launch, "Check on 3DS");
        assert!(ds.player.is_none() && ds.save_path.is_none());
        let cia = air.items[1].compatibility.as_ref().unwrap();
        assert_eq!(cia.launch, "Install on 3DS");
        assert!(cia.save_path.is_none());

        // A filename alone cannot identify the menu or its save rules.
        fs::write(d.join("LAUNCHER.nds"), "another launcher").unwrap();
        let flash = card(d);
        let check = flash.items[0].compatibility.as_ref().unwrap();
        assert!(check.player.is_none() && check.save_path.is_none());
        assert_eq!(check.launch, "Check flashcart menu");
        assert!(flash.items[1].issue.is_some());
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/ds/LAUNCHER.nds"),
            d.join("LAUNCHER.nds"),
        )
        .unwrap();
        let lite = card(d);
        let local = lite.items[0].compatibility.as_ref().unwrap();
        assert_eq!(local.launch, "Aura Lite detected");
        assert_eq!(local.player.as_deref(), Some("Owner"));
        assert_eq!(local.save_path.as_deref(), Some("roms/nds/a.sav"));

        fs::create_dir(d.join("Nintendo 3DS")).unwrap();
        for (unit, code, launch) in [
            (3, b"ABCE", "DSi only"),
            (0, b"####", "Check homebrew loader"),
        ] {
            let mut rom = make_nds(1);
            rom[18] = unit;
            rom[12..16].copy_from_slice(code);
            let crc = header_crc(&rom[..0x15e]);
            rom[0x15e..0x160].copy_from_slice(&crc.to_le_bytes());
            fs::write(d.join("in/a.nds"), rom).unwrap();
            let plan = card(d);
            assert!(plan.items[0].issue.is_none());
            let item = plan.items[0].compatibility.as_ref().unwrap();
            assert!(item.attention && item.save_path.is_none());
            assert_eq!(item.launch, launch);
        }
        assert!(!d.join("roms").exists());
    }

    #[test]
    fn read_only_library_and_review_agree_and_never_assume_owner_when_profile_is_ambiguous() {
        use aura_lens_core::{
            PROFILES_MANIFEST_REL, default_profiles_manifest, resolve_effective_ds_sav_rel_path,
        };
        let tmp = fixture();
        let d = tmp.path();
        fs::create_dir(d.join("Nintendo 3DS")).unwrap();
        fs::create_dir_all(d.join("roms/nds")).unwrap();
        fs::write(d.join("roms/nds/a.sav"), b"keep").unwrap();
        let plan = card(d);
        let before = plan.items[0].compatibility.as_ref().unwrap();
        assert_eq!(before.launch, "Check system setup");
        assert_eq!(before.save_path.as_deref(), Some("roms/nds/a.sav"));
        plan.transfer(0, "", |_, _| {}).unwrap();
        let read = || compatibility::on_card(d, "roms/nds/a.nds").unwrap();
        assert_eq!(
            serde_json::to_value(before).unwrap(),
            serde_json::to_value(read()).unwrap()
        );
        assert!(compatibility::on_card(d, "../a.nds").is_err());
        fs::write(d.join("roms/nds/a.sav.bak"), b"also keep").unwrap();
        assert!(read().save.contains("recovery"));
        let mut players = default_profiles_manifest();
        let mut second = players.profiles[0].clone();
        second.uid8 = "player02".into();
        second.display_name = "Iris".into();
        second.is_owner = false;
        players.active_uid = second.uid8.clone();
        players.profiles.push(second);
        let manifest = d.join(PROFILES_MANIFEST_REL);
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(&manifest, serde_json::to_vec(&players).unwrap()).unwrap();
        let secondary =
            resolve_effective_ds_sav_rel_path(false, "player02", "ABCE", "roms/nds/a.nds").unwrap();
        fs::create_dir_all(d.join(&secondary).parent().unwrap()).unwrap();
        fs::write(d.join(&secondary), b"second player").unwrap();
        let profile = read();
        assert_eq!(profile.player.as_deref(), Some("Iris"));
        assert_eq!(profile.save_path.as_ref(), Some(&secondary));
        fs::write(
            d.join(format!("{secondary}.meta")),
            b"/roms/nds/another.nds",
        )
        .unwrap();
        assert!(read().save.contains("another ROM"));
        fs::write(manifest, b"broken manifest").unwrap();
        assert!(read().player.is_none() && read().save_path.is_none());
        assert_eq!(fs::read(d.join("roms/nds/a.sav")).unwrap(), b"keep");
        assert_eq!(fs::read(d.join(&secondary)).unwrap(), b"second player");
    }

    #[test]
    fn reviewed_flashcart_and_console() {
        let tmp = fixture();
        let d = tmp.path();
        fs::create_dir(d.join("in/mixed")).unwrap();
        fs::write(d.join("in/mixed/c.NDS"), make_nds(1)).unwrap();
        fs::write(d.join("in/mixed/extra.sav"), "untouched").unwrap();
        fs::write(d.join("in/mixed/system.cia"), make_cia(0x000400100a0a0000)).unwrap();
        let p = card(d);
        assert_eq!(p.ignored, 1);
        assert_eq!(p.items.len(), 4);
        assert!(p.items[1].issue.as_ref().unwrap().contains("3DS"));
        assert!(p.transfer(1, "", |_, _| {}).is_err());
        assert!(!d.join("roms").exists());
        p.transfer(0, "", |_, _| {}).unwrap();
        assert_eq!(fs::read(d.join("roms/nds/a.nds")).unwrap(), make_nds(1));
        assert!(p.items[2].issue.as_ref().unwrap().contains("Duplicate"));
        fs::create_dir(d.join("Nintendo 3DS")).unwrap();
        let p = card(d);
        assert!(p.items[0].issue.as_ref().unwrap().contains("Exact"));
        assert!(
            p.items[3]
                .issue
                .as_ref()
                .unwrap()
                .contains("base applications")
        );
        p.transfer(1, "", |_, _| {}).unwrap();
        assert_eq!(
            fs::read(d.join("cias/b.cia")).unwrap(),
            make_cia(0x000400000a0a0000)
        );
        assert!(!d.join("roms/nds/extra.sav").exists());
    }
    #[test]
    fn homebrew_marker_requires_a_valid_checksum_and_reviewed_card() {
        let tmp = fixture();
        let d = tmp.path();
        let mut game = make_nds(4);
        game[12..16].copy_from_slice(b"####");
        fs::write(d.join("in/a.nds"), &game).unwrap();
        assert!(
            card(d).items[0]
                .issue
                .as_ref()
                .unwrap()
                .contains("checksum")
        );
        let crc = header_crc(&game[..0x15e]);
        game[0x15e..0x160].copy_from_slice(&crc.to_le_bytes());
        fs::write(d.join("in/a.nds"), &game).unwrap();
        let plan = card(d);
        assert!(plan.items[0].issue.is_none());
        fs::create_dir(d.join("Nintendo 3DS")).unwrap();
        assert!(
            plan.transfer(0, "", |_, _| {})
                .unwrap_err()
                .contains("card has changed")
        );
        assert!(!d.join("roms").exists());
    }
    #[test]
    fn changed_and_conflicting_files_are_never_committed() {
        let tmp = fixture();
        let d = tmp.path();
        let p = card(d);
        fs::write(d.join("in/a.nds"), make_nds(2)).unwrap();
        assert!(p.transfer(0, "", |_, _| {}).is_err());
        assert_eq!(fs::read_dir(d.join("roms/nds")).unwrap().count(), 0);
        let p = card(d);
        let dst = d.join("roms/nds/a.nds");
        assert!(
            p.transfer(0, "", |_, _| fs::write(&dst, "keep").unwrap())
                .is_err()
        );
        assert_eq!(fs::read(&dst).unwrap(), b"keep");
        assert!(
            card(d).items[0]
                .issue
                .as_ref()
                .unwrap()
                .contains("different file")
        );
        fs::remove_file(d.join("_picoboot.nds")).unwrap();
        assert!(mount(d).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn refuse_links_and_invalid_headers() {
        let tmp = fixture();
        let d = tmp.path();
        std::os::unix::fs::symlink(d.join("in"), d.join("roms")).unwrap();
        fs::write(d.join("in/c.nds"), "invalid").unwrap();
        let p = card(d);
        assert!(p.items.iter().all(|i| i.issue.is_some()));
    }
    #[test]
    fn two_files_use_separate_authenticated_receipts() {
        use crate::console_saves::secure::mock::{self, KEY, Reply};
        let tmp = fixture();
        let d = tmp.path();

        let p = review(
            vec![d.join("in").display().to_string()],
            None,
            Some("192.168.1.45:5002".into()),
            |_, _, _| {},
        )
        .unwrap();
        for (i, kind) in [2, 1].into_iter().enumerate() {
            let (channel, rx) = mock::receiver(Reply::Ok);
            let report = p
                .transfer_via(
                    i,
                    KEY,
                    |_, _| {
                        // Replace the source pathname after hashing. The sender must
                        // retain the already-verified handle for the entire transfer.
                        if i == 0 {
                            fs::rename(d.join("in/a.nds"), d.join("in/previous")).unwrap();
                            fs::write(d.join("in/a.nds"), make_nds(99)).unwrap();
                        }
                        Ok(channel)
                    },
                    |_, _| {},
                )
                .unwrap()
                .unwrap();
            assert_eq!(rx.join().unwrap(), (kind, p.items[i].name.clone()));
            assert_eq!(report.filename, p.items[i].name);
            assert_eq!(report.sha256_hex, p.items[i].hash);
        }
        fs::write(d.join("in/a.nds"), make_nds(3)).unwrap();
        assert!(
            p.transfer(0, KEY, |_, _| {})
                .unwrap_err()
                .contains("changed")
        );
    }
}
