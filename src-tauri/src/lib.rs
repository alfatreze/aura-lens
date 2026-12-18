#![forbid(unsafe_code)]

mod art_cache;
mod batches;
mod ds;
mod game_compatibility;
mod installations;
mod release;
mod save_history;
mod support;
mod versions;

use aura_lens_core::{
    BootHotkey, CardReport, CatalogShellSpec, ConsoleCheckInput, ConsoleModel, DeviceTarget,
    MigrationPhaseId, MigrationPlan, PackBundle, PicoLoaderInventory, ProfilesInventory, Region,
    ResolvedArtifact, SaveBackupInventory, SaveRestorePreview, ShellFamily, SwitcherConfig,
    SwitcherStatus, UserProfile, browse_card as core_browse_card,
    build_migration_plan as core_build_plan, builtin_3ds_pack, builtin_packs,
    inspect_card_for_target as core_inspect_card_for_target,
    inspect_pico_loaders as core_inspect_pico_loaders, list_save_backups as core_list_save_backups,
    preview_save_restore as core_preview_save_restore, validate_editable_config_path,
};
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
use aura_lens_ops::installation::{self, Event as InstallEvent, Kind, Phase, Route};
use aura_lens_ops::loaders::switch_active_pico_loader as ops_switch_active_pico_loader;
use aura_lens_ops::memories::{
    ScreenshotGalleryReport, ScreenshotPullReport,
    list_rosalina_screenshots as ops_list_rosalina_screenshots,
    pull_screenshots_to_mac as ops_pull_screenshots_to_mac,
};
use aura_lens_ops::playcard::{PlayCardExportReport, export_library_play_card_png};
use aura_lens_ops::profiles::{
    SaveTransferReport, create_profile as ops_create_profile, delete_profile as ops_delete_profile,
    transfer_ds_save_between_profiles as ops_transfer_ds_save_between_profiles,
    update_profile as ops_update_profile,
};
use aura_lens_ops::push::{
    self, AuraStageReport, Discovered3ds, PushReport, ThreeDsSoftwareStatus,
};
use aura_lens_ops::switcher;
use aura_lens_ops::volumes::{
    VolumeInfo, eject_selected as os_eject_volume, list_volumes as os_list_volumes,
    reveal_in_finder as os_reveal_in_finder,
};
use aura_lens_ops::{console_saves, homebrew, volumes};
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
    if card_path.starts_with("air:") {
        return card_path.to_owned();
    }
    let trimmed = card_path;
    std::fs::canonicalize(trimmed)
        .unwrap_or_else(|_| PathBuf::from(trimmed))
        .display()
        .to_string()
}

fn air_key(address: &str) -> String {
    // One writer per console across Secure Air Sync and Push, even when ports differ.
    format!(
        "air:{}",
        address
            .trim()
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    )
}

