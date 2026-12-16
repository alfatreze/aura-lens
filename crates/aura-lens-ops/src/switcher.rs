use crate::executor::VolumeWriteGuard;
use crate::github::{
    build_client, cached_artifact_path, download_and_cache, fetch_akmenu_next_asset_by_id,
    fetch_latest_release, fetch_pico_loader_asset, fetch_sanrax_ysmenu_asset,
};
use crate::loaders::install_pico_loader_binaries_tx_inner;
use aura_lens_core::{
    BootHotkey, CatalogShellSpec, DeviceTarget, ShellEntry, ShellFamily, SwitcherConfig,
    SwitcherStatus, boot_entry_rel_path, builtin_shell_catalog, contains_switcher_marker,
    inspect_switcher as core_inspect_switcher, is_ysmenu_brick_risk, parse_pico_loader_images,
    sanitize_shell_id, sha256_hex, target_supports_lumen_switcher, validate_rel_path,
    validate_switcher_config,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

const EMBEDDED_SWITCHER_NDS: &[u8] = include_bytes!("../../../packs/lumen/LUMEN_SWITCHER.nds");
const EMBEDDED_SWITCHER_MANIFEST_JSON: &str =
    include_str!("../../../packs/lumen/manifest.json");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedSwitcherManifest {
    pub schema_version: u32,
    pub artifact: String,
    pub source_repo: String,
    pub source_head: String,
    pub aura_core_head: String,
    pub protocol_version: u32,
    pub size_bytes: u64,
    pub sha256: String,
}

fn is_valid_git_sha_hex(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Verifies the embedded `LUMEN_SWITCHER.nds` binary against `packs/lumen/manifest.json`
/// (`sha256`, exact byte size, source commit SHAs, and protocol version).
pub fn verify_embedded_switcher_artifact() -> Result<EmbeddedSwitcherManifest, String> {
    let manifest: EmbeddedSwitcherManifest = serde_json::from_str(EMBEDDED_SWITCHER_MANIFEST_JSON)
        .map_err(|e| format!("Invalid packs/lumen/manifest.json: {e}"))?;

    if manifest.artifact != "LUMEN_SWITCHER.nds" {
        return Err(format!(
            "Unexpected embedded switcher artifact '{}'",
            manifest.artifact
        ));
    }
    if manifest.source_repo != "lumen" || manifest.protocol_version != 2 {
        return Err(format!(
            "Unexpected embedded switcher manifest metadata (repo={}, protocolVersion={})",
            manifest.source_repo, manifest.protocol_version
        ));
    }
    if !is_valid_git_sha_hex(&manifest.source_head)
        || !is_valid_git_sha_hex(&manifest.aura_core_head)
    {
        return Err(format!(
            "Invalid or missing 40-char lowercase git commit SHA in packs/lumen/manifest.json (sourceHead='{}', auraCoreHead='{}')",
            manifest.source_head, manifest.aura_core_head
        ));
    }

    let actual_size = EMBEDDED_SWITCHER_NDS.len() as u64;
    if actual_size != manifest.size_bytes {
        return Err(format!(
            "Embedded LUMEN_SWITCHER.nds size mismatch: manifest expects {} bytes, got {actual_size}",
            manifest.size_bytes
        ));
    }

    let actual_sha = sha256_hex(EMBEDDED_SWITCHER_NDS);
    let expected_sha = manifest.sha256.trim().to_ascii_lowercase();
    if actual_sha != expected_sha {
        return Err(format!(
            "Embedded LUMEN_SWITCHER.nds SHA-256 mismatch: manifest expects {expected_sha}, got {actual_sha}"
        ));
    }

    Ok(manifest)
}

fn is_root_boot_binary(rel: &str) -> bool {
    rel.eq_ignore_ascii_case("_picoboot.nds") || rel.eq_ignore_ascii_case("boot.nds")
}

/// Versions an existing root boot file (`_picoboot.nds` or `boot.nds`) into
/// `_lumen/backups/boot_<ts>/` before replacing it with different bytes.
pub(crate) fn version_existing_boot_file(
    card_path: &Path,
    boot_rel: &str,
    incoming_bytes: &[u8],
) -> Result<Option<String>, String> {
    if !is_root_boot_binary(boot_rel) {
        return Ok(None);
    }
    let boot_abs = card_path.join(boot_rel);
    if !boot_abs.is_file() {
        return Ok(None);
    }
    let existing = fs::read(&boot_abs)
        .map_err(|e| format!("Failed reading existing boot file {}: {e}", boot_abs.display()))?;
    if existing.is_empty() {
        return Ok(None);
    }
    let existing_sha = sha256_hex(&existing);
    if existing_sha == sha256_hex(incoming_bytes) {
        return Ok(None);
    }

    let ts = unix_now();
    let mut backup_rel = format!("_lumen/backups/boot_{ts}/{boot_rel}");
    let mut suffix = 0u32;
    while card_path.join(&backup_rel).exists() {
        suffix += 1;
        backup_rel = format!("_lumen/backups/boot_{ts}_{suffix}/{boot_rel}");
    }
    let backup_abs = card_path.join(&backup_rel);
    atomic_write_bytes(&backup_abs, &existing)?;
    let read_back = fs::read(&backup_abs)
        .map_err(|e| format!("Failed verifying boot backup {}: {e}", backup_abs.display()))?;
    if sha256_hex(&read_back) != existing_sha {
        return Err(format!(
            "SHA-256 verification failed after backing up /{boot_rel} to /{backup_rel}."
        ));
    }
    Ok(Some(backup_rel))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_asset_bytes(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent directory {}: {e}", parent.display()))?;
    }
    fs::write(dest, bytes)
        .map_err(|e| format!("Failed writing file {}: {e}", dest.display()))
}

fn atomic_write_bytes(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating parent directory {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.dsdoc.tmp",
        dest.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("switcher")
    );
    let tmp = dest.with_file_name(tmp_name);
    let mut f = File::create(&tmp)
        .map_err(|e| format!("Failed creating temp file {}: {e}", tmp.display()))?;
    f.write_all(bytes)
        .map_err(|e| format!("Failed writing temp file {}: {e}", tmp.display()))?;
    f.sync_all()
        .map_err(|e| format!("Failed syncing temp file {}: {e}", tmp.display()))?;
    drop(f);
    fs::rename(&tmp, dest)
        .map_err(|e| format!("Failed finalizing file {}: {e}", dest.display()))?;
    Ok(())
}

fn load_or_default_config(card_path: &Path) -> Result<SwitcherConfig, String> {
    let cfg_path = card_path.join("_switcher/config.json");
    if cfg_path.is_file() {
        let raw = fs::read_to_string(&cfg_path)
            .map_err(|e| format!("Failed reading _switcher/config.json: {e}"))?;
        let mut cfg: SwitcherConfig = serde_json::from_str(&raw)
            .map_err(|e| format!("Failed parsing _switcher/config.json: {e}"))?;
        validate_switcher_config(&mut cfg).map_err(|e| e.message)?;
        Ok(cfg)
    } else {
        Ok(SwitcherConfig::default())
    }
}

fn save_config_disk(card_path: &Path, config: &mut SwitcherConfig) -> Result<(), String> {
    validate_switcher_config(config).map_err(|e| e.message)?;
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|e| format!("Failed serializing switcher config: {e}"))?;
    atomic_write_bytes(&card_path.join("_switcher/config.json"), &bytes)
}

fn make_unique_shell_id(cfg: &SwitcherConfig, base: &str, version: &str) -> Result<String, String> {
    let raw = if version.trim().is_empty() || version == "latest" {
        base.to_string()
    } else {
        format!("{base}-{version}")
    };
    let clean = sanitize_shell_id(&raw).map_err(|e| e.message)?;
    if !cfg.shells.iter().any(|s| s.id == clean) {
        return Ok(clean);
    }
    for idx in 2..=99 {
        let candidate = sanitize_shell_id(&format!("{clean}-{idx}")).map_err(|e| e.message)?;
        if !cfg.shells.iter().any(|s| s.id == candidate) {
            return Ok(candidate);
        }
    }
    Err("Too many versions with this shell name.".into())
}

fn extract_zip_filtered<F>(zip_path: &Path, card_path: &Path, mut filter_map: F) -> Result<(), String>
where
    F: FnMut(&str) -> Option<String>,
{
    let file = File::open(zip_path)
        .map_err(|e| format!("Failed opening archive {}: {e}", zip_path.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| format!("Failed reading ZIP {}: {e}", zip_path.display()))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry #{i}: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        if norm.starts_with('/') || norm.split('/').any(|s| s == ".." || s == ".") {
            continue;
        }
        let Some(dest_rel) = filter_map(&norm) else {
            continue;
        };
        validate_rel_path(&dest_rel).map_err(|e| e.message)?;
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("Failed reading archive entry {}: {e}", entry.name()))?;
        if is_root_boot_binary(&dest_rel) {
            version_existing_boot_file(card_path, &dest_rel, &buf)?;
        }
        write_asset_bytes(&card_path.join(&dest_rel), &buf)?;
    }
    Ok(())
}

