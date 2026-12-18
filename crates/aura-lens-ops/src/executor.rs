use crate::atomic_fs::write_validated_atomic;
use crate::github::{cached_artifact_path, verify_cached_artifact_file};
use crate::loaders::install_pico_loader_binaries_tx_inner;
use aura_lens_core::{
    MigrationPlan, PlanOp, ResolvedArtifact, sha256_hex, validate_editable_config_path,
    validate_plan_id, validate_rel_path, validate_safe_delete_descendant_rel,
    validate_safe_delete_path,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{Cursor, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::Disks;
use crate::archive::{open_zip, read_member};

static VOLUME_LOCKS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

pub(crate) struct VolumeWriteGuard {
    canon_path: PathBuf,
    // Keep an exclusive host-side advisory lock until the last mutation finishes.
    lock: File,
}

impl VolumeWriteGuard {
    pub(crate) fn acquire(card_path: &Path) -> Result<Self, String> {
        let guard=Self::lock_for_eject(card_path)?;
        crate::volumes::check_reviewed_root(card_path)?;
        Ok(guard)
    }

    /// Exclude writers even if this disk cannot be used for setup.
    pub(crate) fn lock_for_eject(card_path:&Path)->Result<Self,String> {
        let canon = fs::canonicalize(card_path)
            .map_err(|e| format!("Cannot resolve card path {}: {e}", card_path.display()))?;
        if card_path.is_symlink() || !canon.is_dir() {
            return Err("Select a real card directory.".into());
        }
        // Keep the lock outside the SD, including during eject. Never unlink the file:
        // reopening a new inode would defeat exclusion between Lens, DEV and CLI.
        let key = sha256_hex(canon.as_os_str().as_encoded_bytes());
        let lock_path = std::env::temp_dir().join(format!("dev.tau.auralens-{key}.lock"));
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
        }
        let lock = options.open(lock_path).map_err(|e| format!("Cannot open volume lock: {e}"))?;
        if !lock.metadata().is_ok_and(|m| m.is_file()) {
            return Err("Invalid volume lock.".into());
        }
        lock.try_lock().map_err(|_|format!("Another operation is already writing to {}",card_path.display()))?;
        let locks = VOLUME_LOCKS.get_or_init(|| Mutex::new(HashSet::new()));
        let mut set = locks
            .lock()
            .map_err(|_| "Volume lock poisoned".to_string())?;
        if !set.insert(canon.clone()) {
            return Err(format!(
                "Another operation is already writing to {}",
                card_path.display()
            ));
        }
        Ok(Self { canon_path: canon, lock })
    }
}

impl Drop for VolumeWriteGuard {
    fn drop(&mut self) {
        if let Some(locks) = VOLUME_LOCKS.get()
            && let Ok(mut set) = locks.lock()
        {
            // Release before advertising availability, even if a spawned child
            // still has a duplicate of the descriptor during fork/exec.
            let _ = self.lock.unlock();
            set.remove(&self.canon_path);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupMode {
    #[default]
    Full,
    Essential,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub kind: String,
    pub current: u64,
    pub total: u64,
    pub label: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub file_bytes_done: u64,
    pub file_bytes_total: u64,
    pub speed_bytes_per_sec: u64,
    pub eta_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupReport {
    pub backup_dir: String,
    pub backup_mode: BackupMode,
    pub files_copied: u64,
    pub files_verified: u64,
    pub files_skipped: u64,
    pub files_total: u64,
    pub bytes_copied: u64,
    pub bytes_total: u64,
    pub completed: bool,
    pub resumed: bool,
    pub manifest_path: Option<String>,
    pub paused_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpStatus {
    Verified,
    Deleted,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutedOpRecord {
    pub label: String,
    pub status: OpStatus,
    pub dest_rel: String,
    pub verified_sha256: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionReport {
    pub plan_id: String,
    pub card_path: String,
    pub journal_path: String,
    pub records: Vec<ExecutedOpRecord>,
    pub warnings: Vec<String>,
}

fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn should_skip_backup_entry(name: &str) -> bool {
    matches!(
        name,
        ".fseventsd" | ".Spotlight-V100" | ".Trashes" | "System Volume Information"
    ) || name.starts_with("._")
}

const MAX_TREE_DEPTH: usize = 24;
const MAX_TREE_ENTRIES: usize = 250_000;

fn collect_files(
    root: &Path,
    base: &Path,
    out: &mut Vec<(PathBuf, PathBuf, u64)>,
    remaining: &mut usize,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_TREE_DEPTH {
        return Err("Backup folder depth exceeds the safety limit.".into());
    }
    let entries =
        fs::read_dir(root).map_err(|e| format!("Failed reading {}: {e}", root.display()))?;
    for entry_res in entries {
        *remaining = remaining.checked_sub(1).ok_or("Backup scan exceeded the entry limit.")?;
        let entry = entry_res
            .map_err(|e| format!("Failed iterating {}: {e}", root.display()))?;
        let name = entry.file_name().into_string()
            .map_err(|_| format!("Rename the non-UTF-8 entry in {} before backup.", root.display()))?;
        if name.contains('\\') {
            return Err(format!("Rename /{name} before backup. Backslashes are not supported."));
        }
        if should_skip_backup_entry(&name) {
            continue;
        }
        let path = entry.path();
        if root == base && ["backup-state.json", "backup-manifest.json"].iter().any(|file| {
            ["", ".bak", ".part"].iter().any(|suffix| name.eq_ignore_ascii_case(&format!("{file}{suffix}")))
        }) {
            return Err(format!("Move or rename /{name} before backup. Lens needs this name for backup records."));
        }
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("Failed reading metadata for {}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files(&path, base, out, remaining, depth+1)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|e| format!("Path prefix error: {e}"))?
                .to_path_buf();
            out.push((path, rel, meta.len()));
        }
    }
    Ok(())
}

const BACKUP_SPACE_MARGIN_BYTES: u64 = 128 * 1024 * 1024;

fn format_gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

/// Finds available disk space for `path` by matching the longest mount-point prefix.
pub fn available_space_for_path(path: &Path) -> Option<u64> {
    let canon_target = fs::canonicalize(path).ok()?;
    let disks = Disks::new_with_refreshed_list();
    let mut best: Option<(usize, u64)> = None;
    for disk in &disks {
        let mount = disk.mount_point();
        let canon_mount = fs::canonicalize(mount).unwrap_or_else(|_| mount.to_path_buf());
        if canon_target.starts_with(&canon_mount) {
            let depth = canon_mount.components().count();
            if best.is_none_or(|(best_depth, _)| depth > best_depth) {
                best = Some((depth, disk.available_space()));
            }
        }
    }
    best.map(|(_, avail)| avail)
}

/// Checks whether `available_bytes` can fit `bytes_needed` plus a 128 MiB safety margin.
pub fn check_space(bytes_needed: u64, available_bytes: u64) -> Result<(), String> {
    if bytes_needed == 0 {
        return Ok(());
    }
    let required = bytes_needed.saturating_add(BACKUP_SPACE_MARGIN_BYTES);
    if available_bytes < required {
        return Err(format!(
            "Not enough free space on destination drive: need {} (including 128 MB margin), but only {} is available. Free up space or choose another drive and resume.",
            format_gb(required),
            format_gb(available_bytes)
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupManifestFileEntry {
    rel_path: String,
    size_bytes: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupManifestDoc {
    source_card: String,
    #[serde(default)]
    source_id: Option<String>,
    backup_mode: BackupMode,
    created_unix: u64,
    files_copied: u64,
    files_verified: u64,
    files_skipped: u64,
    files_total: u64,
    bytes_copied: u64,
    files: Vec<BackupManifestFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupStateDoc {
    schema_version: u32,
    source_card: String,
    #[serde(default)]
    source_id: Option<String>,
    backup_mode: BackupMode,
    updated_unix: u64,
    #[serde(default)]
    registered_temps: Vec<String>,
    #[serde(default)]
    file_digests: BTreeMap<String, String>,
    report: BackupReport,
}

fn stream_file_sha256_and_len(path: &Path, buf: &mut [u8]) -> std::io::Result<(u64, String)> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    loop {
        let n = f.read(buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total = total.saturating_add(n as u64);
    }
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((total, hex))
}

fn write_backup_state_doc(backup_dir: &Path, doc: &BackupStateDoc) -> Result<(), String> {
    let state_path = backup_dir.join("backup-state.json");
    let bytes = serde_json::to_vec_pretty(doc)
        .map_err(|e| format!("Failed serializing backup state: {e}"))?;
    write_validated_atomic(&state_path, &bytes, validate_json_object)
}

const STREAM_BUFFER_BYTES: usize = 4 * 1024 * 1024;
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(150);

/// Returns `true` only for large installed game content binaries under
/// `Nintendo 3DS/<id0>/<id1>/title/.../content/*.app`. Never skips saves, extdata, dbs, or CFW.
pub fn is_large_game_binary(rel: &Path) -> bool {
    let comps: Vec<String> = rel
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(|s| s.to_ascii_lowercase()))
        .collect();
    if comps.len() < 7 || comps[0] != "nintendo 3ds" {
        return false;
    }
    let is_hex32 = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_hex32(&comps[1]) || !is_hex32(&comps[2]) {
        return false;
    }
    let has_title = comps[3] == "title";
    let has_content = comps[4..comps.len() - 1].iter().any(|s| s == "content");
    let is_app = comps.last().is_some_and(|name| name.ends_with(".app"));
    has_title && has_content && is_app
}

struct PausedSnapshot<'a> {
    source_id: &'a str,
    backup_mode: BackupMode,
    files_copied: u64,
    files_verified: u64,
    files_skipped: u64,
    files_total: u64,
    bytes_copied: u64,
    bytes_total: u64,
    resumed: bool,
    registered_temps: &'a [String],
    file_digests: &'a BTreeMap<String, String>,
}

fn save_paused_report(
    backup_dir: &Path,
    canon_card: &Path,
    snap: PausedSnapshot<'_>,
    paused_reason: String,
) -> BackupReport {
    let report = BackupReport {
        backup_dir: backup_dir.display().to_string(),
        backup_mode: snap.backup_mode,
        files_copied: snap.files_copied,
        files_verified: snap.files_verified,
        files_skipped: snap.files_skipped,
        files_total: snap.files_total,
        bytes_copied: snap.bytes_copied,
        bytes_total: snap.bytes_total,
        completed: false,
        resumed: snap.resumed,
        manifest_path: None,
        paused_reason: Some(paused_reason),
    };
    let doc = BackupStateDoc {
        schema_version: 3,
        source_card: canon_card.display().to_string(),
        source_id: Some(snap.source_id.to_owned()),
        backup_mode: snap.backup_mode,
        updated_unix: unix_timestamp(),
        registered_temps: snap.registered_temps.to_vec(),
        file_digests: snap.file_digests.clone(),
        report: report.clone(),
    };
    let _ = write_backup_state_doc(backup_dir, &doc);
    report
}

struct StreamTracker<'a, F> {
    start: Instant,
    last_emit: Instant,
    bytes_written_this_run: u64,
    bytes_done_before_file: u64,
    bytes_total: u64,
    file_index_one_based: u64,
    files_total: u64,
    label: String,
    on_progress: &'a mut F,
}

impl<F: FnMut(ProgressEvent)> StreamTracker<'_, F> {
    fn emit(&mut self, file_bytes_done: u64, file_bytes_total: u64) {
        let bytes_done = self.bytes_done_before_file.saturating_add(file_bytes_done);
        let elapsed = self.start.elapsed().as_secs_f64();
        let speed = if elapsed >= 0.05 && self.bytes_written_this_run > 0 {
            (self.bytes_written_this_run as f64 / elapsed) as u64
        } else {
            0
        };
        let remaining = self.bytes_total.saturating_sub(bytes_done);
        let eta_seconds = remaining.checked_div(speed);
        (self.on_progress)(ProgressEvent {
            kind: "backup".into(),
            current: self.file_index_one_based,
            total: self.files_total,
            label: self.label.clone(),
            bytes_done,
            bytes_total: self.bytes_total,
            file_bytes_done,
            file_bytes_total,
            speed_bytes_per_sec: speed,
            eta_seconds,
        });
    }
}

fn stream_copy_file<F: FnMut(ProgressEvent)>(
    src: &Path,
    temp: tempfile::NamedTempFile,
    dest: &Path,
    file_size: u64,
    buf: &mut [u8],
    tracker: &mut StreamTracker<'_, F>,
) -> std::io::Result<String> {
    tracker.emit(0, file_size);

    let mut reader = File::open(src)?;
    let (mut writer, tmp_dest) = temp.into_parts();
    let mut hasher = Sha256::new();
    let mut file_done = 0u64;

    loop {
        let n = reader.read(buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        file_done = file_done.saturating_add(n as u64);
        tracker.bytes_written_this_run = tracker.bytes_written_this_run.saturating_add(n as u64);

        if tracker.last_emit.elapsed() >= PROGRESS_EMIT_INTERVAL {
            tracker.last_emit = Instant::now();
            tracker.emit(file_done.min(file_size), file_size);
        }
    }

    if file_done != file_size {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            format!(
                "Source file size changed mid-backup (expected {file_size} bytes, read {file_done})"
            ),
        ));
    }

    writer.flush()?;
    writer.sync_all()?;
    drop(writer);

    let src_sha: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let (staged_len, staged_sha) = stream_file_sha256_and_len(&tmp_dest, buf)?;
    if staged_len != file_size || staged_sha != src_sha {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "Staged backup readback SHA-256 verification failed",
        ));
    }

    tmp_dest.persist(dest).map_err(|e| e.error)?;

    let (final_len, final_sha) = stream_file_sha256_and_len(dest, buf)?;
    if final_len != file_size || final_sha != src_sha {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "Finalized backup readback SHA-256 verification failed",
        ));
    }

    tracker.emit(file_size, file_size);
    Ok(src_sha)
}

// Prefer the volume UUID digest when available. BSD device numbers can
// change when the same card is remounted. Folders use the device and inode.
fn backup_source_id(card: &Path) -> Result<String, String> {
    let token = aura_lens_core::inspect::root_token(card).map_err(|e| e.message)?;
    Ok(match token.split_once('.') {
        Some((_, uuid)) => format!("volume-{uuid}"),
        None => token,
    })
}

fn validate_and_bind_resume_folder(
    backup_dir: &Path,
    canon_card: &Path,
    source_id: &str,
    mode: BackupMode,
) -> Result<(Vec<String>, BTreeMap<String, String>), String> {
    let expected_card = canon_card.display().to_string();
    let state_path = backup_dir.join("backup-state.json");
    let manifest_path = backup_dir.join("backup-manifest.json");

    let mut bound = false;
    let mut registered_temps = Vec::new();
    let mut file_digests = BTreeMap::new();

    match fs::symlink_metadata(&state_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Failed inspecting backup-state.json: {e}")),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err("backup-state.json is not a regular file.".into());
            }
            let raw = fs::read_to_string(&state_path)
                .map_err(|e| format!("Failed reading backup-state.json: {e}"))?;
            let state: BackupStateDoc = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid backup-state.json format: {e}"))?;
            if state.source_card != expected_card {
                return Err(format!(
                    "Backup folder belongs to a different source card ('{}', expected '{}').",
                    state.source_card, expected_card
                ));
            }
            if (state.schema_version >= 3 && state.source_id.is_none())
                || state.source_id.as_deref().is_some_and(|id| id != source_id)
            {
                return Err("The card at this location changed. Reconnect the original card or start a new backup.".into());
            }
            if state.backup_mode != mode {
                return Err(format!(
                    "Backup folder mode mismatch ({:?} vs requested {:?}).",
                    state.backup_mode, mode
                ));
            }
            bound = true;
            registered_temps = state.registered_temps;
            file_digests.extend(state.file_digests);
        }
    }

    match fs::symlink_metadata(&manifest_path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Failed inspecting backup-manifest.json: {e}")),
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err("backup-manifest.json is not a regular file.".into());
            }
            let raw = fs::read_to_string(&manifest_path)
                .map_err(|e| format!("Failed reading backup-manifest.json: {e}"))?;
            let manifest: BackupManifestDoc = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid backup-manifest.json format: {e}"))?;
            if manifest.source_card != expected_card {
                return Err(format!(
                    "Backup manifest belongs to a different source card ('{}', expected '{}').",
                    manifest.source_card, expected_card
                ));
            }
            if manifest.source_id.as_deref().is_some_and(|id| id != source_id) {
                return Err("The card at this location changed. Reconnect the original card or start a new backup.".into());
            }
            if manifest.backup_mode != mode {
                return Err(format!(
                    "Backup manifest mode mismatch ({:?} vs requested {:?}).",
                    manifest.backup_mode, mode
                ));
            }
            bound = true;
            for entry in manifest.files {
                file_digests.insert(entry.rel_path, entry.sha256);
            }
        }
    }

    if !bound {
        return Err(
            "Selected folder is missing backup-state.json or backup-manifest.json bound to this SD card and mode."
                .into(),
        );
    }

    Ok((registered_temps, file_digests))
}

fn clean_registered_backup_temps(
    backup_dir: &Path,
    registered_temps: &[String],
) -> Result<(), String> {
    for tmp_rel in registered_temps {
        validate_rel_path(tmp_rel).map_err(|e| e.message)?;
        let file_name = Path::new(tmp_rel)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if !file_name.ends_with(".dsdoc.tmp") {
            return Err(format!(
                "Refusing to delete non-temp registered path '{tmp_rel}'."
            ));
        }
        let abs = resolve_confined_card_path(backup_dir,tmp_rel)?;
        match fs::symlink_metadata(&abs) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Failed inspecting temp file {}: {e}", abs.display())),
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(format!(
                        "Refusing to remove non-regular temp path {}",
                        abs.display()
                    ));
                }
                fs::remove_file(&abs)
                    .map_err(|e| format!("Failed cleaning registered temp {}: {e}", abs.display()))?;
            }
        }
    }
    Ok(())
}