fn ds_bundle(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("ds"))
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn acquire_volume_job(
    state: &ActiveVolumeJobs,
    card_path: &str,
    operation: &str,
) -> Result<VolumeJobReleaseGuard, String> {
    let mut key = canonical_volume_key(card_path);
    let mut map = state
        .inner
        .lock()
        .map_err(|_| "Volume job tracker lock poisoned".to_string())?;
    let read = operation.starts_with("read_");
    let prefix = format!("read:{}:{key}:", key.len());
    if read
        && map
            .iter()
            .any(|(k, job)| k.starts_with(&prefix) && job.operation == operation && !job.timed_out)
    {
        return Err("This scan is already running. Wait for it to finish.".into());
    }
    if let Some(existing) = map
        .get(&key)
        .filter(|job| {
            !read
                || operation == "read_inspect_card"
                || job.operation == "eject_volume"
                || job.timed_out
        })
        .or_else(|| {
            map.iter()
                .find(|(k, job)| {
                    k.starts_with(&prefix)
                        && (operation == "eject_volume"
                            || job.timed_out
                            || (job.operation == "read_inspect_card"
                                && (!read || operation == "read_inspect_card"))
                            || job.operation == operation)
                })
                .map(|(_, job)| job)
        })
    {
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
    if read {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        key = format!(
            "{prefix}{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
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

fn mark_volume_job_timed_out(state: &ActiveVolumeJobs, card_path: &str) {
    let key = card_path;
    if let Ok(mut map) = state.inner.lock()
        && let Some(entry) = map.get_mut(key)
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
        Err(e) => return support::finish_at(operation, started, Err(e), card_path),
    };
    let locked_key = guard.volume_key.clone();
    let destination = card_path.to_string();
    let mut task = tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        if !destination.starts_with("air:")
            && !operation.starts_with("read_")
            && !matches!(
                operation,
                "eject_volume"
                    | "transfer_game"
                    | "sync_players"
                    | "backup_card"
                    | "resume_backup_card"
            )
        {
            volumes::require_review(Path::new(&destination), operation == "execute_plan")?;
        }
        work()
    });
    let result = match timeout_secs {
        Some(secs) => match tokio::time::timeout(Duration::from_secs(secs), &mut task).await {
            Ok(Ok(res)) => res,
            Ok(Err(e)) => Err(format!("{operation} task panicked: {e}")),
            Err(_) => {
                mark_volume_job_timed_out(state, &locked_key);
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
    support::finish_at(operation, started, result, card_path)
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
        Err(e) => return support::finish_at(operation, started, Err(e), card_path),
    };
    let locked_key = guard.volume_key.clone();
    let destination = card_path.to_string();
    let mut task = tauri::async_runtime::spawn(async move {
        let _guard = guard;
        if !destination.starts_with("air:")
            && !operation.starts_with("read_")
            && !matches!(
                operation,
                "eject_volume"
                    | "transfer_game"
                    | "sync_players"
                    | "backup_card"
                    | "resume_backup_card"
            )
        {
            volumes::require_review(Path::new(&destination), operation == "execute_plan")?;
        }
        fut.await
    });
    let result = match timeout_secs {
        Some(secs) => match tokio::time::timeout(Duration::from_secs(secs), &mut task).await {
            Ok(Ok(res)) => res,
            Ok(Err(e)) => Err(format!("{operation} task panicked: {e}")),
            Err(_) => {
                mark_volume_job_timed_out(state, &locked_key);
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
    support::finish_at(operation, started, result, card_path)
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
    let prefix = format!("read:{}:{key}:", key.len());
    Ok(map
        .get(&key)
        .or_else(|| {
            map.iter()
                .find(|(k, job)| k.starts_with(&prefix) && job.timed_out)
                .map(|(_, job)| job)
        })
        .cloned())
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
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target_override: Option<DeviceTarget>,
    expected_token: Option<String>,
) -> Result<CardReport, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(&jobs, &key, "read_inspect_card", Some(30), move || {
        if !Path::new(&card_path).is_absolute() {
            return Err("Select an absolute card path.".into());
        }
        let report = core_inspect_card_for_target(Path::new(&card_path), target_override)
            .map_err(|e| e.message)?;
        if expected_token
            .as_ref()
            .is_some_and(|t| t != &report.root_token)
        {
            return Err("Card changed. Refresh drives before continuing.".into());
        }
        if report.detected_target != DeviceTarget::Unknown || target_override.is_some() {
            volumes::bind_report(&report)?;
        }
        Ok(report)
    })
    .await
}

#[tauri::command]
async fn sync_players(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    connection: console_saves::sync::Connection,
    selection: Option<console_saves::sync::Selection>,
    approval: Option<console_saves::sync::Approval>,
) -> Result<console_saves::sync::Pair, String> {
    let journal = app_journal_dir(&app)?;
    let lite = connection.lite.clone();
    if !connection.wifi && canonical_volume_key(&lite) == canonical_volume_key(&connection.aura) {
        return Err("Select two different cards for profile sync.".into());
    }
    let key = if connection.wifi {
        air_key(&connection.aura)
    } else {
        connection.aura.clone()
    };
    let aura = acquire_volume_job(&jobs, &key, "sync_players")?;
    run_tracked_blocking_job(&jobs, &lite, "sync_players", None, move || {
        let _guard = aura;
        console_saves::sync::run(connection, selection, approval, &journal)
    })
    .await
}

#[derive(Default)]
struct PendingPlan(Mutex<Option<MigrationPlan>>);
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
async fn verify_air(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    address: String,
    key: String,
) -> Result<(aura_lens_core::ConsoleModel, u64, Option<u16>), String> {
    run_tracked_blocking_job(&jobs, &air_key(&address), "air_sync", None, move || {
        let key = zeroize::Zeroizing::new(key);
        let (reply, observation) = console_saves::verify_air(&address, &key)?;
        installations::bind(&app, &address, &key, observation);
        Ok(reply)
    })
    .await
}

#[tauri::command]
async fn shortcut_scan(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target: DeviceTarget,
    wifi: Option<String>,
    link_key: Option<String>,
) -> Result<homebrew::ShortcutScan, String> {
    let key = wifi
        .as_deref()
        .map(air_key)
        .unwrap_or_else(|| card_path.clone());
    run_tracked_blocking_job(
        &jobs,
        &key,
        if wifi.is_some() {
            "secure_shortcut_scan"
        } else {
            "read_shortcut_scan"
        },
        Some(30),
        move || homebrew::shortcut_scan(Path::new(&card_path), target, wifi, link_key.as_deref()),
    )
    .await
}

#[tauri::command]
async fn homebrew_presence(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    link_key: Option<String>,
    wifi: Option<String>,
) -> Result<homebrew::Presence, String> {
    let key = wifi
        .as_deref()
        .map(air_key)
        .unwrap_or_else(|| card_path.clone());
    run_tracked_blocking_job(
        &jobs,
        &key,
        if wifi.is_some() {
            "secure_homebrew_presence"
        } else {
            "read_homebrew_presence"
        },
        Some(30),
        move || homebrew::presence(Path::new(&card_path), wifi, link_key.as_deref()),
    )
    .await
}

#[tauri::command]
async fn review_homebrew(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    pending: tauri::State<'_, PendingApp>,
    card_path: String,
    link_key: Option<String>,
    slug: String,
    file: String,
    model: ConsoleModel,
    wifi: Option<String>,
    expected_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let cache = app_cache_dir(&app)?;
    let root = PathBuf::from(&card_path);
    let key = wifi.as_deref().map(air_key).unwrap_or(card_path);
    let review = run_tracked_async_job(&jobs, &key, "review_homebrew", None, async move {
        homebrew::prepare(
            &cache,
            &root,
            &slug,
            &file,
            model,
            wifi,
            expected_id,
            link_key.as_deref(),
        )
        .await
    })
    .await?;
    let result = serde_json::to_value(&review).map_err(|e| e.to_string())?;
    *pending.0.lock().map_err(|_| "Release review unavailable")? = Some(review);
    Ok(result)
}

#[tauri::command]
async fn apply_homebrew(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    pending: tauri::State<'_, PendingApp>,
    card_path: String,
    link_key: Option<String>,
    token: String,
) -> Result<Option<String>, String> {
    let journal = app_journal_dir(&app)?;
    let root = PathBuf::from(&card_path);
    let review = pending
        .0
        .lock()
        .map_err(|_| "Release review unavailable")?
        .take()
        .ok_or("Check the release again.")?;
    let key = review.wireless_address().map(air_key).unwrap_or(card_path);
    run_tracked_blocking_job(&jobs, &key, "apply_homebrew", None, move || {
        let wireless = review.wireless_scope();
        let (name, version, hash) = (
            review.repo.clone(),
            review.version.clone(),
            review.sha.clone(),
        );
        let installed = !review.recovery;
        let cia = review.path.to_ascii_lowercase().ends_with(".cia");
        let backup = review.apply(&root, &token, &journal, link_key.as_deref())?;
        if installed {
            let route = if wireless.is_some() {
                Route::Air
            } else {
                Route::Card
            };
            let scope = wireless.unwrap_or_else(|| installation::local_scope(&root));
            installations::log(
                &app,
                InstallEvent::new(
                    scope,
                    Kind::Homebrew,
                    route,
                    if cia { Phase::Delivered } else { Phase::Copied },
                    &name,
                    &version,
                    &hash,
                ),
            );
        }
        Ok(backup)
    })
    .await
}

#[tauri::command]
async fn check_3ds_software_status(
    app: AppHandle,
    card_path: String,
) -> Result<ThreeDsSoftwareStatus, String> {
    push::check_3ds_software_status(Path::new(&card_path), &ds_bundle(&app)?).await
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
    pending: tauri::State<'_, PendingPlan>,
    report: CardReport,
    console_check: ConsoleCheckInput,
    phase: MigrationPhaseId,
    artifacts: BTreeMap<String, ResolvedArtifact>,
    include_cleanup: bool,
) -> Result<MigrationPlan, String> {
    volumes::require_review(Path::new(&report.card_path), true)?;
    let plan = core_build_plan(&report, &console_check, phase, &artifacts, include_cleanup)
        .map_err(|e| e.message)?;
    *pending.0.lock().map_err(|_| "Plan unavailable")? = Some(plan.clone());
    Ok(plan)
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
    pending: tauri::State<'_, PendingPlan>,
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    plan: MigrationPlan,
    artifacts: BTreeMap<String, ResolvedArtifact>,
    confirm_writes: bool,
    confirm_deletes: bool,
) -> Result<ExecutionReport, String> {
    let plan = pending
        .0
        .lock()
        .map_err(|_| "Plan unavailable")?
        .as_ref()
        .filter(|p| p.plan_id == plan.plan_id)
        .cloned()
        .ok_or("Rebuild and review this plan first.")?;
    let cache = app_cache_dir(&app)?;
    let journal = app_journal_dir(&app)?;
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "execute_plan", None, move || {
        let report = execute_plan(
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
        )?;
        installations::setup(&app, Path::new(&card_for_work), &plan, &artifacts);
        Ok(report)
    })
    .await
}

#[tauri::command]
async fn eject_volume(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    path: String,
    expected_token: String,
) -> Result<String, String> {
    let destination = path.clone();
    run_tracked_blocking_job(&jobs, &path, "eject_volume", Some(20), move || {
        os_eject_volume(&destination, &expected_token)
    })
    .await
}

#[tauri::command]
async fn open_attribution(url: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || aura_lens_ops::details::open_attribution(url))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn eshop_cover(app: AppHandle, code: String) -> Result<String, String> {
    aura_lens_ops::details::eshop_cover(&art_cache::resolve(&app)?, &code).await
}

#[tauri::command]
async fn game_details(
    app: AppHandle,
    system: String,
    code: String,
    tid: String,
) -> Result<serde_json::Value, String> {
    aura_lens_ops::details::details(&art_cache::resolve(&app)?, &system, &code, &tid).await
}
#[tauri::command]
async fn game_picture(app: AppHandle, url: String) -> Result<String, String> {
    aura_lens_ops::details::picture(&art_cache::resolve(&app)?, &url).await
}
#[tauri::command]
async fn display_cover(
    app: AppHandle,
    system: String,
    code: String,
) -> Result<Option<String>, String> {
    aura_lens_ops::display_art::display_cover(&art_cache::resolve(&app)?, &system, &code).await
}

#[tauri::command]
async fn browse_card(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<aura_lens_ops::library::LibraryInventory, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(&jobs, &key, "read_browse_card", Some(30), move || {
        let root = Path::new(&card_path);
        core_browse_card(root)
            .map(|base| aura_lens_ops::library::enrich(root, base))
            .map_err(|e| e.message)
    })
    .await
}

#[tauri::command]
async fn read_config_file(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    rel_path: String,
) -> Result<String, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(&jobs, &key, "read_config_file", Some(30), move || {
        validate_editable_config_path(&rel_path).map_err(|e| e.message)?;
        let path =
            aura_lens_ops::executor::resolve_confined_card_path(Path::new(&card_path), &rel_path)?;
        let meta = std::fs::metadata(&path)
            .map_err(|e| format!("Failed reading config {rel_path}: {e}"))?;
        if meta.len() > 256 * 1024 {
            return Err(format!("Config file {rel_path} exceeds 256 KiB limit."));
        }
        std::fs::read_to_string(&path)
            .map_err(|e| format!("Failed reading UTF-8 config {rel_path}: {e}"))
    })
    .await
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
async fn inspect_switcher(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    target: DeviceTarget,
) -> Result<SwitcherStatus, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(&jobs, &key, "read_inspect_switcher", Some(30), move || {
        switcher::inspect_switcher(Path::new(&card_path), target)
    })
    .await
}

#[tauri::command]
fn get_shell_catalog(target: DeviceTarget) -> Vec<CatalogShellSpec> {
    switcher::get_shell_catalog(target)
}

#[tauri::command]
fn detect_local_sakura_build(app: AppHandle) -> Option<String> {
    switcher::detect_local_sakura_build(&ds_bundle(&app).ok()?)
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
            let status = switcher::install_switcher_bootloader(
                &cache,
                Path::new(&card_for_work),
                target,
                ensure_pico_loader,
            )
            .await?;
            installations::launcher(&app, Path::new(&card_for_work), &status, true);
            Ok(status)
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
        let status = switcher::add_community_shell(
            &ds_bundle(&app)?,
            &cache,
            Path::new(&card_for_work),
            target,
            catalog_id,
            custom_version,
            hotkey,
            set_default,
        )
        .await?;
        installations::launcher(&app, Path::new(&card_for_work), &status, false);
        Ok(status)
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn add_local_shell(
    app: AppHandle,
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
        let status = switcher::add_local_shell(
            Path::new(&card_for_work),
            target,
            Path::new(&local_nds_path),
            name,
            version,
            family,
            loader_dir,
            hotkey,
            set_default,
        )?;
        installations::launcher(&app, Path::new(&card_for_work), &status, false);
        Ok(status)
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
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "save_switcher_config",
        Some(10),
        move || switcher::save_switcher_config(Path::new(&card_for_work), target, config),
    )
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
async fn inspect_pico_loaders(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<PicoLoaderInventory, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_inspect_pico_loaders",
        Some(30),
        move || core_inspect_pico_loaders(Path::new(&card_path)).map_err(|e| e.message),
    )
    .await
}

#[tauri::command]
async fn switch_pico_loader(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    pack_id: String,
) -> Result<PicoLoaderInventory, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "switch_pico_loader",
        Some(20),
        move || ops_switch_active_pico_loader(Path::new(&card_for_work), &pack_id),
    )
    .await
}

#[tauri::command]
async fn send_aura_update(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    app: AppHandle,
    host_port: String,
    pairing_code: String,
) -> Result<(), String> {
    let bundle = ds_bundle(&app)?;
    let key = zeroize::Zeroizing::new(pairing_code);
    run_tracked_blocking_job(&jobs, &air_key(&host_port), "air_sync", None, move || {
        let scope = installations::air(&host_port, &key);
        let result = push::send_aura_update(&host_port, &key, &bundle);
        if result.is_ok() || result.as_ref().is_err_and(|e| e.contains("UnknownCommit")) {
            installations::aura(&app, &bundle, scope, Route::Air, result.is_err());
        }
        result
    })
    .await
}

#[tauri::command]
async fn push_file_to_3ds(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    app: AppHandle,
    host_port: String,
    pairing_code: String,
    file_path: String,
) -> Result<PushReport, String> {
    let pairing_code = zeroize::Zeroizing::new(pairing_code);
    run_tracked_blocking_job(&jobs, &air_key(&host_port), "air_sync", None, move || {
        let report = push::push_file_observed(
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
            |kind, name, hash| {
                if matches!(kind, push::PushKind::Cia | push::PushKind::NdsRom) {
                    installations::file(
                        &app,
                        installations::air(&host_port, &pairing_code),
                        Route::Air,
                        kind == push::PushKind::Cia,
                        name,
                        hash,
                        true,
                    );
                }
            },
        )?;
        if matches!(report.kind, push::PushKind::Cia | push::PushKind::NdsRom) {
            installations::file(
                &app,
                installations::air(&host_port, &pairing_code),
                Route::Air,
                report.kind == push::PushKind::Cia,
                &report.filename,
                &report.sha256_hex,
                false,
            );
        }
        Ok(report)
    })
    .await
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
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    app: AppHandle,
    host_port: String,
    pairing_code: String,
    effect_path: String,
) -> Result<Vec<PushReport>, String> {
    let pairing_code = zeroize::Zeroizing::new(pairing_code);
    run_tracked_blocking_job(
        &jobs,
        &air_key(&host_port),
        "air_sync_effect",
        None,
        move || {
            push::push_effect_pack(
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
        },
    )
    .await
}

#[tauri::command]
async fn discover_3ds_receivers() -> Result<Vec<Discovered3ds>, String> {
    Err("In Aura, open Secure Air Sync and enter its address in Lens.".into())
}

#[tauri::command]
fn detect_local_aura_3ds_build(app: AppHandle) -> Option<(Option<String>, Option<String>)> {
    push::detect_local_aura_3ds_build(&ds_bundle(&app).ok()?)
}

#[tauri::command]
async fn stage_aura_3ds_to_sd(
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    token: String,
    reviewed: Vec<String>,
) -> Result<AuraStageReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "stage_aura_3ds_to_sd",
        Some(20),
        move || {
            let root = Path::new(&card_for_work);
            let bundle = ds_bundle(&app)?;
            let report = push::stage_aura_3ds_to_sd(root, &bundle, || {
                versions::check_before_copy(root, &bundle, &token, &reviewed)
            })?;
            let scope = installation::local_scope(root);
            installations::aura(&app, &bundle, scope, Route::Card, false);
            installations::observe(&app, installation::local(root));
            Ok(report)
        },
    )
    .await
}