fn extract_7z_to_temp(archive_path: &Path, temp_dir: &Path) -> Result<(), String> {
    if temp_dir.exists() {
        fs::remove_dir_all(temp_dir)
            .map_err(|e| format!("Failed clearing temp extract dir: {e}"))?;
    }
    fs::create_dir_all(temp_dir)
        .map_err(|e| format!("Failed creating temp extract dir: {e}"))?;

    let status = Command::new("/usr/bin/tar")
        .arg("-xf")
        .arg(archive_path)
        .arg("-C")
        .arg(temp_dir)
        .status()
        .map_err(|e| format!("Failed running archive extractor (/usr/bin/tar): {e}"))?;

    if !status.success() {
        return Err(format!(
            "Failed extracting {} — try Add Local .nds after extracting manually.",
            archive_path.display()
        ));
    }
    Ok(())
}

fn copy_extracted_tree(src_root: &Path, src_sub: &str, dest_root: &Path, dest_rel_prefix: &str) -> Result<(), String> {
    let base = if src_sub.is_empty() {
        src_root.to_path_buf()
    } else {
        src_root.join(src_sub)
    };
    if !base.is_dir() {
        return Ok(());
    }
    fn walk(cur: &Path, base: &Path, dest_root: &Path, dest_rel_prefix: &str) -> Result<(), String> {
        let entries = fs::read_dir(cur)
            .map_err(|e| format!("Failed reading extracted dir {}: {e}", cur.display()))?;
        for entry in entries.flatten() {
            let p = entry.path();
            let meta = fs::symlink_metadata(&p)
                .map_err(|e| format!("Failed inspecting {}: {e}", p.display()))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                walk(&p, base, dest_root, dest_rel_prefix)?;
            } else if meta.is_file() {
                let rel = p
                    .strip_prefix(base)
                    .map_err(|e| format!("Path strip error: {e}"))?
                    .to_string_lossy()
                    .replace('\\', "/");
                let dest_rel = if dest_rel_prefix.is_empty() {
                    rel
                } else {
                    format!("{dest_rel_prefix}/{rel}")
                };
                validate_rel_path(&dest_rel).map_err(|e| e.message)?;
                let bytes = fs::read(&p)
                    .map_err(|e| format!("Failed reading extracted file {}: {e}", p.display()))?;
                write_asset_bytes(&dest_root.join(&dest_rel), &bytes)?;
            }
        }
        Ok(())
    }
    walk(&base, &base, dest_root, dest_rel_prefix)
}

fn find_first_matching_file(dir: &Path, matcher: &dyn Fn(&str) -> bool) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        let meta = fs::symlink_metadata(&p).ok()?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if let Some(found) = find_first_matching_file(&p, matcher) {
                return Some(found);
            }
        } else if meta.is_file()
            && let Some(name) = p.file_name().and_then(|n| n.to_str())
            && matcher(&name.to_ascii_lowercase())
        {
            return Some(p);
        }
    }
    None
}

fn is_allowlisted_pico_zip_entry(rel: &str) -> bool {
    matches!(
        rel,
        "_pico/picoLoader9.bin"
            | "_pico/picoLoader7.bin"
            | "_pico/aplist.bin"
            | "_pico/patchlist.bin"
            | "_pico/savelist.bin"
    )
}

