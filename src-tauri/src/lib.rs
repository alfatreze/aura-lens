#![forbid(unsafe_code)]

mod batches;
mod ds;
mod support;

use aura_lens_core::{
    BootHotkey, CardReport, CatalogShellSpec, ConsoleCheckInput, ConsoleModel,
    DeviceTarget, MigrationPhaseId, MigrationPlan, PackBundle, PicoLoaderInventory,
    ProfilesInventory, Region, ResolvedArtifact, SaveBackupInventory, SaveRestorePreview,
    ShellFamily, SwitcherConfig, SwitcherStatus, UserProfile, browse_card as core_browse_card,
    build_migration_plan as core_build_plan, builtin_3ds_pack, builtin_packs,
    inspect_card_for_target as core_inspect_card_for_target,
    inspect_pico_loaders as core_inspect_pico_loaders,
    inspect_profiles as core_inspect_profiles, list_save_backups as core_list_save_backups,
    preview_save_restore as core_preview_save_restore, validate_editable_config_path,
};
use aura_lens_ops::{console_saves, homebrew};
use aura_lens_ops::artwork::{
    ArtCompileReport, ArtCompileRequest, SyncBoxArtReport, compile_dual_target_art,
    sync_sd_box_art as ops_sync_sd_box_art,
};
use aura_lens_ops::executor::{
    BackupMode, BackupReport, ConfigSaveReport, ExecuteConfirmation, ExecutionReport,
    ProgressEvent, backup_card, execute_plan, resume_backup_card,
    save_config_file as executor_save_config,
};
use aura_lens_ops::github::{
    UpstreamCheckResult, check_and_fetch_upstream_for_target,
    stage_local_uf2 as host_stage_local_uf2,
};
use aura_lens_ops::health::{
    AppleDoubleSweepReport, CardHealthReport, SaveExportReport,
    export_save_snapshot as ops_export_save_snapshot,
    inspect_card_health as ops_inspect_card_health, sweep_apple_double as ops_sweep_apple_double,
};
use aura_lens_ops::loaders::switch_active_pico_loader as ops_switch_active_pico_loader;
use aura_lens_ops::memories::{
    ScreenshotGalleryReport, ScreenshotPullReport,
    list_rosalina_screenshots as ops_list_rosalina_screenshots,
    pull_screenshots_to_mac as ops_pull_screenshots_to_mac,
};
use aura_lens_ops::playcard::{PlayCardExportReport, export_library_play_card_png};
use aura_lens_ops::profiles::{
    SaveTransferReport, create_profile as ops_create_profile, delete_profile as ops_delete_profile,
    resolve_quarantined_save as ops_resolve_quarantined_save,
    transfer_ds_save_between_profiles as ops_transfer_ds_save_between_profiles,
    update_profile as ops_update_profile,
};
use aura_lens_ops::push::{
    self, AuraStageReport, Discovered3ds, PushReport, ThreeDsSoftwareStatus,
};
use aura_lens_ops::switcher;
use aura_lens_ops::volumes::{
    VolumeInfo, eject_volume as os_eject_volume, list_volumes as os_list_volumes,
    reveal_in_finder as os_reveal_in_finder,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ActiveVolumeJobInfo {
    volume_key: String,
    operation: String,
    started_unix: u64,
    timed_out: bool,
}

#[derive(Default, Clone)]
struct ActiveVolumeJobs {
    inner: Arc<Mutex<HashMap<String, ActiveVolumeJobInfo>>>,
}

struct VolumeJobReleaseGuard {
    jobs: Arc<Mutex<HashMap<String, ActiveVolumeJobInfo>>>,
    volume_key: String,
}

impl Drop for VolumeJobReleaseGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = self.jobs.lock() {
            map.remove(&self.volume_key);
        }
    }
}