fn backup_or_resume_card<F>(
    card_path: &Path,
    dest_dir_or_parent: &Path,
    mode: BackupMode,
    resume_existing: bool,
    mut on_progress: F,
) -> Result<BackupReport, String>
where
    F: FnMut(ProgressEvent),
{
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    if !dest_dir_or_parent.is_dir() {
        return Err(format!(
            "Backup destination does not exist: {}",
            dest_dir_or_parent.display()
        ));
    }

    let canon_card =
        fs::canonicalize(card_path).map_err(|e| format!("Failed resolving card path: {e}"))?;
    let canon_dest = fs::canonicalize(dest_dir_or_parent)
        .map_err(|e| format!("Failed resolving backup path: {e}"))?;

    if canon_dest.starts_with(&canon_card) {
        return Err("Backup destination cannot be inside the SD card itself.".into());
    }

    if resume_existing && canon_card.starts_with(&canon_dest) {
        return Err("A resumed backup cannot contain the source card.".into());
    }

    // Prevent Lens writers/eject during a snapshot, including other processes.
    // Read-only backups are also available for unrecognised cards.
    let _source_guard = VolumeWriteGuard::lock_for_eject(&canon_card)?;
    let source_id = backup_source_id(&canon_card)?;
    let _destination_guard = resume_existing.then(|| VolumeWriteGuard::lock_for_eject(&canon_dest)).transpose()?;
    let mut backup_dir = canon_dest.clone();
    let mut existing_digests = if resume_existing {
        let (reg_temps, digests) =
            validate_and_bind_resume_folder(&canon_dest, &canon_card, &source_id, mode)?;
        clean_registered_backup_temps(&canon_dest, &reg_temps)?;
        digests
    } else {
        BTreeMap::new()
    };

    let mut all_files = Vec::new();
    let mut remaining = MAX_TREE_ENTRIES;
    collect_files(&canon_card, &canon_card, &mut all_files, &mut remaining, 0)?;
    let files: Vec<_> = match mode {
        BackupMode::Full => all_files,
        BackupMode::Essential => all_files
            .into_iter()
            .filter(|(_, rel, _)| !is_large_game_binary(rel))
            .collect(),
    };

    let files_total = files.len() as u64;
    let bytes_total: u64 = files.iter().map(|(_, _, sz)| *sz).sum();

    let mut buf = vec![0u8; STREAM_BUFFER_BYTES];
    let mut completed_bytes_existing = 0u64;
    let mut bytes_remaining = 0u64;
    let mut files_skipped = 0u64;
    let mut files_verified = 0u64;
    let mut manifest_entries = Vec::new();
    let mut pending_indices = Vec::new();
    let mut registered_temps: Vec<String> = Vec::new();

    for (idx, (src, rel, size)) in files.iter().enumerate() {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let verified_sha_opt = if resume_existing {
            let dest = resolve_confined_card_path(&backup_dir, &rel_str)?;
            match fs::symlink_metadata(&dest) {
                Ok(m) if !m.file_type().is_symlink() && m.is_file() && m.len() == *size => {
                    match (
                        stream_file_sha256_and_len(src, &mut buf),
                        stream_file_sha256_and_len(&dest, &mut buf),
                    ) {
                        (Ok((src_len, src_sha)), Ok((dst_len, dst_sha)))
                            if src_len == *size
                                && dst_len == *size
                                && src_sha == dst_sha
                                && existing_digests
                                    .get(&rel_str)
                                    .is_none_or(|exp| exp == &dst_sha) =>
                        {
                            Some(dst_sha)
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(verified_sha) = verified_sha_opt {
            files_skipped += 1;
            files_verified += 1;
            completed_bytes_existing = completed_bytes_existing.saturating_add(*size);
            existing_digests.insert(rel_str.clone(), verified_sha.clone());
            manifest_entries.push(BackupManifestFileEntry {
                rel_path: rel_str,
                size_bytes: *size,
                sha256: verified_sha,
            });
        } else {
            bytes_remaining = bytes_remaining.saturating_add(*size);
            pending_indices.push(idx);
        }
    }

    if let Some(avail) = available_space_for_path(&canon_dest)
        && let Err(space_err) = check_space(bytes_remaining, avail)
    {
        if resume_existing {
            return Ok(save_paused_report(
                &backup_dir,
                &canon_card,
                PausedSnapshot {
                    source_id: &source_id,
                    backup_mode: mode,
                    files_copied: 0,
                    files_verified,
                    files_skipped,
                    files_total,
                    bytes_copied: completed_bytes_existing,
                    bytes_total,
                    resumed: true,
                    registered_temps: &registered_temps,
                    file_digests: &existing_digests,
                },
                space_err,
            ));
        }
        return Err(space_err);
    }

    if !resume_existing {
        // An existing backup (or symlink) must never be reused by a new job.
        backup_dir = tempfile::Builder::new()
            .prefix(&format!("aura-lens-backup-{}-", unix_timestamp()))
            .tempdir_in(&canon_dest)
            .map_err(|e| format!("Failed creating backup folder: {e}"))?
            .keep();
    }

    // Persist bound backup-state.json before copying files so any crash/pause identifies card, mode & temps.
    let initial_state = BackupStateDoc {
        schema_version: 3,
        source_card: canon_card.display().to_string(),
        source_id: Some(source_id.clone()),
        backup_mode: mode,
        updated_unix: unix_timestamp(),
        registered_temps: Vec::new(),
        file_digests: existing_digests.clone(),
        report: BackupReport {
            backup_dir: backup_dir.display().to_string(),
            backup_mode: mode,
            files_copied: 0,
            files_verified,
            files_skipped,
            files_total,
            bytes_copied: completed_bytes_existing,
            bytes_total,
            completed: false,
            resumed: resume_existing,
            manifest_path: None,
            paused_reason: None,
        },
    };
    write_backup_state_doc(&backup_dir, &initial_state)?;

    let mut files_copied = 0u64;
    let mut bytes_copied = completed_bytes_existing;
    let run_start = Instant::now();
    let mut bytes_written_this_run = 0u64;

    if files_skipped > 0 {
        on_progress(ProgressEvent {
            kind: "backup".into(),
            current: files_skipped,
            total: files_total,
            label: format!("Resuming: {files_skipped} existing files verified by SHA-256"),
            bytes_done: completed_bytes_existing,
            bytes_total,
            file_bytes_done: 0,
            file_bytes_total: 0,
            speed_bytes_per_sec: 0,
            eta_seconds: None,
        });
    }

    for (offset, idx) in pending_indices.into_iter().enumerate() {
        let (src, rel, size) = &files[idx];
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let dest = resolve_confined_card_path(&backup_dir, &rel_str)?;
        if let Some(parent) = dest.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            let reason = format!("Paused while creating folder for {}: {e}", rel.display());
            return Ok(save_paused_report(
                &backup_dir,
                &canon_card,
                PausedSnapshot {
                    source_id: &source_id,
                    backup_mode: mode,
                    files_copied,
                    files_verified,
                    files_skipped,
                    files_total,
                    bytes_copied,
                    bytes_total,
                    resumed: resume_existing,
                    registered_temps: &registered_temps,
                    file_digests: &existing_digests,
                },
                reason,
            ));
        }

        let temp = tempfile::Builder::new()
            .prefix(".lens-")
            .suffix(".dsdoc.tmp")
            .tempfile_in(dest.parent().unwrap_or(&backup_dir))
            .map_err(|e| format!("Failed creating a temporary backup file for {}: {e}", rel.display()))?;
        let tmp_rel = temp.path().strip_prefix(&backup_dir)
            .map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
        registered_temps.push(tmp_rel.clone());
        let mid_state = BackupStateDoc {
            schema_version: 3,
            source_card: canon_card.display().to_string(),
            source_id: Some(source_id.clone()),
            backup_mode: mode,
            updated_unix: unix_timestamp(),
            registered_temps: registered_temps.clone(),
            // Resuming re-hashes *both* files. Avoid reserializing the
            // entire growing digest index after each copy (quadratic I/O).
            file_digests: BTreeMap::new(),
            report: BackupReport {
                backup_dir: backup_dir.display().to_string(),
                backup_mode: mode,
                files_copied,
                files_verified,
                files_skipped,
                files_total,
                bytes_copied,
                bytes_total,
                completed: false,
                resumed: resume_existing,
                manifest_path: None,
                paused_reason: None,
            },
        };
        write_backup_state_doc(&backup_dir, &mid_state)?;

        let mut tracker = StreamTracker {
            start: run_start,
            last_emit: Instant::now(),
            bytes_written_this_run,
            bytes_done_before_file: bytes_copied,
            bytes_total,
            file_index_one_based: files_skipped + offset as u64 + 1,
            files_total,
            label: rel.display().to_string(),
            on_progress: &mut on_progress,
        };

        let copied_sha =
            match stream_copy_file(src, temp, &dest, *size, &mut buf, &mut tracker) {
                Ok(sha) => sha,
                Err(e) => {
                    registered_temps.clear();
                    let reason = format!(
                        "Backup paused on {} ({e}). Free up space if needed and click Resume Backup.",
                        rel.display()
                    );
                    return Ok(save_paused_report(
                        &backup_dir,
                        &canon_card,
                        PausedSnapshot {
                            source_id: &source_id,
                            backup_mode: mode,
                            files_copied,
                            files_verified,
                            files_skipped,
                            files_total,
                            bytes_copied,
                            bytes_total,
                            resumed: resume_existing,
                            registered_temps: &registered_temps,
                            file_digests: &existing_digests,
                        },
                        reason,
                    ));
                }
            };
        bytes_written_this_run = tracker.bytes_written_this_run;
        registered_temps.retain(|p| p != &tmp_rel);
        existing_digests.insert(rel_str.clone(), copied_sha.clone());

        files_copied += 1;
        files_verified += 1;
        bytes_copied = bytes_copied.saturating_add(*size);
        manifest_entries.push(BackupManifestFileEntry {
            rel_path: rel_str,
            size_bytes: *size,
            sha256: copied_sha,
        });
    }

    let manifest_path = backup_dir.join("backup-manifest.json");
    if backup_source_id(&canon_card)? != source_id {
        return Err("The source changed during backup. Reconnect the original card and resume.".into());
    }
    let manifest_doc = BackupManifestDoc {
        source_card: canon_card.display().to_string(),
        source_id: Some(source_id.clone()),
        backup_mode: mode,
        created_unix: unix_timestamp(),
        files_copied,
        files_verified,
        files_skipped,
        files_total,
        bytes_copied,
        files: manifest_entries,
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest_doc)
        .map_err(|e| format!("Failed serializing backup manifest: {e}"))?;
    write_validated_atomic(&manifest_path, &manifest_json, validate_json_object)
        .map_err(|e| format!("Failed writing backup manifest: {e}"))?;

    let state_path = backup_dir.join("backup-state.json");
    if state_path.exists() {
        let _ = fs::remove_file(state_path);
    }

    Ok(BackupReport {
        backup_dir: backup_dir.display().to_string(),
        backup_mode: mode,
        files_copied,
        files_verified,
        files_skipped,
        files_total,
        bytes_copied,
        bytes_total,
        completed: true,
        resumed: resume_existing,
        manifest_path: Some(manifest_path.display().to_string()),
        paused_reason: None,
    })
}

/// Creates a full or essential outside-the-card backup of the SD card's files (with space pre-flight).
pub fn backup_card<F>(
    card_path: &Path,
    dest_parent: &Path,
    mode: BackupMode,
    on_progress: F,
) -> Result<BackupReport, String>
where
    F: FnMut(ProgressEvent),
{
    backup_or_resume_card(card_path, dest_parent, mode, false, on_progress)
}

/// Resumes or incrementally updates an existing DS Doctor backup folder.
pub fn resume_backup_card<F>(
    card_path: &Path,
    existing_backup_dir: &Path,
    mode: BackupMode,
    on_progress: F,
) -> Result<BackupReport, String>
where
    F: FnMut(ProgressEvent),
{
    backup_or_resume_card(card_path, existing_backup_dir, mode, true, on_progress)
}

fn sweep_appledouble(dir: &Path) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(format!(
                "Failed reading {} for AppleDouble sweep: {e}",
                dir.display()
            ));
        }
    };
    for entry_res in entries {
        let entry = entry_res.map_err(|e| {
            format!(
                "Failed iterating {} for AppleDouble sweep: {e}",
                dir.display()
            )
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("._") {
            let p = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&p)
                && !meta.file_type().is_symlink()
                && meta.is_file()
                && meta.len() <= 8192
            {
                let _ = fs::remove_file(p);
            }
        }
    }
    Ok(())
}

fn read_and_verify_cached_artifact(
    cache_dir: &Path,
    art: &ResolvedArtifact,
) -> Result<Vec<u8>, String> {
    if art.sha256.trim().is_empty() {
        return Err(format!(
            "Artifact '{}' is missing an expected SHA-256 digest.",
            art.id
        ));
    }
    let cached = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
    verify_cached_artifact_file(
        &cached,
        (art.size_bytes > 0).then_some(art.size_bytes),
        Some(art.sha256.as_str()),
    )
}

/// Writes `bytes` to a temporary file beside `dest`, flushes with `sync_all()`,
/// reads back and verifies SHA-256 matches `expected_sha256`, and atomically renames into place.
fn write_verified_file(dest: &Path, bytes: &[u8], expected_sha256: &str) -> Result<String, String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent dir {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.dsdoc.tmp.{}",
        dest.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id()
    );
    let tmp_path = dest
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(tmp_name);

    {
        let mut f = File::create_new(&tmp_path)
            .map_err(|e| format!("Failed creating temp file {}: {e}", tmp_path.display()))?;
        f.write_all(bytes)
            .map_err(|e| format!("Failed writing temp file {}: {e}", tmp_path.display()))?;
        f.sync_all()
            .map_err(|e| format!("Failed syncing temp file {}: {e}", tmp_path.display()))?;
    }

    let read_back = fs::read(&tmp_path)
        .map_err(|e| format!("Failed reading back temp file {}: {e}", tmp_path.display()))?;
    let actual_sha = sha256_hex(&read_back);
    if actual_sha != expected_sha256 {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "Read-back SHA-256 mismatch for {}: expected {expected_sha256}, got {actual_sha}",
            dest.display()
        ));
    }

    fs::rename(&tmp_path, dest)
        .map_err(|e| format!("Failed moving verified file into {}: {e}", dest.display()))?;
    Ok(actual_sha)
}