#[tauri::command]
async fn inspect_card_health(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<CardHealthReport, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_inspect_card_health",
        Some(30),
        move || ops_inspect_card_health(Path::new(&card_path)),
    )
    .await
}

#[tauri::command]
async fn sweep_apple_double(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    dry_run: bool,
) -> Result<AppleDoubleSweepReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        if dry_run {
            "read_sweep"
        } else {
            "sweep_apple_double"
        },
        Some(20),
        move || ops_sweep_apple_double(Path::new(&card_for_work), dry_run),
    )
    .await
}

#[tauri::command]
async fn scan_console_saves(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: Option<PathBuf>,
    address: Option<String>,
    pairing_key: Option<String>,
) -> Result<Vec<console_saves::Save>, String> {
    if address.is_some() != pairing_key.is_some() || address.is_some() == card_path.is_some() {
        return Err("Select one card or enter the Secure Air Sync address and pairing key.".into());
    }
    let key = address
        .as_deref()
        .map(air_key)
        .or_else(|| card_path.as_ref().map(|p| p.display().to_string()))
        .ok_or("Select a card or connect to Secure Air Sync.")?;
    run_tracked_blocking_job(
        &jobs,
        &key,
        if address.is_some() {
            "secure_scan_console_saves"
        } else {
            "read_scan_console_saves"
        },
        None,
        move || {
            console_saves::scan(
                card_path.as_deref(),
                address.as_deref().zip(pairing_key.as_deref()),
            )
        },
    )
    .await
}