fn canonical_volume_key(card_path: &str) -> String {
    let trimmed = card_path.trim();
    std::fs::canonicalize(trimmed)
        .unwrap_or_else(|_| PathBuf::from(trimmed))
        .display()
        .to_string()
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn acquire_volume_job(
    state: &tauri::State<'_, ActiveVolumeJobs>,
    card_path: &str,
    operation: &str,
) -> Result<VolumeJobReleaseGuard, String> {
    let key = canonical_volume_key(card_path);
    let mut map = state
        .inner
        .lock()
        .map_err(|_| "Volume job tracker lock poisoned".to_string())?;
    if let Some(existing) = map.get(&key) {
        let status = if existing.timed_out {
            "timed_out"
        } else {
            "running"
        };
        return Err(format!(
            "UNRESOLVED_SD_JOB:{}:{status}:An SD operation ('{}') is still active on '{}'. Wait for it to exit before starting another operation or ejecting.",
            existing.operation, existing.operation, card_path
        ));
    }
    map.insert(
        key.clone(),
        ActiveVolumeJobInfo {
            volume_key: key.clone(),
            operation: operation.to_string(),
            started_unix: unix_now_secs(),
            timed_out: false,
        },
    );
    Ok(VolumeJobReleaseGuard {
        jobs: Arc::clone(&state.inner),
        volume_key: key,
    })
}

fn mark_volume_job_timed_out(state: &tauri::State<'_, ActiveVolumeJobs>, card_path: &str) {
    let key = canonical_volume_key(card_path);
    if let Ok(mut map) = state.inner.lock()
        && let Some(entry) = map.get_mut(&key)
    {
        entry.timed_out = true;
    }
}

async fn run_tracked_blocking_job<T, F>(
    state: &tauri::State<'_, ActiveVolumeJobs>,
    card_path: &str,
    operation: &'static str,
    timeout_secs: Option<u64>,
    work: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let started = std::time::Instant::now();
    let guard = match acquire_volume_job(state, card_path, operation) {
        Ok(guard) => guard,
        Err(e) => return support::finish(operation, started, Err(e)),
    };
    let mut task = tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        work()
    });
    let result = match timeout_secs {
        Some(secs) => match tokio::time::timeout(Duration::from_secs(secs), &mut task).await {
            Ok(Ok(res)) => res,
            Ok(Err(e)) => Err(format!("{operation} task panicked: {e}")),
            Err(_) => {
                mark_volume_job_timed_out(state, card_path);
                Err(format!(
                    "UNRESOLVED_SD_JOB:{operation}:timed_out:Timed out waiting for '{operation}' on '{card_path}'. The SD writer thread may still be running; wait until it completes before retrying or ejecting."
                ))
            }
        },
        None => match task.await {
            Ok(res) => res,
            Err(e) => Err(format!("{operation} task panicked: {e}")),
        },
    };
    support::finish(operation, started, result)
}

async fn run_tracked_async_job<T, Fut>(
    state: &tauri::State<'_, ActiveVolumeJobs>,
    card_path: &str,
    operation: &'static str,
    timeout_secs: Option<u64>,
    fut: Fut,
) -> Result<T, String>
where
    T: Send + 'static,
    Fut: Future<Output = Result<T, String>> + Send + 'static,
{
    let started = std::time::Instant::now();
    let guard = match acquire_volume_job(state, card_path, operation) {
        Ok(guard) => guard,
        Err(e) => return support::finish(operation, started, Err(e)),
    };
    let mut task = tauri::async_runtime::spawn(async move {
        let _guard = guard;
        fut.await
    });
    let result = match timeout_secs {
        Some(secs) => match tokio::time::timeout(Duration::from_secs(secs), &mut task).await {
            Ok(Ok(res)) => res,
            Ok(Err(e)) => Err(format!("{operation} task panicked: {e}")),
            Err(_) => {
                mark_volume_job_timed_out(state, card_path);
                Err(format!(
                    "UNRESOLVED_SD_JOB:{operation}:timed_out:Timed out waiting for '{operation}' on '{card_path}'. The SD writer task may still be running; wait until it completes before retrying or ejecting."
                ))
            }
        },
        None => match task.await {
            Ok(res) => res,
            Err(e) => Err(format!("{operation} task panicked: {e}")),
        },
    };
    support::finish(operation, started, result)
}

#[tauri::command]
fn get_active_volume_job(
    state: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<Option<ActiveVolumeJobInfo>, String> {
    let key = canonical_volume_key(&card_path);
    let map = state
        .inner
        .lock()
        .map_err(|_| "Volume job tracker lock poisoned".to_string())?;
    Ok(map.get(&key).cloned())
}

fn app_cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("Failed resolving app cache dir: {e}"))?
        .join("downloads");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed creating cache directory: {e}"))?;
    Ok(dir)
}

fn app_journal_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed resolving app data dir: {e}"))?
        .join("journals");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed creating journal directory: {e}"))?;
    Ok(dir)
}

#[tauri::command]
fn get_builtin_pack() -> PackBundle {
    builtin_3ds_pack()
}

#[tauri::command]
fn get_builtin_packs() -> Vec<PackBundle> {
    builtin_packs()
}