fn is_root_boot_binary(rel: &str) -> bool {
    rel.eq_ignore_ascii_case("_picoboot.nds") || rel.eq_ignore_ascii_case("boot.nds")
}

fn validate_json_object(bytes: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(bytes).is_ok_and(|v| v.is_object())
}

pub use aura_lens_core::verify::resolve_confined_card_path;

fn version_existing_boot_file_if_needed(
    card_path: &Path,
    dest_rel: &str,
    incoming_bytes: &[u8],
    boot_backup_dir: &mut Option<PathBuf>,
) -> Result<(), String> {
    if !is_root_boot_binary(dest_rel) {
        return Ok(());
    }
    let dest_abs = resolve_confined_card_path(card_path, dest_rel)?;
    if !dest_abs.is_file() {
        return Ok(());
    }
    let existing = fs::read(&dest_abs)
        .map_err(|e| format!("Failed reading existing boot file {}: {e}", dest_abs.display()))?;
    if existing.is_empty() {
        return Ok(());
    }
    let existing_sha = sha256_hex(&existing);
    if existing_sha == sha256_hex(incoming_bytes) {
        return Ok(());
    }

    let backup_dir = match boot_backup_dir {
        Some(dir) => dir.clone(),
        None => {
            let ts = unix_timestamp();
            let base = resolve_confined_card_path(card_path, "_lumen/backups")?;
            let mut suffix = 0u32;
            let mut cand = base.join(format!("boot_{ts}"));
            while cand.exists() {
                suffix += 1;
                cand = base.join(format!("boot_{ts}_{suffix}"));
            }
            fs::create_dir_all(&cand)
                .map_err(|e| format!("Failed creating boot backup dir {}: {e}", cand.display()))?;
            *boot_backup_dir = Some(cand.clone());
            cand
        }
    };

    let backup_dest = backup_dir.join(dest_rel);
    write_verified_file(&backup_dest, &existing, &existing_sha)?;
    Ok(())
}

fn is_pico_support_file_rel(rel: &str) -> bool {
    matches!(
        rel,
        "_pico/aplist.bin" | "_pico/patchlist.bin" | "_pico/savelist.bin"
    )
}

#[derive(Default)]
struct PendingPicoPair {
    pack_id: Option<String>,
    bytes_9: Option<Vec<u8>>,
    bytes_7: Option<Vec<u8>>,
    support_files: Vec<(String, Vec<u8>)>,
    pair_committed: bool,
}

impl PendingPicoPair {
    fn write_support_files(
        card_path: &Path,
        support_files: Vec<(String, Vec<u8>)>,
    ) -> Result<(), String> {
        let mut prev_support: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
        for (rel, _) in &support_files {
            let abs = resolve_confined_card_path(card_path, rel)?;
            let prev = match fs::symlink_metadata(&abs) {
                Ok(meta) if !meta.file_type().is_symlink() && meta.is_file() => Some(
                    fs::read(&abs)
                        .map_err(|e| format!("Failed reading existing {}: {e}", abs.display()))?,
                ),
                Ok(_) => {
                    return Err(format!(
                        "Existing Pico support path {} is not a regular file.",
                        abs.display()
                    ));
                }
                Err(e) if e.kind() == ErrorKind::NotFound => None,
                Err(e) => return Err(format!("Failed inspecting {}: {e}", abs.display())),
            };
            prev_support.push((abs, prev));
        }

        for (rel, bytes) in support_files {
            let abs = resolve_confined_card_path(card_path, &rel)?;
            let expected = sha256_hex(&bytes);
            if let Err(err) = write_verified_file(&abs, &bytes, &expected) {
                for (prev_abs, prev_opt) in prev_support {
                    if let Some(old) = prev_opt {
                        let old_sha = sha256_hex(&old);
                        let _ = write_verified_file(&prev_abs, &old, &old_sha);
                    } else {
                        let _ = fs::remove_file(&prev_abs);
                    }
                }
                return Err(err);
            }
        }
        Ok(())
    }

    fn maybe_stage_and_commit(
        &mut self,
        card_path: &Path,
        dest_rel: &str,
        pack_id: &str,
        bytes: Vec<u8>,
    ) -> Result<bool, String> {
        if dest_rel == "_pico/picoLoader9.bin" {
            self.pack_id = Some(pack_id.to_string());
            self.bytes_9 = Some(bytes);
        } else if dest_rel == "_pico/picoLoader7.bin" {
            self.pack_id = Some(pack_id.to_string());
            self.bytes_7 = Some(bytes);
        } else if is_pico_support_file_rel(dest_rel) {
            if let Some(existing) = self.support_files.iter_mut().find(|(r, _)| r == dest_rel) {
                existing.1 = bytes;
            } else {
                self.support_files.push((dest_rel.to_string(), bytes));
            }
            if self.pair_committed {
                let pending = std::mem::take(&mut self.support_files);
                Self::write_support_files(card_path, pending)?;
            }
            return Ok(true);
        } else {
            return Ok(false);
        }

        if self.bytes_9.is_some() && self.bytes_7.is_some() {
            let b9 = self.bytes_9.take().unwrap();
            let b7 = self.bytes_7.take().unwrap();
            let id = self.pack_id.take().unwrap_or_else(|| "pico_loader".into());
            install_pico_loader_binaries_tx_inner(card_path, &id, &b9, &b7)?;
            self.pair_committed = true;
            let pending = std::mem::take(&mut self.support_files);
            if !pending.is_empty() {
                Self::write_support_files(card_path, pending)?;
            }
        }
        Ok(true)
    }