/// Extracts a Pico-Loader ZIP archive onto `card_path`, allowlisting only Pico-Loader runtime/list
/// binaries (`P1-15`), validating ARM9/ARM7 images before touching `/_pico/`, and coordinating
/// `picoLoader9.bin`, `picoLoader7.bin`, and support list binaries inside the `VolumeWriteGuard`
/// transaction boundary.
pub fn install_pico_loader_zip_to_card(
    zip_path: &Path,
    card_path: &Path,
    pack_id: &str,
) -> Result<(), String> {
    let file = File::open(zip_path)
        .map_err(|e| format!("Failed opening archive {}: {e}", zip_path.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|e| format!("Failed reading ZIP {}: {e}", zip_path.display()))?;

    let mut loader_9: Option<Vec<u8>> = None;
    let mut loader_7: Option<Vec<u8>> = None;
    let mut support_files: Vec<(String, Vec<u8>)> = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry #{i}: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let norm = entry.name().replace('\\', "/");
        if norm.starts_with('/') || norm.split('/').any(|s| s == ".." || s == ".") {
            continue;
        }

        let candidate_rel = if norm.starts_with("_pico/") {
            norm.clone()
        } else if !norm.contains('/') {
            format!("_pico/{norm}")
        } else {
            continue;
        };

        if !is_allowlisted_pico_zip_entry(&candidate_rel) {
            continue;
        }
        validate_rel_path(&candidate_rel).map_err(|e| e.message)?;

        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("Failed reading archive entry {}: {e}", entry.name()))?;

        if candidate_rel == "_pico/picoLoader9.bin" {
            loader_9 = Some(buf);
        } else if candidate_rel == "_pico/picoLoader7.bin" {
            loader_7 = Some(buf);
        } else {
            support_files.push((candidate_rel, buf));
        }
    }

    let bytes_9 = loader_9.ok_or_else(|| {
        format!(
            "Pico-Loader archive {} is missing picoLoader9.bin.",
            zip_path.display()
        )
    })?;
    let bytes_7 = loader_7.ok_or_else(|| {
        format!(
            "Pico-Loader archive {} is missing picoLoader7.bin.",
            zip_path.display()
        )
    })?;

    // Validate incoming pair BEFORE touching /_pico/ or support list binaries.
    parse_pico_loader_images(&bytes_9, &bytes_7).map_err(|e| {
        format!(
            "Pico-Loader archive {} failed image header verification: {}",
            zip_path.display(),
            e.message
        )
    })?;

    let _guard = VolumeWriteGuard::acquire(card_path)?;

    // Coordinate core loader pair swap first; support files are snapshotted & rolled back if any write fails.
    let mut prev_support: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    for (rel, _) in &support_files {
        let abs = card_path.join(rel);
        let prev = match fs::symlink_metadata(&abs) {
            Ok(meta) if !meta.file_type().is_symlink() && meta.is_file() => Some(
                fs::read(&abs)
                    .map_err(|e| format!("Failed reading existing {}: {e}", abs.display()))?,
            ),
            Ok(_) => {
                return Err(format!(
                    "Existing support path {} is not a regular file.",
                    abs.display()
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("Failed inspecting {}: {e}", abs.display())),
        };
        prev_support.push((abs, prev));
    }

    install_pico_loader_binaries_tx_inner(card_path, pack_id, &bytes_9, &bytes_7)?;

    for (rel, bytes) in support_files {
        if let Err(err) = atomic_write_bytes(&card_path.join(&rel), &bytes) {
            for (abs, prev_opt) in prev_support {
                if let Some(old) = prev_opt {
                    let _ = atomic_write_bytes(&abs, &old);
                } else {
                    let _ = fs::remove_file(&abs);
                }
            }
            return Err(err);
        }
    }
    Ok(())
}

async fn ensure_pico_loader_runtime(
    cache_dir: &Path,
    card_path: &Path,
    target: DeviceTarget,
) -> Result<(), String> {
    if card_path.join("_pico/picoLoader7.bin").is_file()
        && card_path.join("_pico/picoLoader9.bin").is_file()
    {
        return Ok(());
    }

    let (id, asset_name) = match target {
        DeviceTarget::DspicoSd | DeviceTarget::DspicoUf2 => {
            ("pico_loader_dspico", "Pico_Loader_DSPICO.zip")
        }
        DeviceTarget::M3dsReal => ("pico_loader_m3ds", "Pico_Loader_M3DS.zip"),
        DeviceTarget::Ace3dsR4ils => ("pico_loader_ace3ds", "Pico_Loader_ACE3DS.zip"),
        DeviceTarget::DsttiDemon | DeviceTarget::DsttiClone | DeviceTarget::SupercardDsone => {
            ("pico_loader_dstt", "Pico_Loader_DSTT.zip")
        }
        DeviceTarget::R4idsCn | DeviceTarget::Acekard2i | DeviceTarget::Bl2ckClone => {
            ("pico_loader_ak2", "Pico_Loader_AK2.zip")
        }
        DeviceTarget::R4Original => ("pico_loader_r4", "Pico_Loader_R4.zip"),
        DeviceTarget::M3iZeroG003 => ("pico_loader_g003", "Pico_Loader_G003.zip"),
        DeviceTarget::EzflashParallel => ("pico_loader_ezp", "Pico_Loader_EZP.zip"),
        _ => ("pico_loader_dspico", "Pico_Loader_DSPICO.zip"),
    };

    let client = build_client()?;
    let art = fetch_pico_loader_asset(&client, cache_dir, id, asset_name).await?;
    let zip_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
    install_pico_loader_zip_to_card(&zip_path, card_path, id)
}

async fn ensure_m3_pico_boot_shims(
    cache_dir: &Path,
    card_path: &Path,
) -> Result<(), String> {
    if card_path.join("SYSTEM/g6dsload.eng").is_file() {
        return Ok(());
    }

    let client = build_client()?;
    let art = download_and_cache(
        &client,
        cache_dir,
        "pico_m3_package",
        "latest",
        "pico_package_M3DS.zip",
        "https://mirrors.flashcarts.net/pico-builds/pico_package_M3DS.zip",
    )
    .await?;
    let zip_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);

    extract_zip_filtered(&zip_path, card_path, |name| {
        if matches!(
            name,
            "SYSTEM/g6dsload.eng"
                | "SYSTEM/g6dsload.gb"
                | "SYSTEM/g6dsload.jp"
                | "SYSTEM/g6dsload.1"
                | "_ds_menu.sys"
                | "boot.eng"
                | "boot.gb"
                | "boot.jp"
                | "loader.eng"
        ) {
            Some(name.to_string())
        } else {
            None
        }
    })
}

pub fn get_shell_catalog(target: DeviceTarget) -> Vec<CatalogShellSpec> {
    builtin_shell_catalog(target)
}

pub fn detect_local_aura_lite_build() -> Option<String> {
    let workspace_parent = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf());
    let candidates = [
        workspace_parent
            .as_ref()
            .map(|p| p.join("aura-lite/LAUNCHER.nds")),
        workspace_parent
            .as_ref()
            .map(|p| p.join("sakura-infinite/LAUNCHER.nds")),
        Some(PathBuf::from(
            "/Users/abel.santos/Downloads/DEV PROJECTS/ds-ecosystem/aura-lite/LAUNCHER.nds",
        )),
    ];
    for cand in candidates.into_iter().flatten() {
        if cand.is_file() {
            return Some(cand.display().to_string());
        }
    }
    None
}

pub fn detect_local_sakura_build() -> Option<String> {
    detect_local_aura_lite_build()
}

fn ensure_switcher_supported(target: DeviceTarget) -> Result<(), String> {
    if target_supports_lumen_switcher(target) {
        return Ok(());
    }
    match target {
        DeviceTarget::Nintendo3ds => Err(
            "Lumen Switcher is only for DS flashcart microSD cards — internal Nintendo 3DS SD cards boot Luma3DS and Aura instead."
                .into(),
        ),
        DeviceTarget::DspicoUf2 => Err(
            "Lumen Switcher cannot be installed to an RP2040 USB bootloader volume (RPI-RP2)."
                .into(),
        ),
        DeviceTarget::Unknown => Err(
            "Select a supported DS flashcart target before configuring Lumen Switcher.".into(),
        ),
        _ => unreachable!(),
    }
}

pub fn inspect_switcher(card_path: &Path, target: DeviceTarget) -> Result<SwitcherStatus, String> {
    core_inspect_switcher(card_path, target).map_err(|e| e.message)
}