#[tauri::command]
async fn list_volumes() -> Result<Vec<VolumeInfo>, String> {
    let task = tauri::async_runtime::spawn_blocking(os_list_volumes);
    match tokio::time::timeout(Duration::from_secs(10), task).await {
        Ok(Ok(volumes)) => Ok(volumes),
        Ok(Err(e)) => Err(format!("Volume scan task panicked: {e}")),
        Err(_) => Err(
            "Timed out listing mounted volumes — an SD card or external drive may be unresponsive in macOS. Try unplugging and re-inserting the SD card, then click Refresh."
                .into(),
        ),
    }
}

#[tauri::command]
async fn inspect_card(
    card_path: String,
    target_override: Option<DeviceTarget>,
) -> Result<CardReport, String> {
    let path_for_err = card_path.clone();
    let task = tauri::async_runtime::spawn_blocking(move || {
        core_inspect_card_for_target(Path::new(&card_path), target_override).map_err(|e| e.message)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Card inspection task panicked: {e}")),
        Err(_) => Err(format!(
            "Timed out scanning '{path_for_err}' — the SD card reader may be stalled or unresponsive. Try unplugging and re-inserting the SD card, then click Re-scan."
        )),
    }
}

#[tauri::command]
async fn sync_players(app:AppHandle,jobs:tauri::State<'_,ActiveVolumeJobs>,connection:console_saves::sync::Connection,selection:Option<console_saves::sync::Selection>,approval:Option<console_saves::sync::Approval>)->Result<console_saves::sync::Pair,String>{
    let journal=app_journal_dir(&app)?;
    let lite=connection.lite.clone();
    let aura=acquire_volume_job(&jobs,&connection.aura,"sync_players")?;
    run_tracked_blocking_job(&jobs,&lite,"sync_players",None,move||{
        let _guard=aura;
        console_saves::sync::run(connection,selection,approval,&journal)
    }).await
}

#[derive(Default)]
struct PendingApp(Mutex<Option<homebrew::Review>>);

#[tauri::command]
async fn community_apps(app: AppHandle, force: bool) -> Result<homebrew::Catalog, String> {
    homebrew::catalog(&app_cache_dir(&app)?, force).await
}

#[tauri::command]
async fn community_page(app: AppHandle, slug: String) -> Result<(), String> {
    homebrew::open_page(&app_cache_dir(&app)?, &slug)
}

#[tauri::command]
async fn shortcut_scan(card_path: String, target: DeviceTarget, wifi: Option<String>) -> Result<homebrew::ShortcutScan, String> {
    tauri::async_runtime::spawn_blocking(move || homebrew::shortcut_scan(Path::new(&card_path), target, wifi))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn homebrew_presence(card_path:String,wifi:Option<String>)->Result<homebrew::Presence,String>{
    tauri::async_runtime::spawn_blocking(move||homebrew::presence(Path::new(&card_path),wifi)).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn review_homebrew(
    app: AppHandle, jobs: tauri::State<'_, ActiveVolumeJobs>, pending: tauri::State<'_, PendingApp>,
    card_path: String, slug: String, file: String, model: ConsoleModel, wifi:Option<String>,expected_id:Option<String>,
) -> Result<serde_json::Value, String> {
    let cache = app_cache_dir(&app)?;
    let root = PathBuf::from(&card_path);
    let review = run_tracked_async_job(&jobs, &card_path, "review_homebrew", None, async move {
        tokio::time::timeout(Duration::from_secs(90), homebrew::prepare(&cache, &root, &slug, &file, model, wifi,expected_id))
            .await.map_err(|_| "Download timed out. Try again.")?
    }).await?;
    let result = serde_json::to_value(&review).map_err(|e| e.to_string())?;
    *pending.0.lock().map_err(|_| "Release review unavailable")? = Some(review);
    Ok(result)
}

#[tauri::command]
async fn apply_homebrew(
    app: AppHandle, jobs: tauri::State<'_, ActiveVolumeJobs>, pending: tauri::State<'_, PendingApp>,
    card_path: String, token: String,
) -> Result<Option<String>, String> {
    let journal = app_journal_dir(&app)?;
    let root = PathBuf::from(&card_path);
    let review = pending.0.lock().map_err(|_| "Release review unavailable")?
        .take().ok_or("Check the release again.")?;
    run_tracked_blocking_job(&jobs, &card_path, "apply_homebrew", None, move || {
        review.apply(&root, &token, &journal)
    }).await
}

#[tauri::command]
async fn check_3ds_software_status(card_path: String) -> Result<ThreeDsSoftwareStatus, String> {
    push::check_3ds_software_status(Path::new(&card_path)).await
}

#[tauri::command]
async fn check_upstream_releases(
    app: AppHandle,
    target: Option<DeviceTarget>,
    phase: Option<MigrationPhaseId>,
    region: Region,
    model: ConsoleModel,
    firmware: Option<String>,
) -> Result<UpstreamCheckResult, String> {
    let cache = app_cache_dir(&app)?;
    check_and_fetch_upstream_for_target(
        &cache,
        target.unwrap_or(DeviceTarget::Nintendo3ds),
        phase,
        region,
        model,
        firmware.as_deref(),
    )
    .await
}

#[tauri::command]
async fn stage_local_uf2(app: AppHandle, local_path: String) -> Result<ResolvedArtifact, String> {
    let cache = app_cache_dir(&app)?;
    let task = tauri::async_runtime::spawn_blocking(move || {
        host_stage_local_uf2(&cache, Path::new(&local_path))
    });
    match tokio::time::timeout(Duration::from_secs(10), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("UF2 staging task panicked: {e}")),
        Err(_) => Err("Timed out validating local UF2 file.".into()),
    }
}

#[tauri::command]
fn build_migration_plan(
    report: CardReport,
    console_check: ConsoleCheckInput,
    phase: MigrationPhaseId,
    artifacts: BTreeMap<String, ResolvedArtifact>,
    include_cleanup: bool,
) -> Result<MigrationPlan, String> {
    core_build_plan(&report, &console_check, phase, &artifacts, include_cleanup)
        .map_err(|e| e.message)
}

#[tauri::command]
async fn run_backup_card(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    dest_dir: String,
    mode: BackupMode,
) -> Result<BackupReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "backup_card", None, move || {
        backup_card(
            Path::new(&card_for_work),
            Path::new(&dest_dir),
            mode,
            |ev: ProgressEvent| {
                let _ = app.emit("aura-lens://progress", ev);
            },
        )
    })
    .await
}