    fn flush_remaining(&mut self, card_path: &Path) -> Result<(), String> {
        match (self.bytes_9.take(), self.bytes_7.take()) {
            (None, None) => {
                let pending = std::mem::take(&mut self.support_files);
                if !pending.is_empty() {
                    Self::write_support_files(card_path, pending)?;
                }
                Ok(())
            }
            (Some(b9), Some(b7)) => {
                let id = self.pack_id.take().unwrap_or_else(|| "pico_loader".into());
                install_pico_loader_binaries_tx_inner(card_path, &id, &b9, &b7)?;
                self.pair_committed = true;
                let pending = std::mem::take(&mut self.support_files);
                if !pending.is_empty() {
                    Self::write_support_files(card_path, pending)?;
                }
                Ok(())
            }
            (Some(_), None) => Err(
                "Incomplete Pico-Loader update: picoLoader9.bin staged without picoLoader7.bin."
                    .into(),
            ),
            (None, Some(_)) => Err(
                "Incomplete Pico-Loader update: picoLoader7.bin staged without picoLoader9.bin."
                    .into(),
            ),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct RollbackInventoryEntry {
    rel_path: String,
    is_dir: bool,
    size_bytes: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RollbackInventoryDoc {
    schema_version: u32,
    target_rel: String,
    entries: Vec<RollbackInventoryEntry>,
}

fn walk_delete_tree_checked(
    src_root: &Path,
    delete_root_rel: &str,
    rel_prefix: &str,
    out: &mut Vec<RollbackInventoryEntry>,
) -> Result<(), String> {
    if rel_prefix.split('/').count() > MAX_TREE_DEPTH {
        return Err("Refusing to delete an excessively deep folder tree.".into());
    }
    let entries = fs::read_dir(src_root)
        .map_err(|e| format!("Failed reading delete candidate {}: {e}", src_root.display()))?;
    for entry_res in entries {
        if out.len() >= MAX_TREE_ENTRIES {
            return Err("Refusing to delete an excessively large folder tree.".into());
        }
        let entry = entry_res.map_err(|e| {
            format!(
                "Failed iterating delete candidate {}: {e}",
                src_root.display()
            )
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let desc_rel = format!("{rel_prefix}/{name}");
        let suffix_rel = desc_rel
            .strip_prefix(&format!("{delete_root_rel}/"))
            .unwrap_or(&desc_rel);
        validate_safe_delete_descendant_rel(suffix_rel).map_err(|e| e.message)?;
        if desc_rel.to_ascii_lowercase().starts_with("_pico/") {
            validate_safe_delete_descendant_rel(&desc_rel).map_err(|e| e.message)?;
        }

        let p = entry.path();
        let meta = fs::symlink_metadata(&p)
            .map_err(|e| format!("Failed inspecting delete candidate {}: {e}", p.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "Refusing to delete tree containing symlink: /{desc_rel}"
            ));
        }
        if meta.is_dir() {
            out.push(RollbackInventoryEntry {
                rel_path: desc_rel.clone(),
                is_dir: true,
                size_bytes: 0,
                sha256: String::new(),
            });
            walk_delete_tree_checked(&p, delete_root_rel, &desc_rel, out)?;
        } else if meta.is_file() {
            out.push(RollbackInventoryEntry {
                rel_path: desc_rel,
                is_dir: false,
                size_bytes: meta.len(),
                sha256: String::new(),
            });
        } else {
            return Err(format!(
                "Refusing to delete unsupported non-regular entry: /{desc_rel}"
            ));
        }
    }
    Ok(())
}

fn preflight_delete_tree(
    target: &Path,
    rel_path: &str,
) -> Result<Vec<RollbackInventoryEntry>, String> {
    let meta = match fs::symlink_metadata(target) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Failed inspecting /{rel_path}: {e}")),
        Ok(m) => m,
    };
    if meta.file_type().is_symlink() {
        return Err(format!("Refusing to delete symlink /{rel_path}"));
    }
    let mut entries = Vec::new();
    if meta.is_dir() {
        walk_delete_tree_checked(target, rel_path, rel_path, &mut entries)?;
    } else if meta.is_file() {
        validate_safe_delete_descendant_rel(rel_path).map_err(|e| e.message)?;
        entries.push(RollbackInventoryEntry {
            rel_path: rel_path.to_string(),
            is_dir: false,
            size_bytes: meta.len(),
            sha256: String::new(),
        });
    } else {
        return Err(format!("Refusing to delete non-regular target /{rel_path}"));
    }
    Ok(entries)
}

fn verify_rollback_backup_tree(
    backup_root: &Path,
    rel_prefix: &str,
    expected_entries: &[RollbackInventoryEntry],
) -> Result<(), String> {
    let mut expected_map: BTreeMap<String, &RollbackInventoryEntry> = BTreeMap::new();
    for entry in expected_entries {
        expected_map.insert(entry.rel_path.clone(), entry);
    }

    let mut observed: BTreeSet<String> = BTreeSet::new();
    let mut buf = vec![0u8; 64 * 1024];

    fn check_dir(
        dir: &Path,
        prefix: &str,
        expected_map: &BTreeMap<String, &RollbackInventoryEntry>,
        observed: &mut BTreeSet<String>,
        buf: &mut [u8],
    ) -> Result<(), String> {
        let entries = fs::read_dir(dir)
            .map_err(|e| format!("Failed reading rollback backup {}: {e}", dir.display()))?;
        for entry_res in entries {
            let entry = entry_res.map_err(|e| {
                format!("Failed iterating rollback backup {}: {e}", dir.display())
            })?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let desc_rel = format!("{prefix}/{name}");
            let p = entry.path();
            let meta = fs::symlink_metadata(&p)
                .map_err(|e| format!("Failed inspecting rollback backup {}: {e}", p.display()))?;
            if meta.file_type().is_symlink() {
                return Err(format!("Unexpected symlink in rollback backup: {desc_rel}"));
            }
            let exp = expected_map.get(&desc_rel).ok_or_else(|| {
                format!("Unexpected extra entry in rollback backup: {desc_rel}")
            })?;
            observed.insert(desc_rel.clone());
            if meta.is_dir() {
                if !exp.is_dir {
                    return Err(format!("Expected file in rollback backup at {desc_rel}, found dir"));
                }
                check_dir(&p, &desc_rel, expected_map, observed, buf)?;
            } else if meta.is_file() {
                if exp.is_dir {
                    return Err(format!("Expected dir in rollback backup at {desc_rel}, found file"));
                }
                let (actual_len, actual_sha) = stream_file_sha256_and_len(&p, buf)
                    .map_err(|e| format!("Failed verifying rollback backup {desc_rel}: {e}"))?;
                if actual_len != exp.size_bytes || actual_sha != exp.sha256 {
                    return Err(format!(
                        "Rollback backup verification mismatch for {desc_rel} (size {actual_len} vs {}, sha {actual_sha} vs {})",
                        exp.size_bytes, exp.sha256
                    ));
                }
            }
        }
        Ok(())
    }

    let target_meta = fs::symlink_metadata(backup_root)
        .map_err(|e| format!("Failed inspecting rollback backup {}: {e}", backup_root.display()))?;
    if target_meta.is_dir() {
        check_dir(backup_root, rel_prefix, &expected_map, &mut observed, &mut buf)?;
    } else if target_meta.is_file() {
        let exp = expected_map.get(rel_prefix).ok_or_else(|| {
            format!("Rollback inventory missing single file entry {rel_prefix}")
        })?;
        let (actual_len, actual_sha) = stream_file_sha256_and_len(backup_root, &mut buf)
            .map_err(|e| format!("Failed verifying rollback backup {rel_prefix}: {e}"))?;
        if actual_len != exp.size_bytes || actual_sha != exp.sha256 {
            return Err(format!(
                "Rollback backup verification mismatch for {rel_prefix}"
            ));
        }
        observed.insert(rel_prefix.to_string());
    }

    if observed.len() != expected_map.len() {
        return Err(format!(
            "Rollback backup missing entries ({} verified vs {} expected)",
            observed.len(),
            expected_map.len()
        ));
    }
    Ok(())
}

fn backup_delete_target_with_inventory(
    target: &Path,
    rel_path: &str,
    backup_target: &Path,
    inventory_path: &Path,
) -> Result<usize, String> {
    let mut entries = preflight_delete_tree(target, rel_path)?;
    let target_meta = fs::symlink_metadata(target)
        .map_err(|e| format!("Failed inspecting /{rel_path}: {e}"))?;

    let mut buf = vec![0u8; 64 * 1024];
    if target_meta.is_dir() {
        fs::create_dir_all(backup_target).map_err(|e| {
            format!(
                "Failed creating rollback dir {}: {e}",
                backup_target.display()
            )
        })?;
        for entry in &mut entries {
            let suffix = entry
                .rel_path
                .strip_prefix(&format!("{rel_path}/"))
                .ok_or_else(|| format!("Invalid descendant path {}", entry.rel_path))?;
            let src_abs = target.join(suffix);
            let dst_abs = backup_target.join(suffix);
            if entry.is_dir {
                fs::create_dir_all(&dst_abs).map_err(|e| {
                    format!(
                        "Failed creating rollback subdir {}: {e}",
                        dst_abs.display()
                    )
                })?;
            } else {
                let (src_len, src_sha) = stream_file_sha256_and_len(&src_abs, &mut buf)
                    .map_err(|e| format!("Failed hashing source {}: {e}", entry.rel_path))?;
                entry.size_bytes = src_len;
                entry.sha256 = src_sha.clone();
                let bytes = fs::read(&src_abs)
                    .map_err(|e| format!("Failed reading source {}: {e}", entry.rel_path))?;
                write_verified_file(&dst_abs, &bytes, &src_sha)?;
            }
        }
    } else {
        if let Some(parent) = backup_target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating rollback dir: {e}"))?;
        }
        let (src_len, src_sha) = stream_file_sha256_and_len(target, &mut buf)
            .map_err(|e| format!("Failed hashing source /{rel_path}: {e}"))?;
        if let Some(first) = entries.first_mut() {
            first.size_bytes = src_len;
            first.sha256 = src_sha.clone();
        }
        let bytes = fs::read(target)
            .map_err(|e| format!("Failed reading source /{rel_path}: {e}"))?;
        write_verified_file(backup_target, &bytes, &src_sha)?;
    }

    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    verify_rollback_backup_tree(backup_target, rel_path, &entries)?;

    let doc = RollbackInventoryDoc {
        schema_version: 1,
        target_rel: rel_path.to_string(),
        entries: entries.clone(),
    };
    let doc_bytes = serde_json::to_vec_pretty(&doc)
        .map_err(|e| format!("Failed serializing rollback inventory: {e}"))?;
    write_validated_atomic(inventory_path, &doc_bytes, validate_json_object)?;
    let read_back_raw = fs::read_to_string(inventory_path)
        .map_err(|e| format!("Failed verifying rollback inventory: {e}"))?;
    let read_back: RollbackInventoryDoc = serde_json::from_str(&read_back_raw)
        .map_err(|e| format!("Corrupt rollback inventory after write: {e}"))?;
    if read_back.target_rel != rel_path || read_back.entries != entries {
        return Err("Rollback inventory readback verification mismatch.".into());
    }

    Ok(entries.iter().filter(|e| !e.is_dir).count())
}

#[derive(Debug, Clone, Copy)]
pub struct ExecuteConfirmation {
    pub confirm_writes: bool,
    pub confirm_deletes: bool,
}

/// Executes a reviewed `MigrationPlan` against `card_path` with explicit confirmation flags,
/// rollback backup for deletions, and SHA-256 read-back verification for every file written.
pub fn execute_plan<F>(
    card_path: &Path,
    plan: &MigrationPlan,
    artifacts: &BTreeMap<String, ResolvedArtifact>,
    cache_dir: &Path,
    journal_root: &Path,
    confirmation: ExecuteConfirmation,
    mut on_progress: F,
) -> Result<ExecutionReport, String>
where
    F: FnMut(ProgressEvent),
{
    validate_plan_id(&plan.plan_id).map_err(|e| e.message)?;

    let actual_has_deletions = plan
        .operations
        .iter()
        .any(|op| matches!(op, PlanOp::DeleteRelPath { .. }));
    if plan.has_deletions != actual_has_deletions {
        return Err(
            "Execution refused: plan has_deletions summary contradicts planned operations.".into(),
        );
    }

    if !confirmation.confirm_writes {
        return Err("Execution refused: explicit write confirmation is required.".into());
    }
    if actual_has_deletions && !confirmation.confirm_deletes {
        return Err(
            "Execution refused: this plan includes deletions and requires delete confirmation."
                .into(),
        );
    }
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    crate::volumes::check_plan_root(card_path, plan)?;
    let canon_card = fs::canonicalize(card_path)
        .map_err(|e| format!("Failed resolving card path {}: {e}", card_path.display()))?;

    // Pre-validate every path and physical containment in the plan before performing any disk write or delete.
    for op in &plan.operations {
        match op {
            PlanOp::Mkdir { rel_path } => {
                validate_rel_path(rel_path).map_err(|e| e.message)?;
                resolve_confined_card_path(&canon_card, rel_path)?;
            }
            PlanOp::StageArtifact { dest_rel, .. } => {
                validate_rel_path(dest_rel).map_err(|e| e.message)?;
                resolve_confined_card_path(&canon_card, dest_rel)?;
            }
            PlanOp::ExtractArchiveEntry {
                archive_path,
                dest_rel,
                ..
            } => {
                validate_rel_path(archive_path).map_err(|e| e.message)?;
                validate_rel_path(dest_rel).map_err(|e| e.message)?;
                resolve_confined_card_path(&canon_card, dest_rel)?;
            }
            PlanOp::ExtractArchiveDir {
                archive_prefix,
                dest_rel,
                ..
            } => {
                validate_rel_path(archive_prefix).map_err(|e| e.message)?;
                validate_rel_path(dest_rel).map_err(|e| e.message)?;
                resolve_confined_card_path(&canon_card, dest_rel)?;
            }
            PlanOp::ExtractArchiveRoot { .. } => {}
            PlanOp::CopyRelPath {
                from_rel, to_rel, ..
            } => {
                validate_rel_path(from_rel).map_err(|e| e.message)?;
                validate_rel_path(to_rel).map_err(|e| e.message)?;
                resolve_confined_card_path(&canon_card, from_rel)?;
                resolve_confined_card_path(&canon_card, to_rel)?;
            }
            PlanOp::DeleteRelPath { rel_path, .. } => {
                validate_safe_delete_path(rel_path).map_err(|e| e.message)?;
                let target = resolve_confined_card_path(&canon_card, rel_path)?;
                let _ = preflight_delete_tree(&target, rel_path)?;
            }
        }
    }

    let started_unix = unix_timestamp();
    let plan_journal_dir = journal_root.join(format!("{}-{started_unix}", plan.plan_id));
    fs::create_dir_all(&plan_journal_dir)
        .map_err(|e| format!("Failed creating journal dir: {e}"))?;

    let rollback_intent_path = plan_journal_dir.join("rollback_intent.json");
    let rollback_intent_bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "plan_id": plan.plan_id,
        "phase": plan.phase,
        "card_path": canon_card.display().to_string(),
        "started_unix": started_unix,
        "status": "in_progress",
        "has_deletions": actual_has_deletions,
        "operations": plan.operations,
    }))
    .map_err(|e| format!("Failed serializing rollback intent: {e}"))?;
    write_validated_atomic(
        &rollback_intent_path,
        &rollback_intent_bytes,
        validate_json_object,
    )
    .map_err(|e| format!("Failed persisting rollback intent: {e}"))?;

    let mut records = Vec::new();
    let mut warnings = Vec::new();
    let mut touched_dirs = HashSet::new();
    touched_dirs.insert(canon_card.clone());
    let mut pending_pico = PendingPicoPair::default();
    let mut boot_backup_dir: Option<PathBuf> = None;

    let total = plan.operations.len() as u64;