#[tauri::command]
async fn copy_console_saves(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: Option<PathBuf>,
    address: Option<String>,
    pairing_key: Option<String>,
    paths: Vec<String>,
    dest: PathBuf,
) -> Result<console_saves::Receipt, String> {
    if address.is_some() != pairing_key.is_some() || address.is_some() == card_path.is_some() {
        return Err("Select one card or enter the Secure Air Sync address and pairing key.".into());
    }
    let key = address
        .as_deref()
        .map(air_key)
        .or_else(|| card_path.as_ref().map(|p| p.display().to_string()))
        .ok_or("Select a card or connect to Secure Air Sync.")?;
    run_tracked_blocking_job(
        &jobs,
        &key,
        if address.is_some() {
            "secure_copy_console_saves"
        } else {
            "read_copy_console_saves"
        },
        None,
        move || {
            console_saves::copy(
                card_path.as_deref(),
                address.as_deref().zip(pairing_key.as_deref()),
                &paths,
                &dest,
            )
        },
    )
    .await
}

#[tauri::command]
async fn list_save_backups(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<SaveBackupInventory, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(&jobs, &key, "read_list_save_backups", Some(30), move || {
        Ok::<_, String>(core_list_save_backups(Path::new(&card_path)))
    })
    .await
}

#[tauri::command]
async fn preview_save_restore(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    snapshot_rel_path: String,
) -> Result<SaveRestorePreview, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_preview_save_restore",
        Some(30),
        move || core_preview_save_restore(Path::new(&card_path), &snapshot_rel_path),
    )
    .await
}