#[tauri::command]
async fn run_resume_backup_card(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    backup_dir: String,
    mode: BackupMode,
) -> Result<BackupReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "resume_backup_card", None, move || {
        resume_backup_card(
            Path::new(&card_for_work),
            Path::new(&backup_dir),
            mode,
            |ev: ProgressEvent| {
                let _ = app.emit("aura-lens://progress", ev);
            },
        )
    })
    .await
}

#[tauri::command]
async fn run_execute_plan(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    plan: MigrationPlan,
    artifacts: BTreeMap<String, ResolvedArtifact>,
    confirm_writes: bool,
    confirm_deletes: bool,
) -> Result<ExecutionReport, String> {
    let cache = app_cache_dir(&app)?;
    let journal = app_journal_dir(&app)?;
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "execute_plan", None, move || {
        execute_plan(
            Path::new(&card_for_work),
            &plan,
            &artifacts,
            &cache,
            &journal,
            ExecuteConfirmation {
                confirm_writes,
                confirm_deletes,
            },
            |ev: ProgressEvent| {
                let _ = app.emit("aura-lens://progress", ev);
            },
        )
    })
    .await
}

#[tauri::command]
async fn eject_volume(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    path: String,
) -> Result<String, String> {
    let key = canonical_volume_key(&path);
    {
        let map = jobs
            .inner
            .lock()
            .map_err(|_| "Volume job tracker lock poisoned".to_string())?;
        if let Some(existing) = map.get(&key) {
            let status = if existing.timed_out {
                "timed_out"
            } else {
                "running"
            };
            return Err(format!(
                "UNRESOLVED_SD_JOB:{}:{status}:Cannot eject '{path}' while SD operation '{}' is still active.",
                existing.operation, existing.operation
            ));
        }
    }
    let path_for_err = path.clone();
    let task = tauri::async_runtime::spawn_blocking(move || os_eject_volume(&path));
    match tokio::time::timeout(Duration::from_secs(20), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Eject task panicked: {e}")),
        Err(_) => Err(format!(
            "Timed out waiting for macOS to eject '{path_for_err}'. Check if Finder or another app is still using the SD card."
        )),
    }
}

#[tauri::command]
async fn eshop_cover(app:AppHandle, code:String)->Result<String,String>{
    aura_lens_ops::details::eshop_cover(&app_cache_dir(&app)?,&code).await
}

#[tauri::command]
async fn game_details(app:AppHandle,system:String,code:String,tid:String)->Result<serde_json::Value,String>{
    aura_lens_ops::details::details(&app_cache_dir(&app)?,&system,&code,&tid).await
}
#[tauri::command]
async fn game_picture(app:AppHandle,url:String)->Result<String,String>{
    aura_lens_ops::details::picture(&app_cache_dir(&app)?,&url).await
}
#[tauri::command]
async fn display_cover(app: AppHandle, system: String, code: String) -> Result<Option<String>, String> {
    let cache = app_cache_dir(&app)?;
    aura_lens_ops::display_art::display_cover(&cache, &system, &code).await
}