    for (idx, op) in plan.operations.iter().enumerate() {
        match op {
            PlanOp::Mkdir { rel_path } => {
                let dest = resolve_confined_card_path(&canon_card, rel_path)?;
                fs::create_dir_all(&dest)
                    .map_err(|e| format!("Failed creating directory {rel_path}: {e}"))?;
                touched_dirs.insert(dest);
                records.push(ExecutedOpRecord {
                    label: format!("Create folder /{rel_path}"),
                    status: OpStatus::Verified,
                    dest_rel: rel_path.clone(),
                    verified_sha256: None,
                    detail: "Directory ready".into(),
                });
            }
            PlanOp::StageArtifact {
                artifact_id,
                dest_rel,
                expected_sha256,
                description,
                ..
            } => {
                let art = artifacts
                    .get(artifact_id)
                    .ok_or_else(|| format!("Missing artifact metadata for '{artifact_id}'"))?;
                let bytes = read_and_verify_cached_artifact(cache_dir, art)?;
                let src_sha = sha256_hex(&bytes);
                if &src_sha != expected_sha256 {
                    return Err(format!(
                        "Cached artifact '{}' failed SHA-256 check before writing.",
                        art.filename
                    ));
                }
                let dest = resolve_confined_card_path(&canon_card, dest_rel)?;
                if plan.phase.is_uf2_phase()
                    || (dest_rel.to_ascii_lowercase().ends_with(".uf2")
                        && canon_card.join("INFO_UF2.TXT").is_file())
                {
                    if bytes.len() < 512 || &bytes[0..4] != b"UF2\n" {
                        return Err(format!(
                            "Artifact '{}' does not have a valid UF2 header.",
                            art.filename
                        ));
                    }
                    // RPI-RP2 virtual USB drives auto-eject the moment the final UF2 block is
                    // written, so write directly without rename/read-back or AppleDouble sweeps.
                    let write_res = fs::write(&dest, &bytes);
                    let detail = match write_res {
                        Ok(()) => format!(
                            "Flashed UF2 directly to RPI-RP2 ({} bytes; device auto-reboots)",
                            bytes.len()
                        ),
                        Err(e) if !canon_card.exists() => format!(
                            "Flashed UF2 to RPI-RP2 and device auto-ejected ({} bytes; {e})",
                            bytes.len()
                        ),
                        Err(e) => {
                            return Err(format!("Failed writing UF2 to {}: {e}", dest.display()));
                        }
                    };
                    records.push(ExecutedOpRecord {
                        label: description.clone(),
                        status: OpStatus::Verified,
                        dest_rel: dest_rel.clone(),
                        verified_sha256: Some(src_sha),
                        detail,
                    });
                } else if pending_pico.maybe_stage_and_commit(
                    &canon_card,
                    dest_rel,
                    &art.id,
                    bytes.clone(),
                )? {
                    records.push(ExecutedOpRecord {
                        label: description.clone(),
                        status: OpStatus::Verified,
                        dest_rel: dest_rel.clone(),
                        verified_sha256: Some(src_sha),
                        detail: format!("Staged via v2 Pico-Loader tx ({} bytes)", bytes.len()),
                    });
                } else {
                    if let Some(p) = dest.parent() {
                        touched_dirs.insert(p.to_path_buf());
                    }
                    version_existing_boot_file_if_needed(
                        &canon_card,
                        dest_rel,
                        &bytes,
                        &mut boot_backup_dir,
                    )?;
                    let verified = write_verified_file(&dest, &bytes, &src_sha)?;
                    records.push(ExecutedOpRecord {
                        label: description.clone(),
                        status: OpStatus::Verified,
                        dest_rel: dest_rel.clone(),
                        verified_sha256: Some(verified),
                        detail: format!("Written & verified ({} bytes)", bytes.len()),
                    });
                }
            }
            PlanOp::ExtractArchiveEntry {
                artifact_id,
                archive_path,
                dest_rel,
                description,
            } => {
                let art = artifacts
                    .get(artifact_id)
                    .ok_or_else(|| format!("Missing artifact metadata for '{artifact_id}'"))?;
                let zip_bytes = read_and_verify_cached_artifact(cache_dir, art)?;
                let mut archive = open_zip(Cursor::new(&zip_bytes))
                    .map_err(|e| format!("Invalid zip archive {}: {e}", art.filename))?;

                let mut entry_bytes = None;
                for i in 0..archive.len() {
                    let mut entry = archive
                        .by_index(i)
                        .map_err(|e| format!("Zip entry read error: {e}"))?;
                    let Some(enclosed) = entry.enclosed_name() else {
                        continue;
                    };
                    if enclosed == Path::new(archive_path) {
                        let buf = read_member(&mut entry)?;
                        entry_bytes = Some(buf);
                        break;
                    }
                }
                let bytes = entry_bytes.ok_or_else(|| {
                    format!(
                        "Archive '{}' did not contain expected entry '{archive_path}'",
                        art.filename
                    )
                })?;
                let expected = sha256_hex(&bytes);
                let byte_len = bytes.len();
                let dest = resolve_confined_card_path(&canon_card, dest_rel)?;
                if pending_pico.maybe_stage_and_commit(&canon_card, dest_rel, &art.id, bytes.clone())? {
                    records.push(ExecutedOpRecord {
                        label: description.clone(),
                        status: OpStatus::Verified,
                        dest_rel: dest_rel.clone(),
                        verified_sha256: Some(expected),
                        detail: format!("Extracted & staged via v2 Pico-Loader tx ({byte_len} bytes)"),
                    });
                } else {
                    if let Some(p) = dest.parent() {
                        touched_dirs.insert(p.to_path_buf());
                    }
                    version_existing_boot_file_if_needed(
                        &canon_card,
                        dest_rel,
                        &bytes,
                        &mut boot_backup_dir,
                    )?;
                    let verified = write_verified_file(&dest, &bytes, &expected)?;
                    records.push(ExecutedOpRecord {
                        label: description.clone(),
                        status: OpStatus::Verified,
                        dest_rel: dest_rel.clone(),
                        verified_sha256: Some(verified),
                        detail: format!("Extracted & verified ({byte_len} bytes)"),
                    });
                }
            }
            PlanOp::ExtractArchiveDir {
                artifact_id,
                archive_prefix,
                dest_rel,
                description,
            } => {
                let art = artifacts
                    .get(artifact_id)
                    .ok_or_else(|| format!("Missing artifact metadata for '{artifact_id}'"))?;
                let zip_bytes = read_and_verify_cached_artifact(cache_dir, art)?;
                let mut archive = open_zip(Cursor::new(&zip_bytes))
                    .map_err(|e| format!("Invalid zip archive {}: {e}", art.filename))?;

                let mut count = 0usize;
                for i in 0..archive.len() {
                    let mut entry = archive
                        .by_index(i)
                        .map_err(|e| format!("Zip entry read error: {e}"))?;
                    let Some(enclosed) = entry.enclosed_name() else {
                        continue;
                    };
                    let Ok(sub_rel) = enclosed.strip_prefix(archive_prefix) else {
                        continue;
                    };
                    if sub_rel.as_os_str().is_empty() {
                        continue;
                    }
                    let target_rel = Path::new(dest_rel).join(sub_rel);
                    let target_rel_str = target_rel.to_string_lossy().replace('\\', "/");
                    let target_path = resolve_confined_card_path(&canon_card, &target_rel_str)?;
                    if entry.is_dir() {
                        fs::create_dir_all(&target_path).map_err(|e| {
                            format!("Failed creating dir {}: {e}", target_path.display())
                        })?;
                        touched_dirs.insert(target_path);
                    } else {
                        let buf = read_member(&mut entry)?;
                        if pending_pico.maybe_stage_and_commit(
                            &canon_card,
                            &target_rel_str,
                            &art.id,
                            buf.clone(),
                        )? {
                            count += 1;
                            continue;
                        }
                        let expected = sha256_hex(&buf);
                        if let Some(p) = target_path.parent() {
                            touched_dirs.insert(p.to_path_buf());
                        }
                        version_existing_boot_file_if_needed(
                            &canon_card,
                            &target_rel_str,
                            &buf,
                            &mut boot_backup_dir,
                        )?;
                        write_verified_file(&target_path, &buf, &expected)?;
                        count += 1;
                    }
                }
                if count == 0 {
                    warnings.push(format!(
                        "No files found under '{archive_prefix}/' inside '{}'",
                        art.filename
                    ));
                }
                records.push(ExecutedOpRecord {
                    label: description.clone(),
                    status: if count > 0 {
                        OpStatus::Verified
                    } else {
                        OpStatus::Skipped
                    },
                    dest_rel: dest_rel.clone(),
                    verified_sha256: None,
                    detail: format!("Extracted & verified {count} files"),
                });
            }
            PlanOp::ExtractArchiveRoot {
                artifact_id,
                description,
            } => {
                let art = artifacts
                    .get(artifact_id)
                    .ok_or_else(|| format!("Missing artifact metadata for '{artifact_id}'"))?;
                let zip_bytes = read_and_verify_cached_artifact(cache_dir, art)?;
                let mut archive = open_zip(Cursor::new(&zip_bytes))
                    .map_err(|e| format!("Invalid zip archive {}: {e}", art.filename))?;

                let mut count = 0usize;
                for i in 0..archive.len() {
                    let mut entry = archive
                        .by_index(i)
                        .map_err(|e| format!("Zip entry read error: {e}"))?;
                    let Some(enclosed) = entry.enclosed_name() else {
                        continue;
                    };
                    let rel_str = enclosed.to_string_lossy().replace('\\', "/");
                    let trimmed = rel_str.trim_matches('/');
                    if trimmed.is_empty()
                        || trimmed.starts_with("__MACOSX/")
                        || trimmed == "__MACOSX"
                        || trimmed
                            .rsplit('/')
                            .next()
                            .is_some_and(|name| name == ".DS_Store" || name.starts_with("._"))
                    {
                        continue;
                    }
                    let target_path = resolve_confined_card_path(&canon_card, trimmed)?;
                    if entry.is_dir() {
                        fs::create_dir_all(&target_path).map_err(|e| {
                            format!("Failed creating dir {}: {e}", target_path.display())
                        })?;
                        touched_dirs.insert(target_path);
                    } else {
                        let buf = read_member(&mut entry)?;
                        if pending_pico.maybe_stage_and_commit(
                            &canon_card,
                            trimmed,
                            &art.id,
                            buf.clone(),
                        )? {
                            count += 1;
                            continue;
                        }
                        let expected = sha256_hex(&buf);
                        if let Some(p) = target_path.parent() {
                            touched_dirs.insert(p.to_path_buf());
                        }
                        version_existing_boot_file_if_needed(
                            &canon_card,
                            trimmed,
                            &buf,
                            &mut boot_backup_dir,
                        )?;
                        write_verified_file(&target_path, &buf, &expected)?;
                        count += 1;
                    }
                }
                records.push(ExecutedOpRecord {
                    label: description.clone(),
                    status: if count > 0 {
                        OpStatus::Verified
                    } else {
                        OpStatus::Skipped
                    },
                    dest_rel: "/".into(),
                    verified_sha256: None,
                    detail: format!("Extracted & verified {count} files"),
                });
            }
            PlanOp::CopyRelPath {
                from_rel,
                to_rel,
                description,
            } => {
                let src = resolve_confined_card_path(&canon_card, from_rel)?;
                let dest = resolve_confined_card_path(&canon_card, to_rel)?;
                if !src.is_file() {
                    records.push(ExecutedOpRecord {
                        label: description.clone(),
                        status: OpStatus::Skipped,
                        dest_rel: to_rel.clone(),
                        verified_sha256: None,
                        detail: format!("Source /{from_rel} not present on card"),
                    });
                } else {
                    let bytes =
                        fs::read(&src).map_err(|e| format!("Failed reading /{from_rel}: {e}"))?;
                    let expected = sha256_hex(&bytes);
                    if let Some(p) = dest.parent() {
                        touched_dirs.insert(p.to_path_buf());
                    }
                    let verified = write_verified_file(&dest, &bytes, &expected)?;
                    records.push(ExecutedOpRecord {
                        label: description.clone(),
                        status: OpStatus::Verified,
                        dest_rel: to_rel.clone(),
                        verified_sha256: Some(verified),
                        detail: format!("Copied & verified ({} bytes)", bytes.len()),
                    });
                }
            }
            PlanOp::DeleteRelPath {
                rel_path, reason, ..
            } => {
                let target = resolve_confined_card_path(&canon_card, rel_path)?;
                match fs::symlink_metadata(&target) {
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        records.push(ExecutedOpRecord {
                            label: format!("Remove /{rel_path}"),
                            status: OpStatus::Skipped,
                            dest_rel: rel_path.clone(),
                            verified_sha256: None,
                            detail: "Already absent".into(),
                        });
                    }
                    Err(e) => {
                        return Err(format!("Failed inspecting /{rel_path}: {e}"));
                    }
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return Err(format!("Refusing to delete symlink /{rel_path}"));
                        }
                        let backup_target = plan_journal_dir.join("deleted").join(rel_path);
                        let inventory_path =
                            plan_journal_dir.join(format!("rollback_inventory_{idx}.json"));
                        let backed_up_files = backup_delete_target_with_inventory(
                            &target,
                            rel_path,
                            &backup_target,
                            &inventory_path,
                        )?;
                        if meta.is_dir() {
                            fs::remove_dir_all(&target)
                                .map_err(|e| format!("Failed removing dir {rel_path}: {e}"))?;
                        } else {
                            fs::remove_file(&target)
                                .map_err(|e| format!("Failed removing file {rel_path}: {e}"))?;
                        }
                        records.push(ExecutedOpRecord {
                            label: format!("Remove /{rel_path}"),
                            status: OpStatus::Deleted,
                            dest_rel: rel_path.clone(),
                            verified_sha256: None,
                            detail: format!(
                                "{reason} ({backed_up_files} files verified in rollback inventory)"
                            ),
                        });
                    }
                }
            }
        }

        on_progress(ProgressEvent {
            kind: "execute".into(),
            current: (idx + 1) as u64,
            total,
            label: records.last().map(|r| r.label.clone()).unwrap_or_default(),
            bytes_done: 0,
            bytes_total: 0,
            file_bytes_done: 0,
            file_bytes_total: 0,
            speed_bytes_per_sec: 0,
            eta_seconds: None,
        });
    }

    pending_pico.flush_remaining(&canon_card)?;

    if !plan.phase.is_uf2_phase() {
        for dir in touched_dirs {
            sweep_appledouble(&dir)?;
        }
    }

    let journal_path = plan_journal_dir.join("journal.json");
    let journal_bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "plan_id": plan.plan_id,
        "phase": plan.phase,
        "card_path": canon_card.display().to_string(),
        "executed_unix": unix_timestamp(),
        "records": records,
        "warnings": warnings,
    }))
    .map_err(|e| format!("Failed serializing journal: {e}"))?;
    write_validated_atomic(&journal_path, &journal_bytes, validate_json_object)
        .map_err(|e| format!("Failed writing journal: {e}"))?;

    Ok(ExecutionReport {
        plan_id: plan.plan_id.clone(),
        card_path: canon_card.display().to_string(),
        journal_path: journal_path.display().to_string(),
        records,
        warnings,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSaveReport {
    pub rel_path: String,
    pub verified_sha256: String,
    pub backup_path: String,
    pub size_bytes: u64,
}

/// Safely saves an edited config/text file on the card after validating its path, creating a
/// rollback backup in `journal_root`, and verifying the write with SHA-256 read-back.
pub fn save_config_file(
    card_path: &Path,
    rel_path: &str,
    content: &str,
    journal_root: &Path,
) -> Result<ConfigSaveReport, String> {
    if !card_path.is_dir() {
        return Err(format!("Card path does not exist: {}", card_path.display()));
    }
    validate_editable_config_path(rel_path).map_err(|e| e.message)?;
    let bytes = content.as_bytes();
    if bytes.len() > 256 * 1024 {
        return Err("Config file exceeds the 256 KiB safety limit.".into());
    }

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let dest = resolve_confined_card_path(card_path, rel_path)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating config parent dir: {e}"))?;
    }

    let sanitized_name: String = rel_path
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let backup_dir = journal_root.join("config-backups");
    fs::create_dir_all(&backup_dir)
        .map_err(|e| format!("Failed creating config backup dir: {e}"))?;
    let backup_path = backup_dir.join(format!("{}-{sanitized_name}", unix_timestamp()));
    if dest.is_file() {
        fs::copy(&dest, &backup_path)
            .map_err(|e| format!("Failed backing up existing {rel_path}: {e}"))?;
    }

    let expected = sha256_hex(bytes);
    let verified = write_verified_file(&dest, bytes, &expected)?;
    if let Some(parent) = dest.parent() {
        sweep_appledouble(parent)?;
    }

    Ok(ConfigSaveReport {
        rel_path: rel_path.into(),
        verified_sha256: verified,
        backup_path: backup_path.display().to_string(),
        size_bytes: bytes.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_lens_core::{
        BootWithoutSdResult, ConsoleCheckInput, MigrationPhaseId, build_migration_plan,
        inspect_card,
    };
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    // Hand-built plan fixtures use the same root binding as the desktop.
    fn reviewed_fixture(card:&Path,mut plan:MigrationPlan)->MigrationPlan {
        use aura_lens_core::inspect::{root_token,detect_card_target,DeviceTarget};
        if detect_card_target(card)==DeviceTarget::Unknown {
            fs::create_dir_all(card.join("__aio")).unwrap();
        }
        plan.reviewed_root=Some((card.display().to_string(),root_token(card).unwrap(),detect_card_target(card)));
        let payload=serde_json::to_vec(&(&plan.reviewed_root,&plan.phase,&plan.operations)).unwrap();
        plan.plan_id=sha256_hex(&payload)[..16].to_string();
        plan
    }

    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for (name, data) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }


    #[test]
    fn plan_rejects_replaced_root_and_missing_identity() {
        let temp=tempdir().unwrap();
        let root=temp.path().join("card");
        fs::create_dir_all(root.join("__aio")).unwrap();
        let fixture=MigrationPlan {
            reviewed_root:None,plan_id:"fixture".into(),phase:aura_lens_core::MigrationPhaseId::FlashcartAkaio,
            title:String::new(),summary:String::new(),guide_url:String::new(),operations:vec![],
            has_deletions:false,safety_notices:vec![],console_steps:vec![],notes:vec![]
        };
        assert!(crate::volumes::check_plan_root(&root,&fixture).is_err());
        let plan=reviewed_fixture(&root,fixture);
        crate::volumes::check_plan_root(&root,&plan).unwrap();
        fs::rename(&root,temp.path().join("old")).unwrap();
        fs::create_dir_all(root.join("__aio")).unwrap();
        assert!(crate::volumes::check_plan_root(&root,&plan).is_err());
    }

    #[test]
    fn tree_scan_fails_closed_for_excessive_depth_and_entry_count() {
        let card = tempdir().unwrap();
        fs::create_dir_all(card.path().join("sub/".repeat(MAX_TREE_DEPTH+1))).unwrap();
        let mut limit = MAX_TREE_ENTRIES;
        let mut output = Vec::new();
        assert!(collect_files(card.path(),card.path(),&mut output,&mut limit,0).unwrap_err().contains("depth"));
        limit = 0;
        assert!(collect_files(card.path(),card.path(),&mut output,&mut limit,0).unwrap_err().contains("entry"));
    }

    #[test]
    fn advisory_lock_covers_other_processes() {
        let key = "LENS_CHILD_TEST_CARD";
        if let Some(card) = std::env::var_os(key) {
            assert!(VolumeWriteGuard::acquire(Path::new(&card)).is_err());
            return;
        }
        let card = tempdir().unwrap();
        let guard = VolumeWriteGuard::acquire(card.path()).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","executor::tests::advisory_lock_covers_other_processes"])
            .env(key, card.path()).status().unwrap();
        assert!(status.success());
        drop(guard);
        assert!(VolumeWriteGuard::acquire(card.path()).is_ok());
    }

    #[test]
    fn backup_refuses_destination_inside_card() {
        let card = tempdir().unwrap();
        fs::create_dir_all(card.path().join("sub")).unwrap();
        let err = backup_card(
            card.path(),
            &card.path().join("sub"),
            BackupMode::Full,
            |_| {},
        )
        .unwrap_err();
        assert!(err.contains("inside the SD card"));
    }

    #[test]
    fn execute_plan_stages_verifies_and_journals_menuhax_deletion() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let cache = root.path().join("cache");
        let journal = root.path().join("journal");
        let backup = root.path().join("backup");
        fs::create_dir_all(&card).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&journal).unwrap();
        fs::create_dir_all(&backup).unwrap();

        // Populate fake 2016 EUR N3DS card
        let sys_id0 = "a9def58231467d96fef0909d6ea9986d";
        let emu_id0 = "b99e56cebafd3b20234cf74e835d32d9";
        let id1 = "0123456789abcdef0123456789abcdef";
        let ext_dir = card.join(format!(
            "Nintendo 3DS/{sys_id0}/{id1}/extdata/00000000/00000098"
        ));
        fs::create_dir_all(&ext_dir).unwrap();
        fs::write(ext_dir.join("00000001"), b"menuhax-payload").unwrap();
        fs::create_dir_all(card.join(format!("Nintendo 3DS/{emu_id0}/{id1}/title"))).unwrap();
        fs::write(
            card.join(format!("Nintendo 3DS/{emu_id0}/{id1}/title/game.app")),
            vec![7u8; 4096],
        )
        .unwrap();
        fs::write(card.join("ReiNand.dat"), b"reinand").unwrap();
        fs::write(
            card.join("ropbinpayload_menuhax_EUR12288_new3ds.bin"),
            vec![0u8; 32],
        )
        .unwrap();

        // Prepare fake cached artifacts
        let sh_bytes = b"soundhax-m4a-data";
        let sh_path = cached_artifact_path(&cache, "soundhax", "master", "soundhax-eur-n3ds.m4a");
        fs::create_dir_all(sh_path.parent().unwrap()).unwrap();
        fs::write(&sh_path, sh_bytes).unwrap();

        let oa_bytes = b"otherapp-bin-data";
        let oa_path = cached_artifact_path(&cache, "otherapp", "v1.4.0", "otherapp.bin");
        fs::create_dir_all(oa_path.parent().unwrap()).unwrap();
        fs::write(&oa_path, oa_bytes).unwrap();

        let safe_zip =
            cached_artifact_path(&cache, "safeb9sinstaller", "v0.0.7", "SafeB9SInstaller.zip");
        make_zip(&safe_zip, &[("SafeB9SInstaller.bin", b"safeb9s-bin")]);

        let b9s_zip = cached_artifact_path(&cache, "boot9strap", "1.4", "boot9strap-1.4.zip");
        make_zip(
            &b9s_zip,
            &[
                ("boot9strap.firm", b"b9s-firm"),
                ("boot9strap.firm.sha", b"b9s-sha"),
            ],
        );

        let luma_zip = cached_artifact_path(&cache, "luma3ds", "v13.5", "Luma3DSv13.5.zip");
        make_zip(
            &luma_zip,
            &[
                ("boot.firm", b"Luma3DS v13.5\x00"),
                ("boot.3dsx", b"hbl-3dsx"),
            ],
        );

        let mut artifacts = BTreeMap::new();
        artifacts.insert(
            "soundhax".into(),
            ResolvedArtifact {
                id: "soundhax".into(),
                version_tag: "master".into(),
                filename: "soundhax-eur-n3ds.m4a".into(),
                sha256: sha256_hex(sh_bytes),
                size_bytes: sh_bytes.len() as u64,
                download_url: "https://raw.githubusercontent.com/nedwill/soundhax/master/soundhax-eur-n3ds.m4a".into(),
            },
        );
        artifacts.insert(
            "otherapp".into(),
            ResolvedArtifact {
                id: "otherapp".into(),
                version_tag: "v1.4.0".into(),
                filename: "otherapp.bin".into(),
                sha256: sha256_hex(oa_bytes),
                size_bytes: oa_bytes.len() as u64,
                download_url: "https://github.com/TuxSH/universal-otherapp".into(),
            },
        );
        for (id, tag, file) in [
            ("safeb9sinstaller", "v0.0.7", "SafeB9SInstaller.zip"),
            ("boot9strap", "1.4", "boot9strap-1.4.zip"),
            ("luma3ds", "v13.5", "Luma3DSv13.5.zip"),
        ] {
            let p = cached_artifact_path(&cache, id, tag, file);
            let zbytes = fs::read(&p).unwrap();
            artifacts.insert(
                id.into(),
                ResolvedArtifact {
                    id: id.into(),
                    version_tag: tag.into(),
                    filename: file.into(),
                    sha256: sha256_hex(&zbytes),
                    size_bytes: zbytes.len() as u64,
                    download_url: "https://github.com/example".into(),
                },
            );
        }

        // Backup works
        let bk = backup_card(&card, &backup, BackupMode::Full, |_| {}).unwrap();
        assert!(bk.completed);
        assert!(bk.files_copied >= 4);

        let report = inspect_card(&card).unwrap();
        let plan = build_migration_plan(
            &report,
            &ConsoleCheckInput {
                boot_without_sd: BootWithoutSdResult::BootsToHomeMenu,
                firmware_version: Some("9.2.0-20E".into()),
                ..Default::default()
            },
            MigrationPhaseId::Phase1InstallB9s,
            &artifacts,
            false,
        )
        .unwrap();

        // Refuses without confirmations
        assert!(
            execute_plan(
                &card,
                &plan,
                &artifacts,
                &cache,
                &journal,
                ExecuteConfirmation {
                    confirm_writes: false,
                    confirm_deletes: true,
                },
                |_| {}
            )
            .is_err()
        );
        assert!(
            execute_plan(
                &card,
                &plan,
                &artifacts,
                &cache,
                &journal,
                ExecuteConfirmation {
                    confirm_writes: true,
                    confirm_deletes: false,
                },
                |_| {}
            )
            .is_err()
        );

        let exec = execute_plan(
            &card,
            &plan,
            &artifacts,
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: true,
            },
            |_| {},
        )
        .unwrap();
        assert!(Path::new(&exec.journal_path).is_file());
        assert!(!ext_dir.exists());
        assert!(
            card.join(format!("Nintendo 3DS/{emu_id0}/{id1}/title/game.app"))
                .is_file()
        );
        assert!(card.join("boot.firm").is_file());
        assert!(card.join("boot9strap/boot9strap.firm").is_file());
        assert!(card.join("soundhax-eur-n3ds.m4a").is_file());
    }

    #[test]
    fn check_space_rejects_when_insufficient() {
        assert!(check_space(1024, 200 * 1024 * 1024).is_ok());
        let err = check_space(2 * 1024 * 1024 * 1024, 1024 * 1024 * 1024).unwrap_err();
        assert!(err.contains("Not enough free space"));
    }

    #[test]
    fn new_backups_are_independent_and_checkpoint_size_does_not_grow_with_hashes() {
        let card = tempdir().unwrap();
        let parent = tempdir().unwrap();
        fs::write(card.path().join("game.sav"), b"original").unwrap();
        let first = backup_card(card.path(), parent.path(), BackupMode::Full, |_| {}).unwrap();
        fs::write(card.path().join("game.sav"), b"updated").unwrap();
        fs::write(card.path().join("other.sav"), b"progress").unwrap();
        let mut checked = false;
        let second = backup_card(card.path(), parent.path(), BackupMode::Full, |ev| {
            assert!(VolumeWriteGuard::acquire(card.path()).is_err());
            if ev.current == 2 {
                let checkpoint = fs::read_dir(parent.path()).unwrap()
                    .map(|entry| entry.unwrap().path().join("backup-state.json"))
                    .find(|path| path.is_file()).unwrap();
                let state: BackupStateDoc = serde_json::from_slice(&fs::read(checkpoint).unwrap()).unwrap();
                assert!(state.file_digests.is_empty());
                assert_eq!(state.registered_temps.len(), 1);
                assert!(state.source_id.is_some());
                checked = true;
            }
        }).unwrap();
        assert!(checked);
        assert_ne!(first.backup_dir, second.backup_dir);
        assert_eq!(fs::read(Path::new(&first.backup_dir).join("game.sav")).unwrap(), b"original");
        let manifest: BackupManifestDoc = serde_json::from_slice(
            &fs::read(second.manifest_path.unwrap()).unwrap()).unwrap();
        assert_eq!(manifest.files.len(), 2);
    }

    #[test]
    fn backup_refuses_metadata_collisions_before_creating_a_folder() {
        let card = tempdir().unwrap();
        let parent = tempdir().unwrap();
        for name in ["BACKUP-Manifest.json", "backup-state.json.part", "backup-state.json.bak"] {
            fs::write(card.path().join(name), b"progress").unwrap();
            assert!(backup_card(card.path(), parent.path(), BackupMode::Full, |_| {}).is_err());
            assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
            fs::remove_file(card.path().join(name)).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn resume_refuses_redirected_backup_parents_and_replaced_cards() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        fs::create_dir_all(card.join("saves")).unwrap();
        fs::write(card.join("saves/game.sav"), b"first").unwrap();
        let report = backup_card(&card, root.path(), BackupMode::Full, |_| {}).unwrap();
        let backup = PathBuf::from(report.backup_dir);
        let external = root.path().join("external");
        fs::rename(backup.join("saves"), &external).unwrap();
        std::os::unix::fs::symlink(&external, backup.join("saves")).unwrap();
        fs::write(card.join("saves/game.sav"), b"second").unwrap();
        assert!(resume_backup_card(&card, &backup, BackupMode::Full, |_| {}).is_err());
        assert_eq!(fs::read(external.join("game.sav")).unwrap(), b"first");
        fs::remove_file(backup.join("saves")).unwrap();
        fs::rename(&external, backup.join("saves")).unwrap();

        fs::rename(&card, root.path().join("ejected")).unwrap();
        fs::create_dir_all(card.join("saves")).unwrap();
        fs::write(card.join("saves/game.sav"), b"unrelated").unwrap();
        let error = resume_backup_card(&card, &backup, BackupMode::Full, |_| {}).unwrap_err();
        assert!(error.contains("original card"));
        assert_eq!(fs::read(backup.join("saves/game.sav")).unwrap(), b"first");
    }

    #[test]
    fn resume_backup_skips_completed_files_and_cleans_tmp_files() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let partial = root.path().join("partial_backup");
        let other_card = root.path().join("other_card");
        fs::create_dir_all(card.join("Nintendo 3DS")).unwrap();
        fs::create_dir_all(&partial).unwrap();
        fs::create_dir_all(&other_card).unwrap();

        fs::write(card.join("a.bin"), b"alpha-12345").unwrap();
        fs::write(card.join("b.bin"), b"bravo-67890").unwrap();

        // Simulate partial backup bound to `card` + `BackupMode::Full`: a.bin finished, b.bin left a registered .dsdoc.tmp
        fs::write(partial.join("a.bin"), b"alpha-12345").unwrap();
        fs::write(partial.join(".b.bin.dsdoc.tmp"), b"half").unwrap();
        fs::write(partial.join("unrelated.dsdoc.tmp"), b"keep-unregistered").unwrap();

        // Unbound folder without backup-state/manifest MUST fail closed without touching temps
        assert!(resume_backup_card(&card, &partial, BackupMode::Full, |_| {}).is_err());
        assert!(partial.join(".b.bin.dsdoc.tmp").is_file());

        let canon_card = fs::canonicalize(&card).unwrap();
        let mut digests = BTreeMap::new();
        digests.insert("a.bin".into(), sha256_hex(b"alpha-12345"));
        let state = BackupStateDoc {
            schema_version: 2,
            source_card: canon_card.display().to_string(),
            source_id: None, // Older checkpoints only carried the path.
            backup_mode: BackupMode::Full,
            updated_unix: 1,
            registered_temps: vec![".b.bin.dsdoc.tmp".into()],
            file_digests: digests,
            report: BackupReport {
                backup_dir: partial.display().to_string(),
                backup_mode: BackupMode::Full,
                files_copied: 1,
                files_verified: 1,
                files_skipped: 0,
                files_total: 2,
                bytes_copied: 11,
                bytes_total: 22,
                completed: false,
                resumed: false,
                manifest_path: None,
                paused_reason: Some("paused".into()),
            },
        };
        write_backup_state_doc(&partial, &state).unwrap();

        // Wrong source card or wrong backup mode MUST fail without cleaning temps
        assert!(resume_backup_card(&other_card, &partial, BackupMode::Full, |_| {}).is_err());
        assert!(resume_backup_card(&card, &partial, BackupMode::Essential, |_| {}).is_err());
        assert!(partial.join(".b.bin.dsdoc.tmp").is_file());

        let report = resume_backup_card(&card, &partial, BackupMode::Full, |_| {}).unwrap();
        assert!(report.completed);
        assert!(report.resumed);
        assert_eq!(report.files_skipped, 1);
        assert_eq!(report.files_copied, 1);
        assert_eq!(report.files_verified, 2);
        assert_eq!(report.files_total, 2);
        assert!(partial.join("b.bin").is_file());
        assert!(!partial.join(".b.bin.dsdoc.tmp").exists());
        assert!(partial.join("unrelated.dsdoc.tmp").is_file());
        assert!(report.manifest_path.is_some());

        // Same-size tampered file on resume MUST be detected by SHA-256 and re-copied
        let mut tampered_bytes = b"ALPHA-12345".to_vec();
        assert_eq!(tampered_bytes.len(), b"alpha-12345".len());
        fs::write(partial.join("a.bin"), &tampered_bytes).unwrap();
        tampered_bytes.clear();
        let report2 = resume_backup_card(&card, &partial, BackupMode::Full, |_| {}).unwrap();
        assert_eq!(report2.files_skipped, 1);
        assert_eq!(report2.files_copied, 1);
        assert_eq!(report2.files_verified, 2);
        assert_eq!(fs::read(partial.join("a.bin")).unwrap(), b"alpha-12345");
    }

    #[test]
    fn essential_backup_skips_game_app_but_keeps_saves_and_cfw() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let backup = root.path().join("backup");
        let id0 = "b99e56cebafd3b20234cf74e835d32d9";
        let id1 = "0123456789abcdef0123456789abcdef";

        fs::create_dir_all(card.join(format!(
            "Nintendo 3DS/{id0}/{id1}/title/00040000/00149f00/content"
        )))
        .unwrap();
        fs::create_dir_all(card.join(format!(
            "Nintendo 3DS/{id0}/{id1}/title/00040000/00149f00/data"
        )))
        .unwrap();
        fs::create_dir_all(card.join(format!(
            "Nintendo 3DS/{id0}/{id1}/extdata/00000000/00000098"
        )))
        .unwrap();
        fs::create_dir_all(&backup).unwrap();

        fs::write(card.join("boot.firm"), b"luma").unwrap();
        fs::write(
            card.join(format!(
                "Nintendo 3DS/{id0}/{id1}/title/00040000/00149f00/content/00000000.app"
            )),
            vec![1u8; 4096],
        )
        .unwrap();
        fs::write(
            card.join(format!(
                "Nintendo 3DS/{id0}/{id1}/title/00040000/00149f00/content/00000000.tmd"
            )),
            b"tmd",
        )
        .unwrap();
        fs::write(
            card.join(format!(
                "Nintendo 3DS/{id0}/{id1}/title/00040000/00149f00/data/00000001.sav"
            )),
            b"save-data",
        )
        .unwrap();
        fs::write(
            card.join(format!(
                "Nintendo 3DS/{id0}/{id1}/extdata/00000000/00000098/00000001"
            )),
            b"ext",
        )
        .unwrap();

        let report = backup_card(&card, &backup, BackupMode::Essential, |_| {}).unwrap();
        assert!(report.completed);
        assert_eq!(report.backup_mode, BackupMode::Essential);
        // boot.firm + .tmd + .sav + extdata = 4 files (.app skipped)
        assert_eq!(report.files_total, 4);
        let bk_dir = Path::new(&report.backup_dir);
        assert!(bk_dir.join("boot.firm").is_file());
        assert!(
            bk_dir
                .join(format!(
                    "Nintendo 3DS/{id0}/{id1}/title/00040000/00149f00/data/00000001.sav"
                ))
                .is_file()
        );
        assert!(
            !bk_dir
                .join(format!(
                    "Nintendo 3DS/{id0}/{id1}/title/00040000/00149f00/content/00000000.app"
                ))
                .exists()
        );
    }

    #[test]
    fn streaming_backup_reports_byte_and_file_progress() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let backup = root.path().join("backup");
        fs::create_dir_all(&card).unwrap();
        fs::create_dir_all(&backup).unwrap();
        fs::write(card.join("big.bin"), vec![9u8; 64 * 1024]).unwrap();

        let mut events = Vec::new();
        let report = backup_card(&card, &backup, BackupMode::Full, |ev| events.push(ev)).unwrap();
        assert!(report.completed);
        assert!(events.len() >= 2);
        assert_eq!(events.first().unwrap().file_bytes_done, 0);
        assert_eq!(events.last().unwrap().file_bytes_done, 64 * 1024);
        assert_eq!(events.last().unwrap().bytes_done, 64 * 1024);
    }

    #[test]
    fn save_config_file_backs_up_verifies_and_blocks_protected_paths() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let journal = root.path().join("journal");
        fs::create_dir_all(card.join("luma")).unwrap();
        fs::write(card.join("luma/config.ini"), b"autoboot_emunand = 1\n").unwrap();

        let report =
            save_config_file(&card, "luma/config.ini", "autoboot_emunand = 0\n", &journal).unwrap();
        assert_eq!(
            fs::read_to_string(card.join("luma/config.ini")).unwrap(),
            "autoboot_emunand = 0\n"
        );
        assert_eq!(
            fs::read_to_string(&report.backup_path).unwrap(),
            "autoboot_emunand = 1\n"
        );

        assert!(save_config_file(&card, "Nintendo 3DS/bad.ini", "x", &journal).is_err());
        assert!(save_config_file(&card, "boot.firm", "x", &journal).is_err());
    }

    #[test]
    fn executes_extract_archive_root_copy_and_kernel_migration() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let cache = root.path().join("cache");
        let journal = root.path().join("journal");
        fs::create_dir_all(card.join("Games")).unwrap();
        fs::create_dir_all(card.join("TTMenu")).unwrap();
        fs::write(card.join("Games/Mario.nds"), b"rom").unwrap();
        fs::write(card.join("Games/Mario.0"), b"save0").unwrap();
        fs::write(card.join("TTMenu/usrcheat.dat"), b"cheatdb").unwrap();
        fs::write(card.join("YSMenu.nds"), b"ysmenu").unwrap();

        let pkg_dir = cache.join("ace_wood").join("1.62");
        fs::create_dir_all(&pkg_dir).unwrap();
        let zip_path = pkg_dir.join("Ace3DS+_R4iLS_Wood_R4_1.62.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("_DSMENU.DAT", opts).unwrap();
            zip.write_all(b"wood-dat").unwrap();
            zip.start_file("__rpg/globalsettings.ini", opts).unwrap();
            zip.write_all(b"[system]\n").unwrap();
            zip.start_file("__MACOSX/._junk", opts).unwrap();
            zip.write_all(b"junk").unwrap();
            zip.finish().unwrap();
        }
        let zip_bytes = fs::read(&zip_path).unwrap();
        let mut artifacts = BTreeMap::new();
        artifacts.insert(
            "ace_wood".to_string(),
            ResolvedArtifact {
                id: "ace_wood".into(),
                version_tag: "1.62".into(),
                filename: "Ace3DS+_R4iLS_Wood_R4_1.62.zip".into(),
                sha256: sha256_hex(&zip_bytes),
                size_bytes: zip_bytes.len() as u64,
                download_url: "https://archive.flashcarts.net/test.zip".into(),
            },
        );

        let plan = reviewed_fixture(&card,MigrationPlan {
            reviewed_root: None,
            plan_id: "test-kernel-switch".into(),
            phase: MigrationPhaseId::FlashcartWoodR4,
            title: "Switch to Wood".into(),
            summary: "test".into(),
            guide_url: "https://sanrax.github.io/flashcart-guides/".into(),
            operations: vec![
                PlanOp::CopyRelPath {
                    from_rel: "Games/Mario.0".into(),
                    to_rel: "Games/Mario.sav".into(),
                    description: "Convert .0 to .sav".into(),
                },
                PlanOp::Mkdir {
                    rel_path: "__rpg/cheats".into(),
                },
                PlanOp::CopyRelPath {
                    from_rel: "TTMenu/usrcheat.dat".into(),
                    to_rel: "__rpg/cheats/usrcheat.dat".into(),
                    description: "Migrate cheats".into(),
                },
                PlanOp::DeleteRelPath {
                    rel_path: "TTMenu".into(),
                    reason: "Quarantine old YSMenu".into(),
                    is_menuhax_extdata: false,
                },
                PlanOp::ExtractArchiveRoot {
                    artifact_id: "ace_wood".into(),
                    description: "Extract Wood R4".into(),
                },
            ],
            has_deletions: true,
            safety_notices: vec![],
            console_steps: vec![],
            notes: vec![],
        });

        let report = execute_plan(
            &card,
            &plan,
            &artifacts,
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: true,
            },
            |_| {},
        )
        .unwrap();

        assert!(card.join("Games/Mario.nds").is_file());
        assert!(card.join("Games/Mario.0").is_file());
        assert_eq!(fs::read(card.join("Games/Mario.sav")).unwrap(), b"save0");
        assert_eq!(
            fs::read(card.join("__rpg/cheats/usrcheat.dat")).unwrap(),
            b"cheatdb"
        );
        assert!(card.join("_DSMENU.DAT").is_file());
        assert!(!card.join("__MACOSX").exists());
        assert!(!card.join("TTMenu").exists());
        assert!(
            Path::new(&report.journal_path)
                .parent()
                .unwrap()
                .join("deleted/TTMenu/usrcheat.dat")
                .is_file()
        );
    }

    #[test]
    fn execute_plan_routes_pico_extraction_through_v2_tx_versions_boot_and_rejects_stale_cache() {
        use aura_lens_core::{PLE1_MAGIC, PLOAD_ARM7_VRAM_BASE};

        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let cache = root.path().join("cache");
        let journal = root.path().join("journal");
        fs::create_dir_all(card.join("_pico/sub")).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&journal).unwrap();

        // Seed existing user files and an older _picoboot.nds that must be versioned before replacement.
        fs::write(card.join("_pico/settings.json"), b"{\"keep\":1}").unwrap();
        fs::write(card.join("_pico/legit.bak"), b"keep-bak").unwrap();
        fs::write(card.join("_pico/sub/data.part"), b"keep-part").unwrap();
        let old_boot = vec![0x6Au8; 1024];
        fs::write(card.join("_picoboot.nds"), &old_boot).unwrap();

        let loader9 = vec![0x31u8; 1024];
        let mut loader7 = vec![0x42u8; 2048];
        loader7[0x00..0x04].copy_from_slice(&(PLOAD_ARM7_VRAM_BASE + 0x500).to_le_bytes());
        loader7[0x0A..0x0C].copy_from_slice(&4u16.to_le_bytes());
        loader7[0x480..0x484].copy_from_slice(&PLE1_MAGIC.to_le_bytes());

        let new_boot = vec![0x9Bu8; 1024];

        let loader_zip_path = cached_artifact_path(&cache, "pico_loader_dspico", "v1.0", "Pico_Loader_DSPICO.zip");
        make_zip(
            &loader_zip_path,
            &[
                ("_pico/picoLoader9.bin", &loader9),
                ("_pico/picoLoader7.bin", &loader7),
                ("_pico/aplist.bin", b"APLIST"),
                ("_picoboot.nds", &new_boot),
            ],
        );
        let valid_zip_bytes = fs::read(&loader_zip_path).unwrap();
        let valid_zip_sha = sha256_hex(&valid_zip_bytes);

        let mut artifacts = BTreeMap::new();
        artifacts.insert(
            "pico_loader_dspico".into(),
            ResolvedArtifact {
                id: "pico_loader_dspico".into(),
                version_tag: "v1.0".into(),
                filename: "Pico_Loader_DSPICO.zip".into(),
                sha256: valid_zip_sha.clone(),
                size_bytes: valid_zip_bytes.len() as u64,
                download_url: "https://github.com/LNH-team/pico-loader".into(),
            },
        );

        let plan = reviewed_fixture(&card,MigrationPlan {
            reviewed_root: None,
            plan_id: "test-pico-v2-plan".into(),
            phase: MigrationPhaseId::DspicoSdSetup,
            title: "Test Pico v2".into(),
            summary: "test".into(),
            guide_url: "https://github.com/LNH-team/pico-loader".into(),
            operations: vec![PlanOp::ExtractArchiveRoot {
                artifact_id: "pico_loader_dspico".into(),
                description: "Extract Pico-Loader package".into(),
            }],
            has_deletions: false,
            safety_notices: vec![],
            console_steps: vec![],
            notes: vec![],
        });

        // 1. Replace cached ZIP with a STALE SAME-SIZE file -> MUST fail SHA-256 verification!
        let mut stale_same_size = valid_zip_bytes.clone();
        stale_same_size[0] ^= 0xFF;
        assert_eq!(stale_same_size.len(), valid_zip_bytes.len());
        fs::write(&loader_zip_path, &stale_same_size).unwrap();

        let err = execute_plan(
            &card,
            &plan,
            &artifacts,
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: false,
            },
            |_| {},
        )
        .unwrap_err();
        assert!(err.contains("SHA-256"));
        assert_eq!(fs::read(card.join("_picoboot.nds")).unwrap(), old_boot);

        // 2. Restore valid ZIP -> extracts via v2 tx, preserves user _pico files, versions old _picoboot.nds.
        fs::write(&loader_zip_path, &valid_zip_bytes).unwrap();
        execute_plan(
            &card,
            &plan,
            &artifacts,
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: false,
            },
            |_| {},
        )
        .unwrap();

        assert_eq!(fs::read(card.join("_pico/picoLoader9.bin")).unwrap(), loader9);
        assert_eq!(fs::read(card.join("_pico/picoLoader7.bin")).unwrap(), loader7);
        assert_eq!(fs::read(card.join("_pico/aplist.bin")).unwrap(), b"APLIST");
        assert_eq!(fs::read(card.join("_pico/settings.json")).unwrap(), b"{\"keep\":1}");
        assert_eq!(fs::read(card.join("_pico/legit.bak")).unwrap(), b"keep-bak");
        assert_eq!(fs::read(card.join("_pico/sub/data.part")).unwrap(), b"keep-part");
        assert_eq!(fs::read(card.join("_picoboot.nds")).unwrap(), new_boot);
        assert!(!card.join("_lumen/.pico_swap.json").exists());
        assert!(!card.join("_lumen/.pico_tx").exists());

        // Check versioned boot backup under _lumen/backups/boot_<ts>/_picoboot.nds
        let backups_root = card.join("_lumen/backups");
        let backup_dirs: Vec<_> = fs::read_dir(&backups_root)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("boot_"))
            })
            .collect();
        assert_eq!(backup_dirs.len(), 1);
        assert_eq!(
            fs::read(backup_dirs[0].join("_picoboot.nds")).unwrap(),
            old_boot
        );
    }

    #[test]
    fn execute_plan_enforces_plan_id_summary_consistency_symlink_containment_and_rollback_intent() {
        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let outside = root.path().join("outside");
        let cache = root.path().join("cache");
        let journal = root.path().join("journal");
        fs::create_dir_all(&card).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&journal).unwrap();
        fs::write(outside.join("secret.txt"), b"DO_NOT_TOUCH").unwrap();

        let dummy_art_bytes = b"payload";
        let art_path = cached_artifact_path(&cache, "dummy", "1.0", "dummy.bin");
        fs::create_dir_all(art_path.parent().unwrap()).unwrap();
        fs::write(&art_path, dummy_art_bytes).unwrap();
        let mut artifacts = BTreeMap::new();
        artifacts.insert(
            "dummy".to_string(),
            ResolvedArtifact {
                id: "dummy".into(),
                version_tag: "1.0".into(),
                filename: "dummy.bin".into(),
                sha256: sha256_hex(dummy_art_bytes),
                size_bytes: dummy_art_bytes.len() as u64,
                download_url: "https://github.com/example/dummy".into(),
            },
        );

        // 1. Contradictory plan summary (has_deletions=false while DeleteRelPath is present)
        let contradictory_plan = reviewed_fixture(&card,MigrationPlan {
            reviewed_root: None,
            plan_id: "valid_plan-1".into(),
            phase: MigrationPhaseId::Phase3FinalizeAndCleanup,
            title: "Contradictory".into(),
            summary: "test".into(),
            guide_url: "https://3ds.hacks.guide/".into(),
            operations: vec![PlanOp::DeleteRelPath {
                rel_path: "TTMenu".into(),
                reason: "test".into(),
                is_menuhax_extdata: false,
            }],
            has_deletions: false,
            safety_notices: vec![],
            console_steps: vec![],
            notes: vec![],
        });
        let err = execute_plan(
            &card,
            &contradictory_plan,
            &artifacts,
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: true,
            },
            |_| {},
        )
        .unwrap_err();
        assert!(err.contains("contradicts"));

        // 2. Invalid plan_id rejected before any journal/disk access
        let mut bad_id_plan = contradictory_plan.clone();
        bad_id_plan.has_deletions = true;
        bad_id_plan.plan_id = "../escape".into();
        assert!(
            execute_plan(
                &card,
                &bad_id_plan,
                &artifacts,
                &cache,
                &journal,
                ExecuteConfirmation {
                    confirm_writes: true,
                    confirm_deletes: true,
                },
                |_| {},
            )
            .is_err()
        );

        // 3. Symlink ancestor escape rejected without mutating outside target
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, card.join("escape_link")).unwrap();
            let symlink_plan = reviewed_fixture(&card,MigrationPlan {
                reviewed_root: None,
                plan_id: "symlink-escape-test".into(),
                phase: MigrationPhaseId::FlashcartWoodR4,
                title: "Symlink".into(),
                summary: "test".into(),
                guide_url: "https://sanrax.github.io/flashcart-guides/".into(),
                operations: vec![PlanOp::StageArtifact {
                    artifact_id: "dummy".into(),
                    dest_rel: "escape_link/secret.txt".into(),
                    expected_sha256: sha256_hex(dummy_art_bytes),
                    size_bytes: dummy_art_bytes.len() as u64,
                    description: "Should fail symlink confinement".into(),
                }],
                has_deletions: false,
                safety_notices: vec![],
                console_steps: vec![],
                notes: vec![],
            });
            let err = execute_plan(
                &card,
                &symlink_plan,
                &artifacts,
                &cache,
                &journal,
                ExecuteConfirmation {
                    confirm_writes: true,
                    confirm_deletes: false,
                },
                |_| {},
            )
            .unwrap_err();
            assert!(err.contains("Symlink"));
            assert_eq!(fs::read(outside.join("secret.txt")).unwrap(), b"DO_NOT_TOUCH");
        }

        // 4. Valid execution persists rollback_intent.json before mutation even if op later fails
        let failing_plan = reviewed_fixture(&card,MigrationPlan {
            reviewed_root: None,
            plan_id: "intent-before-fail".into(),
            phase: MigrationPhaseId::FlashcartWoodR4,
            title: "Fail mid-way".into(),
            summary: "test".into(),
            guide_url: "https://sanrax.github.io/flashcart-guides/".into(),
            operations: vec![
                PlanOp::Mkdir {
                    rel_path: "ok_dir".into(),
                },
                PlanOp::StageArtifact {
                    artifact_id: "missing_art".into(),
                    dest_rel: "ok_dir/file.bin".into(),
                    expected_sha256: "00".repeat(32),
                    size_bytes: 1,
                    description: "Missing artifact fails after intent written".into(),
                },
            ],
            has_deletions: false,
            safety_notices: vec![],
            console_steps: vec![],
            notes: vec![],
        });
        assert!(
            execute_plan(
                &card,
                &failing_plan,
                &artifacts,
                &cache,
                &journal,
                ExecuteConfirmation {
                    confirm_writes: true,
                    confirm_deletes: false,
                },
                |_| {},
            )
            .is_err()
        );
        let intent_dir = fs::read_dir(&journal)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .find(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&format!("{}-",failing_plan.plan_id)))
            })
            .expect("journal dir created");
        let intent_json: serde_json::Value =
            serde_json::from_slice(&fs::read(intent_dir.join("rollback_intent.json")).unwrap())
                .unwrap();
        assert_eq!(intent_json["plan_id"], failing_plan.plan_id);
        assert_eq!(intent_json["status"], "in_progress");
        assert_eq!(intent_json["operations"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn p1_10_and_p1_15_delete_preflight_rollback_inventory_and_single_pico_rejection() {
        use aura_lens_core::{PLE1_MAGIC, PLOAD_ARM7_VRAM_BASE};

        let root = tempdir().unwrap();
        let card = root.path().join("card");
        let cache = root.path().join("cache");
        let journal = root.path().join("journal");
        let outside = root.path().join("outside");
        fs::create_dir_all(card.join("TTMenu/saves")).unwrap();
        fs::create_dir_all(card.join("_pico")).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&journal).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(card.join("TTMenu/saves/game.sav"), b"SAVE").unwrap();

        // 1. P1-10: Preflight rejects DeleteRelPath containing protected save/dir BEFORE any mutation
        let unsafe_delete_plan = reviewed_fixture(&card,MigrationPlan {
            reviewed_root: None,
            plan_id: "p1-10-unsafe-delete".into(),
            phase: MigrationPhaseId::FlashcartWoodR4,
            title: "Unsafe Delete".into(),
            summary: "test".into(),
            guide_url: "https://sanrax.github.io/flashcart-guides/".into(),
            operations: vec![
                PlanOp::Mkdir {
                    rel_path: "should_not_exist".into(),
                },
                PlanOp::DeleteRelPath {
                    rel_path: "TTMenu".into(),
                    reason: "Old kernel".into(),
                    is_menuhax_extdata: false,
                },
            ],
            has_deletions: true,
            safety_notices: vec![],
            console_steps: vec![],
            notes: vec![],
        });
        let err = execute_plan(
            &card,
            &unsafe_delete_plan,
            &BTreeMap::new(),
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: true,
            },
            |_| {},
        )
        .unwrap_err();
        assert!(err.contains("protected"));
        assert!(!card.join("should_not_exist").exists());
        assert!(card.join("TTMenu/saves/game.sav").is_file());

        // Symlink inside DeleteRelPath is also rejected in preflight
        #[cfg(unix)]
        {
            fs::remove_dir_all(card.join("TTMenu/saves")).unwrap();
            std::os::unix::fs::symlink(&outside, card.join("TTMenu/link_out")).unwrap();
            let sym_err = execute_plan(
                &card,
                &unsafe_delete_plan,
                &BTreeMap::new(),
                &cache,
                &journal,
                ExecuteConfirmation {
                    confirm_writes: true,
                    confirm_deletes: true,
                },
                |_| {},
            )
            .unwrap_err();
            assert!(sym_err.contains("symlink"));
            fs::remove_file(card.join("TTMenu/link_out")).unwrap();
        }

        // Clean DeleteRelPath writes & verifies rollback_inventory_0.json before removing target
        fs::write(card.join("TTMenu/old.dat"), b"OLD_KERNEL_DATA").unwrap();
        let clean_delete_plan = reviewed_fixture(&card,MigrationPlan {
            reviewed_root: None,
            plan_id: "p1-10-clean-delete".into(),
            phase: MigrationPhaseId::FlashcartWoodR4,
            title: "Clean Delete".into(),
            summary: "test".into(),
            guide_url: "https://sanrax.github.io/flashcart-guides/".into(),
            operations: vec![PlanOp::DeleteRelPath {
                rel_path: "TTMenu".into(),
                reason: "Old kernel".into(),
                is_menuhax_extdata: false,
            }],
            has_deletions: true,
            safety_notices: vec![],
            console_steps: vec![],
            notes: vec![],
        });
        let report = execute_plan(
            &card,
            &clean_delete_plan,
            &BTreeMap::new(),
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: true,
            },
            |_| {},
        )
        .unwrap();
        assert!(!card.join("TTMenu").exists());
        let j_dir = Path::new(&report.journal_path).parent().unwrap();
        let inv: RollbackInventoryDoc =
            serde_json::from_slice(&fs::read(j_dir.join("rollback_inventory_0.json")).unwrap())
                .unwrap();
        assert_eq!(inv.target_rel, "TTMenu");
        assert!(inv.entries.iter().any(|e| {
            e.rel_path == "TTMenu/old.dat"
                && e.size_bytes == 15
                && e.sha256 == sha256_hex(b"OLD_KERNEL_DATA")
        }));

        // 2. P1-15: Single-component Pico update MUST be rejected even when active picoLoader7.bin exists
        let orig9 = vec![0x31u8; 1024];
        let mut orig7 = vec![0x42u8; 2048];
        orig7[0x00..0x04].copy_from_slice(&(PLOAD_ARM7_VRAM_BASE + 0x500).to_le_bytes());
        orig7[0x0A..0x0C].copy_from_slice(&4u16.to_le_bytes());
        orig7[0x480..0x484].copy_from_slice(&PLE1_MAGIC.to_le_bytes());
        fs::write(card.join("_pico/picoLoader9.bin"), &orig9).unwrap();
        fs::write(card.join("_pico/picoLoader7.bin"), &orig7).unwrap();

        let single9_bytes = vec![0x77u8; 1024];
        let p9_cache = cached_artifact_path(&cache, "p9", "1.0", "picoLoader9.bin");
        fs::create_dir_all(p9_cache.parent().unwrap()).unwrap();
        fs::write(&p9_cache, &single9_bytes).unwrap();
        let mut artifacts = BTreeMap::new();
        artifacts.insert(
            "p9".into(),
            ResolvedArtifact {
                id: "p9".into(),
                version_tag: "1.0".into(),
                filename: "picoLoader9.bin".into(),
                sha256: sha256_hex(&single9_bytes),
                size_bytes: single9_bytes.len() as u64,
                download_url: "https://github.com/LNH-team/pico-loader".into(),
            },
        );
        let single_pico_plan = reviewed_fixture(&card,MigrationPlan {
            reviewed_root: None,
            plan_id: "p1-15-single-pico".into(),
            phase: MigrationPhaseId::DspicoSdSetup,
            title: "Single Pico".into(),
            summary: "test".into(),
            guide_url: "https://github.com/LNH-team/pico-loader".into(),
            operations: vec![PlanOp::StageArtifact {
                artifact_id: "p9".into(),
                dest_rel: "_pico/picoLoader9.bin".into(),
                expected_sha256: sha256_hex(&single9_bytes),
                size_bytes: single9_bytes.len() as u64,
                description: "Single pico9 without pico7".into(),
            }],
            has_deletions: false,
            safety_notices: vec![],
            console_steps: vec![],
            notes: vec![],
        });
        let single_err = execute_plan(
            &card,
            &single_pico_plan,
            &artifacts,
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes: true,
                confirm_deletes: false,
            },
            |_| {},
        )
        .unwrap_err();
        assert!(single_err.contains("Incomplete Pico-Loader update"));
        assert_eq!(fs::read(card.join("_pico/picoLoader9.bin")).unwrap(), orig9);
    }
}