#[tauri::command]
async fn export_save_snapshot(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    snapshot_rel_path: String,
    dest_dir: String,
) -> Result<SaveExportReport, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_export_save_snapshot",
        Some(30),
        move || {
            ops_export_save_snapshot(
                Path::new(&card_path),
                &snapshot_rel_path,
                Path::new(&dest_dir),
            )
        },
    )
    .await
}

#[tauri::command]
async fn compile_game_art(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    request: ArtCompileRequest,
) -> Result<ArtCompileReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_async_job(
        &jobs,
        &card_path,
        "compile_game_art",
        Some(30),
        async move { compile_dual_target_art(Path::new(&card_for_work), &request).await },
    )
    .await
}

#[tauri::command]
async fn sync_sd_box_art(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<SyncBoxArtReport, String> {
    let card_for_work = card_path.clone();
    run_tracked_async_job(
        &jobs,
        &card_path,
        "sync_sd_box_art",
        Some(300),
        async move { ops_sync_sd_box_art(Path::new(&card_for_work)).await },
    )
    .await
}

#[tauri::command]
async fn list_rosalina_screenshots(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<ScreenshotGalleryReport, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_list_rosalina_screenshots",
        Some(30),
        move || ops_list_rosalina_screenshots(Path::new(&card_path)),
    )
    .await
}