#[tauri::command]
async fn browse_card(card_path: String) -> Result<aura_lens_ops::library::LibraryInventory, String> {
    let path_for_err = card_path.clone();
    let task = tauri::async_runtime::spawn_blocking(move || {
        let root = Path::new(&card_path);
        core_browse_card(root)
            .map(|base| aura_lens_ops::library::enrich(root, base))
            .map_err(|e| e.message)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Browse task panicked: {e}")),
        Err(_) => Err(format!(
            "Timed out browsing '{path_for_err}' — the SD card reader may be stalled."
        )),
    }
}

#[tauri::command]
async fn read_config_file(card_path: String, rel_path: String) -> Result<String, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        validate_editable_config_path(&rel_path).map_err(|e| e.message)?;
        let path = aura_lens_ops::executor::resolve_confined_card_path(
            Path::new(&card_path),
            &rel_path,
        )?;
        let meta = std::fs::metadata(&path)
            .map_err(|e| format!("Failed reading config {rel_path}: {e}"))?;
        if meta.len() > 256 * 1024 {
            return Err(format!("Config file {rel_path} exceeds 256 KiB limit."));
        }
        std::fs::read_to_string(&path)
            .map_err(|e| format!("Failed reading UTF-8 config {rel_path}: {e}"))
    });
    match tokio::time::timeout(Duration::from_secs(10), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Read config task panicked: {e}")),
        Err(_) => Err("Timed out reading config file from SD card.".into()),
    }
}

#[tauri::command]
async fn save_config_file(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    rel_path: String,
    content: String,
) -> Result<ConfigSaveReport, String> {
    let journal = app_journal_dir(&app)?;
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "save_config_file", Some(15), move || {
        executor_save_config(Path::new(&card_for_work), &rel_path, &content, &journal)
    })
    .await
}

#[tauri::command]
async fn inspect_switcher(card_path: String, target: DeviceTarget) -> Result<SwitcherStatus, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        switcher::inspect_switcher(Path::new(&card_path), target)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Switcher inspect task panicked: {e}")),
        Err(_) => Err("Timed out inspecting multi-shell switcher on SD card.".into()),
    }
}

#[tauri::command]
fn get_shell_catalog(target: DeviceTarget) -> Vec<CatalogShellSpec> {
    switcher::get_shell_catalog(target)
}

#[tauri::command]
fn detect_local_sakura_build() -> Option<String> {
    switcher::detect_local_sakura_build()
}

#[tauri::command]
async fn install_switcher_bootloader(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target: DeviceTarget,
    ensure_pico_loader: bool,
) -> Result<SwitcherStatus, String> {
    let cache = app_cache_dir(&app)?;
    let card_for_work = card_path.clone();
    run_tracked_async_job(
        &jobs,
        &card_path,
        "install_switcher_bootloader",
        None,
        async move {
            switcher::install_switcher_bootloader(
                &cache,
                Path::new(&card_for_work),
                target,
                ensure_pico_loader,
            )
            .await
        },
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn add_community_shell(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target: DeviceTarget,
    catalog_id: String,
    custom_version: Option<String>,
    hotkey: BootHotkey,
    set_default: bool,
) -> Result<SwitcherStatus, String> {
    let cache = app_cache_dir(&app)?;
    let card_for_work = card_path.clone();
    run_tracked_async_job(&jobs, &card_path, "add_community_shell", None, async move {
        switcher::add_community_shell(
            &cache,
            Path::new(&card_for_work),
            target,
            catalog_id,
            custom_version,
            hotkey,
            set_default,
        )
        .await
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn add_local_shell(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target: DeviceTarget,
    local_nds_path: String,
    name: String,
    version: String,
    family: ShellFamily,
    loader_dir: String,
    hotkey: BootHotkey,
    set_default: bool,
) -> Result<SwitcherStatus, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "add_local_shell", Some(30), move || {
        switcher::add_local_shell(
            Path::new(&card_for_work),
            target,
            Path::new(&local_nds_path),
            name,
            version,
            family,
            loader_dir,
            hotkey,
            set_default,
        )
    })
    .await
}

#[tauri::command]
async fn save_switcher_config(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target: DeviceTarget,
    config: SwitcherConfig,
) -> Result<SwitcherStatus, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "save_switcher_config", Some(10), move || {
        switcher::save_switcher_config(Path::new(&card_for_work), target, config)
    })
    .await
}

#[tauri::command]
async fn remove_shell(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target: DeviceTarget,
    shell_id: String,
) -> Result<SwitcherStatus, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "remove_shell", Some(15), move || {
        switcher::remove_shell(Path::new(&card_for_work), target, &shell_id)
    })
    .await
}