pub async fn install_switcher_bootloader(
    cache_dir: &Path,
    card_path: &Path,
    target: DeviceTarget,
    ensure_pico_loader: bool,
) -> Result<SwitcherStatus, String> {
    ensure_switcher_supported(target)?;
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    verify_embedded_switcher_artifact()?;
    if ensure_pico_loader {
        ensure_pico_loader_runtime(cache_dir, card_path, target).await?;
        if target == DeviceTarget::M3dsReal {
            ensure_m3_pico_boot_shims(cache_dir, card_path).await?;
        }
    }

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let boot_rel = boot_entry_rel_path(target);
    let boot_abs = card_path.join(boot_rel);
    let mut cfg = load_or_default_config(card_path)?;

    // Preserve any existing non-switcher launcher non-destructively AND version any existing boot file!
    if boot_abs.is_file()
        && let Ok(existing_bytes) = fs::read(&boot_abs)
        && !contains_switcher_marker(&existing_bytes)
        && existing_bytes.len() >= 512
    {
        let backup_rel = "_switcher/shells/previous-boot/boot.nds";
        let backup_abs = card_path.join(backup_rel);
        if !backup_abs.is_file() {
            atomic_write_bytes(&backup_abs, &existing_bytes)?;
        }
        if !cfg.shells.iter().any(|s| s.id == "previous-boot") {
            let entry = ShellEntry {
                id: "previous-boot".into(),
                name: "Previous Launcher".into(),
                version: "preserved".into(),
                family: ShellFamily::Custom,
                nds_path: format!("/{backup_rel}"),
                loader_dir: "/_pico".into(),
                hotkey: BootHotkey::None,
                enabled: true,
                notes: format!("Auto-preserved from /{boot_rel}"),
                installed_at: Some(unix_now()),
            };
            if cfg.default_id.is_none() {
                cfg.default_id = Some(entry.id.clone());
            }
            cfg.shells.push(entry);
        }
    }

    version_existing_boot_file(card_path, boot_rel, EMBEDDED_SWITCHER_NDS)?;
    atomic_write_bytes(&boot_abs, EMBEDDED_SWITCHER_NDS)?;
    save_config_disk(card_path, &mut cfg)?;
    core_inspect_switcher(card_path, target).map_err(|e| e.message)
}

#[allow(clippy::too_many_arguments)]
pub fn add_local_shell(
    card_path: &Path,
    target: DeviceTarget,
    local_nds_path: &Path,
    name: String,
    version: String,
    family: ShellFamily,
    loader_dir: String,
    hotkey: BootHotkey,
    set_default: bool,
) -> Result<SwitcherStatus, String> {
    ensure_switcher_supported(target)?;
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    if !local_nds_path.is_file() {
        return Err(format!(
            "Selected .nds file does not exist: {}",
            local_nds_path.display()
        ));
    }
    let meta = fs::metadata(local_nds_path)
        .map_err(|e| format!("Failed inspecting {}: {e}", local_nds_path.display()))?;
    if meta.len() < 512 || meta.len() > 64 * 1024 * 1024 {
        return Err("Selected file size is outside valid .nds bounds (512 B .. 64 MiB).".into());
    }
    let bytes = fs::read(local_nds_path)
        .map_err(|e| format!("Failed reading {}: {e}", local_nds_path.display()))?;

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let mut cfg = load_or_default_config(card_path)?;
    let display_name = if name.trim().is_empty() {
        local_nds_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom Shell")
            .to_string()
    } else {
        name.trim().to_string()
    };
    let clean_ver = if version.trim().is_empty() {
        "local".to_string()
    } else {
        version.trim().to_string()
    };
    let id = make_unique_shell_id(&cfg, &display_name, &clean_ver)?;
    let dest_rel = format!("_switcher/shells/{id}/boot.nds");
    atomic_write_bytes(&card_path.join(&dest_rel), &bytes)?;

    let clean_loader = if loader_dir.trim().is_empty() {
        "/_pico".to_string()
    } else {
        loader_dir.trim().to_string()
    };

    let entry = ShellEntry {
        id: id.clone(),
        name: display_name,
        version: clean_ver,
        family,
        nds_path: format!("/{dest_rel}"),
        loader_dir: clean_loader,
        hotkey,
        enabled: true,
        notes: local_nds_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string(),
        installed_at: Some(unix_now()),
    };

    cfg.shells.push(entry);
    if set_default || cfg.default_id.is_none() {
        cfg.default_id = Some(id);
    }
    save_config_disk(card_path, &mut cfg)?;
    core_inspect_switcher(card_path, target).map_err(|e| e.message)
}