#[tauri::command]
async fn pull_screenshots_to_mac(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    dest_dir: String,
) -> Result<ScreenshotPullReport, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_pull_screenshots_to_mac",
        Some(30),
        move || ops_pull_screenshots_to_mac(Path::new(&card_path), Path::new(&dest_dir)),
    )
    .await
}

#[tauri::command]
async fn export_library_play_card(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    output_png_path: String,
) -> Result<PlayCardExportReport, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_export_library_play_card",
        Some(30),
        move || export_library_play_card_png(Path::new(&card_path), Path::new(&output_png_path)),
    )
    .await
}

#[tauri::command]
async fn inspect_profiles(
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
) -> Result<serde_json::Value, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(&jobs, &key, "read_inspect_profiles", Some(30), move || {
        let root = Path::new(&card_path);
        let inventory = aura_lens_ops::profiles::inspect_profiles_inventory(root)?;
        let mut data = serde_json::to_value(&inventory).map_err(|e| e.to_string())?;
        for (i, item) in inventory.items.iter().enumerate() {
            if let Some(portrait) = console_saves::sync::card_portrait(root, &item.profile) {
                data["items"][i]["portrait"] =
                    serde_json::to_value(portrait).map_err(|e| e.to_string())?;
            }
        }
        Ok(data)
    })
    .await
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
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    from_uid: String,
    to_uid: String,
    title: String,
    moving: bool,
) -> Result<(), String> {
    let root = PathBuf::from(&card_path);
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "transfer_profile_snapshot",
        None,
        move || aura_lens_ops::snapshots::transfer(&root, &from_uid, &to_uid, &title, moving),
    )
    .await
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
    app: AppHandle,
    jobs: tauri::State<'_, ActiveVolumeJobs>,
    card_path: String,
    quarantine_dir_name: String,
    assigned_uid: String,
    confirmation: Option<aura_lens_ops::snapshots::recovered::Confirmation>,
) -> Result<aura_lens_ops::snapshots::recovered::Review, String> {
    let root = PathBuf::from(&card_path);
    let backups = app_journal_dir(&app)?;
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "resolve_quarantined_save",
        None,
        move || {
            aura_lens_ops::snapshots::recovered::assign(
                &root,
                &backups,
                &quarantine_dir_name,
                &assigned_uid,
                confirmation,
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
        .manage(PendingPlan::default())
        .manage(batches::Pending::default())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            art_cache::art_cache_manage,
            art_cache::art_cache_status,
            game_compatibility::game_compatibility,
            save_history::ds_save_history,
            installations::installation_history,
            installations::clear_installation_history,
            open_attribution,
            get_builtin_pack,
            get_builtin_packs,
            list_volumes,
            inspect_card,
            sync_players,
            verify_air,
            shortcut_scan,
            homebrew_presence,
            community_apps,
            community_page,
            review_homebrew,
            apply_homebrew,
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
            display_cover,
            eshop_cover,
            game_details,
            game_picture,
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
            batches::review_games,
            batches::transfer_game,
            ds::ds_status,
            versions::launcher_versions,
            release::lens_release,
            ds::ds_setup,
            support::support_snapshot,
            support::save_support_file,
            support::support_destination,
            support::support_preview,
            support::submit_support_report,
            support::delete_support_report,
            push_file_to_3ds,
            send_aura_update,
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

#[cfg(test)]
mod job_tests {
    use super::*;
    #[test]
    fn readers_hold_off_ejection_and_timeouts_keep_the_exact_key() {
        let jobs = ActiveVolumeJobs::default();
        let card = tempfile::tempdir().unwrap();
        let path = card.path().to_str().unwrap();
        let read = acquire_volume_job(&jobs, path, "read_browse_card").unwrap();
        assert!(acquire_volume_job(&jobs, path, "read_browse_card").is_err());
        assert!(acquire_volume_job(&jobs, path, "eject_volume").is_err());
        mark_volume_job_timed_out(&jobs, &read.volume_key);
        assert!(jobs.inner.lock().unwrap()[&read.volume_key].timed_out);
        assert!(acquire_volume_job(&jobs, path, "execute_plan").is_err());
        drop(read);
        let eject = acquire_volume_job(&jobs, path, "eject_volume").unwrap();
        assert!(acquire_volume_job(&jobs, path, "read_browse_card").is_err());
        assert!(acquire_volume_job(&jobs, path, "execute_plan").is_err());
        drop(eject);
        assert!(jobs.inner.lock().unwrap().is_empty());
    }
    #[test]
    fn pushes_and_ftp_cannot_write_the_same_console_concurrently() {
        let jobs = ActiveVolumeJobs::default();
        let _push = acquire_volume_job(&jobs, &air_key("192.168.1.8:2048"), "air_sync").unwrap();
        assert!(
            acquire_volume_job(
                &jobs,
                &air_key("192.168.1.8:5000"),
                "secure_copy_console_saves"
            )
            .is_err()
        );
        assert!(
            acquire_volume_job(
                &jobs,
                &air_key("192.168.1.9:5000"),
                "secure_copy_console_saves"
            )
            .is_ok()
        );
    }
}