#[tauri::command]
async fn inspect_pico_loaders(card_path: String) -> Result<PicoLoaderInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        core_inspect_pico_loaders(Path::new(&card_path)).map_err(|e| e.message)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Pico-Loader inspect task panicked: {e}")),
        Err(_) => Err("Timed out inspecting Pico-Loader packs on SD card.".into()),
    }
}

#[tauri::command]
async fn switch_pico_loader(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    pack_id: String,
) -> Result<PicoLoaderInventory, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "switch_pico_loader", Some(20), move || {
        ops_switch_active_pico_loader(Path::new(&card_for_work), &pack_id)
    })
    .await
}

#[tauri::command]
async fn push_file_to_3ds(
    app: AppHandle,
    host_port: String,
    pairing_code: String,
    file_path: String,
) -> Result<PushReport, String> {
    let started = std::time::Instant::now();
    let task = tauri::async_runtime::spawn_blocking(move || {
        push::push_file_to_3ds(
            &host_port,
            &pairing_code,
            Path::new(&file_path),
            |done, total| {
                let _ = app.emit(
                    "aura-lens://progress",
                    ProgressEvent {
                        kind: "push".into(),
                        current: done,
                        total,
                        label: file_path.clone(),
                        bytes_done: done,
                        bytes_total: total,
                        file_bytes_done: done,
                        file_bytes_total: total,
                        speed_bytes_per_sec: 0,
                        eta_seconds: None,
                    },
                );
            },
        )
    });
    let result = match tokio::time::timeout(Duration::from_secs(180), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Push task panicked: {e}")),
        Err(_) => Err("Timed out pushing file to Aura on 3DS.".into()),
    };
    support::finish("air_sync", started, result)
}

#[tauri::command]
async fn preview_transfer(path: String) -> Result<push::TransferPreview, String> {
    tauri::async_runtime::spawn_blocking(move || push::preview_transfer(Path::new(&path)))
        .await
        .map_err(|e| format!("Could not check the selected file. {e}"))?
}

#[tauri::command]
fn validate_effect_pack(path: String) -> Result<push::EffectPackValidation, String> {
    push::validate_effect_pack_path(Path::new(&path))
}

#[tauri::command]
async fn push_effect_pack_to_3ds(
    app: AppHandle,
    host_port: String,
    pairing_code: String,
    effect_path: String,
) -> Result<Vec<PushReport>, String> {
    let started = std::time::Instant::now();
    let task = tauri::async_runtime::spawn_blocking(move || {
        push::push_effect_pack_v2(
            &host_port,
            &pairing_code,
            Path::new(&effect_path),
            |done, total| {
                let _ = app.emit(
                    "aura-lens://progress",
                    ProgressEvent {
                        kind: "push".into(),
                        current: done,
                        total,
                        label: effect_path.clone(),
                        bytes_done: done,
                        bytes_total: total,
                        file_bytes_done: done,
                        file_bytes_total: total,
                        speed_bytes_per_sec: 0,
                        eta_seconds: None,
                    },
                );
            },
        )
    });
    let result = match tokio::time::timeout(Duration::from_secs(180), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Effect pack push panicked: {e}")),
        Err(_) => Err("Timed out pushing Backdrop FX pack to Aura on 3DS.".into()),
    };
    support::finish("air_sync_effect", started, result)
}

#[tauri::command]
async fn discover_3ds_receivers() -> Result<Vec<Discovered3ds>, String> {
    let started = std::time::Instant::now();
    let task = tauri::async_runtime::spawn_blocking(|| {
        push::discover_3ds_receivers(Duration::from_millis(1200))
    });
    let result = match tokio::time::timeout(Duration::from_secs(5), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("UDP discovery panicked: {e}")),
        Err(_) => Err("Timed out scanning LAN for Aura 3DS receivers.".into()),
    };
    support::finish("air_sync_discovery", started, result)
}

#[tauri::command]
fn detect_local_aura_3ds_build() -> Option<(Option<String>, Option<String>)> {
    push::detect_local_aura_3ds_build()
}

#[tauri::command]
async fn stage_aura_3ds_to_sd(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<AuraStageReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "stage_aura_3ds_to_sd", Some(20), move || {
        push::stage_aura_3ds_to_sd(Path::new(&card_for_work))
    })
    .await
}

#[tauri::command]
async fn inspect_card_health(card_path: String) -> Result<CardHealthReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_inspect_card_health(Path::new(&card_path))
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Card health check panicked: {e}")),
        Err(_) => Err("Timed out inspecting SD card health.".into()),
    }
}