#[allow(clippy::too_many_arguments)]
pub async fn add_community_shell(
    cache_dir: &Path,
    card_path: &Path,
    target: DeviceTarget,
    catalog_id: String,
    custom_version: Option<String>,
    hotkey: BootHotkey,
    set_default: bool,
) -> Result<SwitcherStatus, String> {
    ensure_switcher_supported(target)?;
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }

    if catalog_id == "ysmenu" && is_ysmenu_brick_risk(target) {
        return Err(
            "Blocked for brick safety: RetroGameFan YSMenu permanently bricks this flashcart family."
                .into(),
        );
    }
    if catalog_id == "m3_sakura"
        && !matches!(target, DeviceTarget::M3dsReal | DeviceTarget::M3iZeroG003)
    {
        return Err(
            "Original M3 Sakura 1.49a only runs on M3DS Real / M3i Zero hardware — choose Aura Lite instead!"
                .into(),
        );
    }

    ensure_pico_loader_runtime(cache_dir, card_path, target).await?;

    let client = build_client()?;
    let (family, default_name, version_tag, staged_nds_bytes, notes) = match catalog_id.as_str() {
        "aura_lite" | "sakura_infinite" => {
            let local_path = detect_local_aura_lite_build().ok_or_else(|| {
                "Local aura-lite/LAUNCHER.nds was not found on disk — use 'Import Custom .nds' to select your built LAUNCHER.nds.".to_string()
            })?;
            let bytes = fs::read(&local_path)
                .map_err(|e| format!("Failed reading Aura Lite build {local_path}: {e}"))?;
            if let Some(repo_root) = Path::new(&local_path).parent()
                && repo_root.join("_pico/themes").is_dir()
            {
                let _guard = VolumeWriteGuard::acquire(card_path)?;
                copy_extracted_tree(repo_root, "_pico/themes", card_path, "_pico/themes")?;
            }
            (
                ShellFamily::AuraLite,
                "Aura Lite".to_string(),
                custom_version.unwrap_or_else(|| "1.0.0".into()),
                bytes,
                "Built from aura-lite workspace".to_string(),
            )
        }
        "pico_launcher" => {
            let rel = fetch_latest_release(&client, "LNH-team/pico-launcher").await?;
            let asset = rel
                .assets
                .iter()
                .find(|a| a.name == "Pico_Launcher.zip" || a.name.ends_with(".zip"))
                .ok_or_else(|| "Could not find Pico_Launcher.zip in LNH-team/pico-launcher".to_string())?;
            let art = download_and_cache(
                &client,
                cache_dir,
                "pico_launcher",
                &rel.tag_name,
                &asset.name,
                &asset.browser_download_url,
            )
            .await?;
            let zip_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
            let mut extracted_nds: Option<Vec<u8>> = None;
            {
                let file = File::open(&zip_path)
                    .map_err(|e| format!("Failed opening {}: {e}", zip_path.display()))?;
                let mut archive = ZipArchive::new(file)
                    .map_err(|e| format!("Failed reading ZIP: {e}"))?;
                for i in 0..archive.len() {
                    let mut entry = archive.by_index(i).map_err(|e| format!("{e}"))?;
                    let norm = entry.name().replace('\\', "/");
                    if !entry.is_dir() && norm.to_ascii_lowercase().ends_with(".nds") {
                        let mut b = Vec::new();
                        entry.read_to_end(&mut b).map_err(|e| format!("{e}"))?;
                        extracted_nds = Some(b);
                        break;
                    }
                }
            }
            {
                let _guard = VolumeWriteGuard::acquire(card_path)?;
                extract_zip_filtered(&zip_path, card_path, |name| {
                    if name.starts_with("_pico/themes/") && !card_path.join(name).exists() {
                        Some(name.to_string())
                    } else {
                        None
                    }
                })?;
            }
            let nds = extracted_nds.ok_or_else(|| "No .nds found inside Pico_Launcher.zip".to_string())?;
            (
                ShellFamily::PicoLauncher,
                "Pico-Launcher".to_string(),
                custom_version.unwrap_or_else(|| rel.tag_name.clone()),
                nds,
                format!("LNH-team/pico-launcher {}", rel.tag_name),
            )
        }
        "akmenu_next" => {
            let art = fetch_akmenu_next_asset_by_id(
                &client,
                cache_dir,
                "akmenu_next",
                "akmenu-next-flashcart.zip",
            )
            .await?;
            let zip_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
            let mut extracted_nds: Option<Vec<u8>> = None;
            {
                let file = File::open(&zip_path)
                    .map_err(|e| format!("Failed opening {}: {e}", zip_path.display()))?;
                let mut archive = ZipArchive::new(file)
                    .map_err(|e| format!("Failed reading ZIP: {e}"))?;
                for i in 0..archive.len() {
                    let mut entry = archive.by_index(i).map_err(|e| format!("{e}"))?;
                    let lower = entry.name().to_ascii_lowercase();
                    if !entry.is_dir()
                        && (lower == "boot.nds" || lower == "_picoboot.nds" || lower.ends_with("/boot.nds"))
                    {
                        let mut b = Vec::new();
                        entry.read_to_end(&mut b).map_err(|e| format!("{e}"))?;
                        extracted_nds = Some(b);
                        break;
                    }
                }
            }
            {
                let _guard = VolumeWriteGuard::acquire(card_path)?;
                extract_zip_filtered(&zip_path, card_path, |name| {
                    if name.starts_with("_nds/akmenunext/") {
                        Some(name.to_string())
                    } else {
                        None
                    }
                })?;
            }
            let nds = extracted_nds.ok_or_else(|| "No boot.nds found in akmenu-next-flashcart.zip".to_string())?;
            (
                ShellFamily::AkmenuNext,
                "AKMenu-Next".to_string(),
                custom_version.unwrap_or_else(|| art.version_tag.clone()),
                nds,
                format!("coderkei/akmenu-next {}", art.version_tag),
            )
        }
        "ysmenu" => {
            let asset_name = if matches!(target, DeviceTarget::M3dsReal) {
                "iTouchDS_YSMenu_7.06.zip"
            } else {
                "DEMON_YSMenu_7.06.zip"
            };
            let art = fetch_sanrax_ysmenu_asset(&client, cache_dir, "ysmenu_switcher", asset_name).await?;
            let zip_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
            let mut extracted_nds: Option<Vec<u8>> = None;
            {
                let file = File::open(&zip_path)
                    .map_err(|e| format!("Failed opening {}: {e}", zip_path.display()))?;
                let mut archive = ZipArchive::new(file)
                    .map_err(|e| format!("Failed reading ZIP: {e}"))?;
                for i in 0..archive.len() {
                    let mut entry = archive.by_index(i).map_err(|e| format!("{e}"))?;
                    let lower = entry.name().to_ascii_lowercase();
                    if !entry.is_dir()
                        && (lower.ends_with("ysmenu.nds") || lower.ends_with(".nds"))
                    {
                        let mut b = Vec::new();
                        entry.read_to_end(&mut b).map_err(|e| format!("{e}"))?;
                        extracted_nds = Some(b);
                        break;
                    }
                }
            }
            {
                let _guard = VolumeWriteGuard::acquire(card_path)?;
                extract_zip_filtered(&zip_path, card_path, |name| {
                    if name.starts_with("TTMenu/") {
                        Some(name.to_string())
                    } else {
                        None
                    }
                })?;
            }
            let nds = extracted_nds.ok_or_else(|| format!("No YSMenu.nds found inside {asset_name}"))?;
            (
                ShellFamily::Ysmenu,
                "YSMenu".to_string(),
                custom_version.unwrap_or_else(|| "7.06".into()),
                nds,
                "RetroGameFan YSMenu".to_string(),
            )
        }
        "twilight_menu" => {
            let rel = fetch_latest_release(&client, "DS-Homebrew/TWiLightMenu").await?;
            let asset = rel
                .assets
                .iter()
                .find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.contains("flashcard") && (lower.ends_with(".7z") || lower.ends_with(".zip"))
                })
                .ok_or_else(|| "Could not find TWiLightMenu-Flashcard archive".to_string())?;
            let art = download_and_cache(
                &client,
                cache_dir,
                "twilight_menu",
                &rel.tag_name,
                &asset.name,
                &asset.browser_download_url,
            )
            .await?;
            let archive_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
            let tmp_dir = cache_dir.join("_extract_twilight");
            extract_7z_to_temp(&archive_path, &tmp_dir)?;
            let boot_nds = find_first_matching_file(&tmp_dir, &|n| n == "boot.nds")
                .ok_or_else(|| "Could not locate BOOT.NDS in TWiLight Menu++ archive".to_string())?;
            let nds_bytes = fs::read(&boot_nds)
                .map_err(|e| format!("Failed reading TWiLight BOOT.NDS: {e}"))?;
            {
                let _guard = VolumeWriteGuard::acquire(card_path)?;
                copy_extracted_tree(&tmp_dir, "_nds/TWiLightMenu", card_path, "_nds/TWiLightMenu")?;
            }
            let _ = fs::remove_dir_all(&tmp_dir);
            (
                ShellFamily::TwilightMenu,
                "TWiLight Menu++".to_string(),
                custom_version.unwrap_or_else(|| rel.tag_name.clone()),
                nds_bytes,
                format!("DS-Homebrew {}", rel.tag_name),
            )
        }
        "godmode9i" => {
            let rel = fetch_latest_release(&client, "DS-Homebrew/GodMode9i").await?;
            let asset = rel
                .assets
                .iter()
                .find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".7z") || lower.ends_with(".zip") || lower.ends_with(".nds")
                })
                .ok_or_else(|| "Could not find GodMode9i release asset".to_string())?;
            let art = download_and_cache(
                &client,
                cache_dir,
                "godmode9i",
                &rel.tag_name,
                &asset.name,
                &asset.browser_download_url,
            )
            .await?;
            let archive_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
            let nds_bytes = if asset.name.to_ascii_lowercase().ends_with(".nds") {
                fs::read(&archive_path).map_err(|e| format!("{e}"))?
            } else {
                let tmp_dir = cache_dir.join("_extract_gm9i");
                extract_7z_to_temp(&archive_path, &tmp_dir)?;
                let gm9 = find_first_matching_file(&tmp_dir, &|n| n.ends_with("godmode9i.nds") || n.ends_with(".nds"))
                    .ok_or_else(|| "Could not locate GodMode9i.nds in archive".to_string())?;
                let b = fs::read(&gm9).map_err(|e| format!("{e}"))?;
                let _ = fs::remove_dir_all(&tmp_dir);
                b
            };
            (
                ShellFamily::Godmode9i,
                "GodMode9i".to_string(),
                custom_version.unwrap_or_else(|| rel.tag_name.clone()),
                nds_bytes,
                format!("DS-Homebrew {}", rel.tag_name),
            )
        }
        "m3_sakura" => {
            let art = download_and_cache(
                &client,
                cache_dir,
                "m3_sakura",
                "1.49a",
                "m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
                "https://archive.flashcarts.net/m3adapter.com/m3adapter.com_GMP-Z003_Sakura_1.49a.zip",
            )
            .await?;
            let zip_path = cached_artifact_path(cache_dir, &art.id, &art.version_tag, &art.filename);
            let _guard = VolumeWriteGuard::acquire(card_path)?;
            extract_zip_filtered(&zip_path, card_path, |name| {
                if name.starts_with("SYSTEM/") {
                    Some(name.to_string())
                } else {
                    None
                }
            })?;
            return Err("M3 Sakura /SYSTEM firmware was staged cleanly onto your card. Original M3 Sakura 1.49a uses M3 hardware /SYSTEM/g6dsload.eng rather than a chainloadable .nds — use Aura Lite inside Lumen or the Dual-Boot plan in Overview to boot original Sakura.".into());
        }
        _ => return Err(format!("Unknown catalog shell '{catalog_id}'")),
    };

    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let mut cfg = load_or_default_config(card_path)?;
    let id = make_unique_shell_id(&cfg, &default_name, &version_tag)?;
    let dest_rel = format!("_switcher/shells/{id}/boot.nds");
    atomic_write_bytes(&card_path.join(&dest_rel), &staged_nds_bytes)?;

    let entry = ShellEntry {
        id: id.clone(),
        name: default_name,
        version: version_tag,
        family,
        nds_path: format!("/{dest_rel}"),
        loader_dir: "/_pico".into(),
        hotkey,
        enabled: true,
        notes,
        installed_at: Some(unix_now()),
    };

    cfg.shells.push(entry);
    if set_default || cfg.default_id.is_none() {
        cfg.default_id = Some(id);
    }
    save_config_disk(card_path, &mut cfg)?;
    core_inspect_switcher(card_path, target).map_err(|e| e.message)
}