#[tauri::command]
async fn sweep_apple_double(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    dry_run: bool,
) -> Result<AppleDoubleSweepReport, String> {
    if dry_run {
        let task = tauri::async_runtime::spawn_blocking(move || {
            ops_sweep_apple_double(Path::new(&card_path), true)
        });
        return match tokio::time::timeout(Duration::from_secs(20), task).await {
            Ok(Ok(res)) => res,
            Ok(Err(e)) => Err(format!("AppleDouble sweep panicked: {e}")),
            Err(_) => Err("Timed out sweeping ._* metadata files.".into()),
        };
    }
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "sweep_apple_double", Some(20), move || {
        ops_sweep_apple_double(Path::new(&card_for_work), false)
    })
    .await
}

#[tauri::command]
async fn scan_console_saves(card_path: Option<PathBuf>, address: Option<String>) -> Result<Vec<console_saves::Save>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        console_saves::scan(card_path.as_deref(), address.as_deref())
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn copy_console_saves(card_path: Option<PathBuf>, address: Option<String>, paths: Vec<String>, dest: PathBuf) -> Result<console_saves::Receipt, String> {
    tauri::async_runtime::spawn_blocking(move || {
        console_saves::copy(card_path.as_deref(), address.as_deref(), &paths, &dest)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_save_backups(card_path: String) -> Result<SaveBackupInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        Ok::<_, String>(core_list_save_backups(Path::new(&card_path)))
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Save backup scan panicked: {e}")),
        Err(_) => Err("Timed out scanning Checkpoint/Aura save backups.".into()),
    }
}

#[tauri::command]
async fn preview_save_restore(
    card_path: String,
    snapshot_rel_path: String,
) -> Result<SaveRestorePreview, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        core_preview_save_restore(Path::new(&card_path), &snapshot_rel_path)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Save restore preview panicked: {e}")),
        Err(_) => Err("Timed out building dry-run save restore preview.".into()),
    }
}

#[tauri::command]
async fn export_save_snapshot(
    card_path: String,
    snapshot_rel_path: String,
    dest_dir: String,
) -> Result<SaveExportReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_export_save_snapshot(Path::new(&card_path), &snapshot_rel_path, Path::new(&dest_dir))
    });
    match tokio::time::timeout(Duration::from_secs(20), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Save export panicked: {e}")),
        Err(_) => Err("Timed out exporting save backup to Mac.".into()),
    }
}

#[tauri::command]
async fn compile_game_art(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    request: ArtCompileRequest,
) -> Result<ArtCompileReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_async_job(&jobs, &card_path, "compile_game_art", Some(30), async move {
        compile_dual_target_art(Path::new(&card_for_work), &request).await
    })
    .await
}

#[tauri::command]
async fn sync_sd_box_art(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<SyncBoxArtReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_async_job(&jobs, &card_path, "sync_sd_box_art", Some(300), async move {
        ops_sync_sd_box_art(Path::new(&card_for_work)).await
    })
    .await
}

#[tauri::command]
async fn list_rosalina_screenshots(card_path: String) -> Result<ScreenshotGalleryReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_list_rosalina_screenshots(Path::new(&card_path))
    });
    match tokio::time::timeout(Duration::from_secs(10), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Screenshot scan panicked: {e}")),
        Err(_) => Err("Timed out scanning Rosalina screenshots.".into()),
    }
}

#[tauri::command]
async fn pull_screenshots_to_mac(
    card_path: String,
    dest_dir: String,
) -> Result<ScreenshotPullReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_pull_screenshots_to_mac(Path::new(&card_path), Path::new(&dest_dir))
    });
    match tokio::time::timeout(Duration::from_secs(30), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Screenshot pull panicked: {e}")),
        Err(_) => Err("Timed out exporting Rosalina screenshots to Mac.".into()),
    }
}

#[tauri::command]
async fn export_library_play_card(
    card_path: String,
    output_png_path: String,
) -> Result<PlayCardExportReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        export_library_play_card_png(Path::new(&card_path), Path::new(&output_png_path))
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Play card exporter panicked: {e}")),
        Err(_) => Err("Timed out generating Library & Play Card PNG.".into()),
    }
}

#[tauri::command]
async fn inspect_profiles(card_path: String) -> Result<ProfilesInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        core_inspect_profiles(Path::new(&card_path)).map_err(|e| e.message)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Profiles inspect task panicked: {e}")),
        Err(_) => Err("Timed out inspecting multi-user profiles on SD card.".into()),
    }
}

#[tauri::command]
async fn create_profile(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    display_name: String,
    avatar_id: u8,
    pin_combo: String,
    theme_id: String,
    backdrop_fx_id: String,
) -> Result<ProfilesInventory, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "create_profile", Some(15), move || {
        ops_create_profile(
            Path::new(&card_for_work),
            &display_name,
            avatar_id,
            &pin_combo,
            &theme_id,
            &backdrop_fx_id,
        )
    })
    .await
}

#[tauri::command]
async fn update_profile(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    profile: UserProfile,
) -> Result<ProfilesInventory, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "update_profile", Some(15), move || {
        ops_update_profile(Path::new(&card_for_work), profile)
    })
    .await
}

#[tauri::command]
async fn delete_profile(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    uid8: String,
) -> Result<ProfilesInventory, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "delete_profile", Some(15), move || {
        ops_delete_profile(Path::new(&card_for_work), &uid8)
    })
    .await
}

#[tauri::command]
async fn transfer_profile_snapshot(
    jobs: tauri::State<'_, ActiveVolumeJobs>, card_path: String,
    from_uid: String, to_uid: String, title: String, moving: bool,
) -> Result<(), String> {
    let root = PathBuf::from(&card_path);
    run_tracked_blocking_job(&jobs, &card_path, "transfer_profile_snapshot", None, move || {
        aura_lens_ops::snapshots::transfer(&root, &from_uid, &to_uid, &title, moving)
    }).await
}

#[tauri::command]
async fn transfer_profile_ds_save(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    rom_rel_path: String,
    game_code: String,
    from_uid8: String,
    to_uid8: String,
    move_file: bool,
) -> Result<SaveTransferReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "transfer_profile_ds_save",
        Some(20),
        move || {
            ops_transfer_ds_save_between_profiles(
                Path::new(&card_for_work),
                &rom_rel_path,
                &game_code,
                &from_uid8,
                &to_uid8,
                move_file,
            )
        },
    )
    .await
}

#[tauri::command]
async fn resolve_quarantined_save(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    quarantine_dir_name: String,
    assigned_uid: String,
) -> Result<ProfilesInventory, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "resolve_quarantined_save",
        Some(20),
        move || {
            ops_resolve_quarantined_save(
                Path::new(&card_for_work),
                &quarantine_dir_name,
                &assigned_uid,
            )
        },
    )
    .await
}

#[tauri::command]
async fn reveal_in_finder(path: String) -> Result<(), String> {
    let task = tauri::async_runtime::spawn_blocking(move || os_reveal_in_finder(&path));
    match tokio::time::timeout(Duration::from_secs(5), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Reveal task panicked: {e}")),
        Err(_) => Err("Timed out revealing item in Finder.".into()),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(ActiveVolumeJobs::default())
        .manage(PendingApp::default())
        .manage(batches::Pending::default())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_builtin_pack,
            get_builtin_packs,
            list_volumes,
            inspect_card,
            sync_players, shortcut_scan, homebrew_presence, community_apps, community_page, review_homebrew, apply_homebrew,
            check_3ds_software_status,
            check_upstream_releases,
            stage_local_uf2,
            build_migration_plan,
            run_backup_card,
            run_resume_backup_card,
            run_execute_plan,
            eject_volume,
            get_active_volume_job,
            browse_card,
            display_cover, eshop_cover, game_details, game_picture,
            read_config_file,
            save_config_file,
            reveal_in_finder,
            inspect_switcher,
            get_shell_catalog,
            detect_local_sakura_build,
            install_switcher_bootloader,
            add_community_shell,
            add_local_shell,
            save_switcher_config,
            remove_shell,
            inspect_pico_loaders,
            switch_pico_loader,
            batches::review_games, batches::transfer_game,
            ds::ds_status, ds::ds_setup,
            support::support_snapshot, support::save_support_file,
            push_file_to_3ds,
            preview_transfer,
            validate_effect_pack,
            push_effect_pack_to_3ds,
            discover_3ds_receivers,
            detect_local_aura_3ds_build,
            stage_aura_3ds_to_sd,
            inspect_card_health,
            sweep_apple_double,
            scan_console_saves,
            copy_console_saves,
            list_save_backups,
            preview_save_restore,
            export_save_snapshot,
            compile_game_art,
            sync_sd_box_art,
            list_rosalina_screenshots,
            pull_screenshots_to_mac,
            export_library_play_card,
            inspect_profiles,
            create_profile,
            update_profile,
            delete_profile,
            transfer_profile_snapshot,
            transfer_profile_ds_save,
            resolve_quarantined_save,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aura Lens");
}