pub fn save_switcher_config(
    card_path: &Path,
    target: DeviceTarget,
    mut config: SwitcherConfig,
) -> Result<SwitcherStatus, String> {
    ensure_switcher_supported(target)?;
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    save_config_disk(card_path, &mut config)?;
    core_inspect_switcher(card_path, target).map_err(|e| e.message)
}

pub fn remove_shell(
    card_path: &Path,
    target: DeviceTarget,
    shell_id: &str,
) -> Result<SwitcherStatus, String> {
    ensure_switcher_supported(target)?;
    if !card_path.is_dir() {
        return Err(format!("SD card folder not found: {}", card_path.display()));
    }
    let clean_id = sanitize_shell_id(shell_id).map_err(|e| e.message)?;
    let _guard = VolumeWriteGuard::acquire(card_path)?;
    let mut cfg = load_or_default_config(card_path)?;
    cfg.shells.retain(|s| s.id != clean_id);
    if cfg.default_id.as_deref() == Some(clean_id.as_str()) {
        cfg.default_id = None;
    }
    if cfg.last_booted_id.as_deref() == Some(clean_id.as_str()) {
        cfg.last_booted_id = None;
    }

    let managed_dir = card_path.join("_switcher/shells").join(&clean_id);
    if managed_dir.is_dir() {
        fs::remove_dir_all(&managed_dir)
            .map_err(|e| format!("Failed removing shell folder {}: {e}", managed_dir.display()))?;
    }

    save_config_disk(card_path, &mut cfg)?;
    core_inspect_switcher(card_path, target).map_err(|e| e.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_lens_core::{PLE1_MAGIC, PLOAD_ARM7_VRAM_BASE};
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    fn make_loader7_bytes(entry_point: u32, api_version: u16) -> Vec<u8> {
        let mut buf = vec![0x44u8; 2048];
        buf[0x00..0x04].copy_from_slice(&entry_point.to_le_bytes());
        buf[0x0A..0x0C].copy_from_slice(&api_version.to_le_bytes());
        buf[0x480..0x484].copy_from_slice(&PLE1_MAGIC.to_le_bytes());
        buf
    }

    #[test]
    fn embedded_lumen_switcher_matches_manifest_sha256_and_size() {
        let manifest = verify_embedded_switcher_artifact()
            .expect("embedded LUMEN_SWITCHER.nds must match packs/lumen/manifest.json");
        assert_eq!(manifest.artifact, "LUMEN_SWITCHER.nds");
        assert_eq!(manifest.source_repo, "lumen");
        assert_eq!(manifest.protocol_version, 2);
        assert_eq!(manifest.source_head.len(), 40);
        assert_eq!(manifest.aura_core_head.len(), 40);
        assert_eq!(EMBEDDED_SWITCHER_NDS.len() as u64, manifest.size_bytes);
        assert_eq!(sha256_hex(EMBEDDED_SWITCHER_NDS), manifest.sha256);
    }

    #[test]
    fn pico_loader_zip_extraction_routes_through_v2_tx_and_versions_existing_boot_file() {
        let dir = tempdir().unwrap();
        let card = dir.path().join("card");
        fs::create_dir_all(card.join("_pico/sub")).unwrap();
        fs::write(card.join("_pico/settings.json"), b"{\"keep\":true}").unwrap();
        fs::write(card.join("_pico/legit.bak"), b"keep-bak").unwrap();
        fs::write(card.join("_pico/sub/extra.part"), b"keep-part").unwrap();

        let old_boot = vec![0x7Au8; 1024];
        fs::write(card.join("_picoboot.nds"), &old_boot).unwrap();

        let loader9 = vec![0x33u8; 1024];
        let loader7 = make_loader7_bytes(PLOAD_ARM7_VRAM_BASE + 0x500, 4);
        let zip_path = dir.path().join("Pico_Loader_DSPICO.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("picoLoader9.bin", opts).unwrap();
            zip.write_all(&loader9).unwrap();
            zip.start_file("picoLoader7.bin", opts).unwrap();
            zip.write_all(&loader7).unwrap();
            zip.start_file("aplist.bin", opts).unwrap();
            zip.write_all(b"APLIST").unwrap();
            zip.finish().unwrap();
        }

        install_pico_loader_zip_to_card(&zip_path, &card, "pico_loader_dspico").unwrap();
        assert_eq!(fs::read(card.join("_pico/picoLoader9.bin")).unwrap(), loader9);
        assert_eq!(fs::read(card.join("_pico/picoLoader7.bin")).unwrap(), loader7);
        assert_eq!(fs::read(card.join("_pico/aplist.bin")).unwrap(), b"APLIST");
        assert_eq!(fs::read(card.join("_pico/settings.json")).unwrap(), b"{\"keep\":true}");
        assert_eq!(fs::read(card.join("_pico/legit.bak")).unwrap(), b"keep-bak");
        assert_eq!(fs::read(card.join("_pico/sub/extra.part")).unwrap(), b"keep-part");
        assert!(!card.join("_lumen/.pico_swap.json").exists());
        assert!(!card.join("_lumen/.pico_tx").exists());

        // Versioning existing _picoboot.nds before replacement
        let new_boot = vec![0x8Bu8; 1024];
        let backup_rel = version_existing_boot_file(&card, "_picoboot.nds", &new_boot)
            .unwrap()
            .expect("expected boot backup path");
        assert!(backup_rel.starts_with("_lumen/backups/boot_"));
        assert!(backup_rel.ends_with("/_picoboot.nds"));
        assert_eq!(fs::read(card.join(&backup_rel)).unwrap(), old_boot);
    }

    #[test]
    fn p1_15_zip_install_rejects_non_allowlisted_pico_files_and_bad_pair_before_writing_support() {
        let dir = tempdir().unwrap();
        let card = dir.path().join("card");
        fs::create_dir_all(card.join("_pico")).unwrap();
        fs::write(card.join("_pico/settings.json"), b"USER_SETTINGS").unwrap();
        fs::write(card.join("_pico/aplist.bin"), b"OLD_APLIST").unwrap();

        // 1. Archive with valid loaders + non-allowlisted _pico/settings.json -> only allowlisted files applied
        let loader9 = vec![0x44u8; 1024];
        let loader7 = make_loader7_bytes(PLOAD_ARM7_VRAM_BASE + 0x500, 4);
        let good_zip = dir.path().join("good.zip");
        {
            let file = File::create(&good_zip).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("_pico/picoLoader9.bin", opts).unwrap();
            zip.write_all(&loader9).unwrap();
            zip.start_file("_pico/picoLoader7.bin", opts).unwrap();
            zip.write_all(&loader7).unwrap();
            zip.start_file("_pico/settings.json", opts).unwrap();
            zip.write_all(b"OVERWRITE_ATTEMPT").unwrap();
            zip.start_file("_pico/evil.bin", opts).unwrap();
            zip.write_all(b"EVIL").unwrap();
            zip.finish().unwrap();
        }
        install_pico_loader_zip_to_card(&good_zip, &card, "dspico").unwrap();
        assert_eq!(fs::read(card.join("_pico/settings.json")).unwrap(), b"USER_SETTINGS");
        assert!(!card.join("_pico/evil.bin").exists());

        // 2. Archive with corrupt/blank ARM9 + new aplist.bin -> fails BEFORE mutating _pico/aplist.bin!
        let bad_zip = dir.path().join("bad.zip");
        {
            let file = File::create(&bad_zip).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zip.start_file("picoLoader9.bin", opts).unwrap();
            zip.write_all(&vec![0xFFu8; 1024]).unwrap();
            zip.start_file("picoLoader7.bin", opts).unwrap();
            zip.write_all(&loader7).unwrap();
            zip.start_file("aplist.bin", opts).unwrap();
            zip.write_all(b"NEW_APLIST_MUST_NOT_APPLY").unwrap();
            zip.finish().unwrap();
        }
        assert!(install_pico_loader_zip_to_card(&bad_zip, &card, "bad").is_err());
        assert_eq!(fs::read(card.join("_pico/aplist.bin")).unwrap(), b"OLD_APLIST");
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ProvenanceInventory {
        schema_version: u32,
        embedded_binaries: Vec<EmbeddedBinaryProvenance>,
        external_downloads: Vec<ExternalDownloadProvenance>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct EmbeddedBinaryProvenance {
        id: String,
        path: String,
        sha256: String,
        size_bytes: u64,
        origin: String,
        modifications: String,
        license: String,
        linkage: String,
        notice_file: String,
        notice_requirement: String,
        gpl_source_obligation: String,
        source_offer: Option<String>,
        provenance_status: String,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ExternalDownloadProvenance {
        id: String,
        #[serde(default)]
        artifact_ids: Vec<String>,
        origin: String,
        license: String,
        linkage: String,
        notice_requirement: String,
        gpl_source_obligation: String,
        provenance_status: String,
    }

    fn collect_pack_binaries_recursive(
        root: &Path,
        dir: &Path,
        out: &mut Vec<(String, PathBuf)>,
    ) {
        const BINARY_EXTS: &[&str] = &["nds", "bin", "cia", "3dsx", "firm", "uf2"];
        let entries = fs::read_dir(dir).expect("packs directory must be readable");
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_pack_binaries_recursive(root, &path, out);
            } else if path.is_file() {
                let is_binary = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| BINARY_EXTS.contains(&ext.to_ascii_lowercase().as_str()));
                if is_binary {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.push((rel, path));
                }
            }
        }
    }

    #[test]
    fn packs_provenance_accounts_for_all_embedded_binaries_and_flags_unknown_origins() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("aura-lens root must exist");
        let packs_dir = repo_root.join("packs");
        let provenance_path = packs_dir.join("PROVENANCE.json");
        let raw = fs::read_to_string(&provenance_path)
            .expect("packs/PROVENANCE.json must exist and be readable");
        let provenance: ProvenanceInventory =
            serde_json::from_str(&raw).expect("packs/PROVENANCE.json must be valid JSON");
        assert_eq!(provenance.schema_version, 1);

        let mut disk_binaries = Vec::new();
        collect_pack_binaries_recursive(&packs_dir, &packs_dir, &mut disk_binaries);
        disk_binaries.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(
            disk_binaries.iter().any(|(rel, _)| rel == "lumen/LUMEN_SWITCHER.nds"),
            "expected embedded lumen/LUMEN_SWITCHER.nds under packs/"
        );

        let mut embedded_by_path = std::collections::BTreeMap::new();
        for entry in &provenance.embedded_binaries {
            assert!(!entry.id.trim().is_empty(), "embedded id must not be empty");
            assert!(!entry.origin.trim().is_empty(), "embedded origin must not be empty");
            assert!(!entry.license.trim().is_empty(), "embedded license must not be empty");
            assert!(
                !entry.modifications.trim().is_empty(),
                "embedded modifications must not be empty"
            );
            assert_eq!(entry.linkage, "embedded-binary");
            assert!(
                !entry.notice_file.trim().is_empty(),
                "embedded noticeFile must not be empty"
            );
            assert!(
                repo_root.join(&entry.notice_file).is_file(),
                "embedded noticeFile '{}' must exist",
                entry.notice_file
            );
            assert!(
                !entry.notice_requirement.trim().is_empty(),
                "embedded noticeRequirement must not be empty"
            );
            assert!(
                !entry.gpl_source_obligation.trim().is_empty(),
                "embedded gplSourceObligation must not be empty"
            );
            assert!(
                matches!(
                    entry.provenance_status.as_str(),
                    "verified-open-source" | "review-required"
                ),
                "unexpected provenanceStatus '{}' for {}",
                entry.provenance_status,
                entry.id
            );
            if entry.license.to_ascii_uppercase().starts_with("GPL") {
                assert!(
                    entry
                        .source_offer
                        .as_deref()
                        .is_some_and(|s| !s.trim().is_empty()),
                    "GPL-licensed embedded binary '{}' must include a corresponding sourceOffer",
                    entry.path
                );
            }
            assert!(
                embedded_by_path.insert(entry.path.clone(), entry).is_none(),
                "duplicate embedded path '{}' in PROVENANCE.json",
                entry.path
            );
        }

        for (rel, abs_path) in &disk_binaries {
            let entry = embedded_by_path.remove(rel).unwrap_or_else(|| {
                panic!("embedded binary packs/{rel} is missing from packs/PROVENANCE.json")
            });
            let bytes = fs::read(abs_path).unwrap();
            assert_eq!(
                entry.size_bytes,
                bytes.len() as u64,
                "sizeBytes mismatch for packs/{rel}"
            );
            assert_eq!(
                entry.sha256.to_ascii_lowercase(),
                sha256_hex(&bytes),
                "sha256 mismatch for packs/{rel}"
            );
        }
        assert!(
            embedded_by_path.is_empty(),
            "PROVENANCE.json lists embedded binaries not present on disk: {:?}",
            embedded_by_path.keys().collect::<Vec<_>>()
        );

        assert!(!provenance.external_downloads.is_empty());
        let mut seen_ids = std::collections::BTreeSet::new();
        let mut covered_artifact_ids = std::collections::BTreeSet::new();
        let mut flagged_review_ids = std::collections::BTreeSet::new();

        for ext in &provenance.external_downloads {
            assert!(!ext.id.trim().is_empty(), "external id must not be empty");
            assert!(
                seen_ids.insert(ext.id.clone()),
                "duplicate external download id '{}'",
                ext.id
            );
            assert!(
                !ext.origin.trim().is_empty(),
                "external origin must not be empty for {}",
                ext.id
            );
            assert!(
                !ext.license.trim().is_empty(),
                "external license must not be empty for {}",
                ext.id
            );
            assert_eq!(ext.linkage, "external-user-download");
            assert!(
                !ext.notice_requirement.trim().is_empty(),
                "external noticeRequirement must not be empty for {}",
                ext.id
            );
            assert!(
                !ext.gpl_source_obligation.trim().is_empty(),
                "external gplSourceObligation must not be empty for {}",
                ext.id
            );
            assert!(
                matches!(
                    ext.provenance_status.as_str(),
                    "verified-open-source" | "review-required"
                ),
                "unexpected provenanceStatus '{}' for {}",
                ext.provenance_status,
                ext.id
            );
            if ext.provenance_status == "review-required" {
                flagged_review_ids.insert(ext.id.as_str());
            }
            covered_artifact_ids.insert(ext.id.clone());
            for aid in &ext.artifact_ids {
                covered_artifact_ids.insert(aid.clone());
            }
        }

        // Closed-source / unknown-source external redistributions must be explicitly flagged.
        for expected_flagged in [
            "ysmenu",
            "r4imenu",
            "m3_sakura",
            "wood_r4",
            "akaio",
            "bl2ck",
            "supercard_eos",
            "cyclods_evolution",
            "edge_os",
            "stargate_kernel",
            "pico_package_mirrors",
        ] {
            assert!(
                flagged_review_ids.contains(expected_flagged),
                "expected '{expected_flagged}' to be flagged as provenanceStatus = review-required"
            );
        }

        // Every upstream_sources[].id across packs/*.json must be accounted for in PROVENANCE.json.
        for entry in fs::read_dir(&packs_dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && path.file_name().and_then(|n| n.to_str()) != Some("PROVENANCE.json")
            {
                let pack_raw = fs::read_to_string(&path).unwrap();
                let val: serde_json::Value = serde_json::from_str(&pack_raw).unwrap();
                if let Some(sources) = val.get("upstream_sources").and_then(|v| v.as_array()) {
                    for src in sources {
                        let id = src
                            .get("id")
                            .and_then(|v| v.as_str())
                            .expect("upstream_sources entry must have string id");
                        assert!(
                            covered_artifact_ids.contains(id),
                            "upstream source '{id}' in {} is missing from packs/PROVENANCE.json",
                            path.display()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn switcher_write_ops_reject_nintendo_3ds_uf2_and_unknown_without_touching_card() {
        let dir = tempdir().unwrap();
        let card = dir.path().join("n3ds_sd");
        let cache = dir.path().join("cache");
        fs::create_dir_all(card.join("Nintendo 3DS")).unwrap();
        fs::create_dir_all(&cache).unwrap();

        let fake_nds = dir.path().join("custom.nds");
        fs::write(&fake_nds, vec![0xAAu8; 1024]).unwrap();

        let rt = tokio::runtime::Runtime::new().unwrap();
        for blocked in [
            DeviceTarget::Nintendo3ds,
            DeviceTarget::DspicoUf2,
            DeviceTarget::Unknown,
        ] {
            let install_err = rt
                .block_on(install_switcher_bootloader(&cache, &card, blocked, false))
                .expect_err("install_switcher_bootloader must reject non-flashcart target");
            assert!(!install_err.is_empty());

            let save_err = save_switcher_config(&card, blocked, SwitcherConfig::default())
                .expect_err("save_switcher_config must reject non-flashcart target");
            assert!(!save_err.is_empty());

            let add_err = add_local_shell(
                &card,
                blocked,
                &fake_nds,
                "Test".into(),
                "1.0".into(),
                ShellFamily::Custom,
                "/_pico".into(),
                BootHotkey::None,
                false,
            )
            .expect_err("add_local_shell must reject non-flashcart target");
            assert!(!add_err.is_empty());
        }

        assert!(!card.join("boot.nds").exists());
        assert!(!card.join("_picoboot.nds").exists());
        assert!(!card.join("_switcher").exists());
    }
}
