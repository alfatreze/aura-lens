#![forbid(unsafe_code)]

use aura_lens_core::{
    BootHotkey, CardInventory, CardReport, CatalogShellSpec, ConsoleCheckInput, ConsoleModel,
    DeviceTarget, MigrationPhaseId, MigrationPlan, PackBundle, PicoLoaderInventory,
    ProfilesInventory, Region, ResolvedArtifact, SaveBackupInventory, SaveRestorePreview,
    ShellFamily, SwitcherConfig, SwitcherStatus, UserProfile, browse_card as core_browse_card,
    build_migration_plan as core_build_plan, builtin_3ds_pack, builtin_packs,
    inspect_card_for_target as core_inspect_card_for_target,
    inspect_pico_loaders as core_inspect_pico_loaders,
    inspect_profiles as core_inspect_profiles, list_save_backups as core_list_save_backups,
    preview_save_restore as core_preview_save_restore, validate_editable_config_path,
};
use aura_lens_ops::artwork::{ArtCompileReport, ArtCompileRequest, compile_dual_target_art};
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
use aura_lens_ops::push::{self, AuraStageReport, Discovered3ds, PushReport};
use aura_lens_ops::switcher;
use aura_lens_ops::volumes::{
    VolumeInfo, eject_volume as os_eject_volume, list_volumes as os_list_volumes,
    reveal_in_finder as os_reveal_in_finder,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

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
    card_path: String,
    dest_dir: String,
    mode: BackupMode,
) -> Result<BackupReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        backup_card(
            Path::new(&card_path),
            Path::new(&dest_dir),
            mode,
            |ev: ProgressEvent| {
                let _ = app.emit("aura-lens://progress", ev);
            },
        )
    })
    .await
    .map_err(|e| format!("Backup task panicked: {e}"))?
}

#[tauri::command]
async fn run_resume_backup_card(
    app: AppHandle,
    card_path: String,
    backup_dir: String,
    mode: BackupMode,
) -> Result<BackupReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resume_backup_card(
            Path::new(&card_path),
            Path::new(&backup_dir),
            mode,
            |ev: ProgressEvent| {
                let _ = app.emit("aura-lens://progress", ev);
            },
        )
    })
    .await
    .map_err(|e| format!("Resume backup task panicked: {e}"))?
}

#[tauri::command]
async fn run_execute_plan(
    app: AppHandle,
    card_path: String,
    plan: MigrationPlan,
    artifacts: BTreeMap<String, ResolvedArtifact>,
    confirm_writes: bool,
    confirm_deletes: bool,
) -> Result<ExecutionReport, String> {
    let cache = app_cache_dir(&app)?;
    let journal = app_journal_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        execute_plan(
            Path::new(&card_path),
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
    .map_err(|e| format!("Execution task panicked: {e}"))?
}

#[tauri::command]
async fn eject_volume(path: String) -> Result<String, String> {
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
async fn browse_card(card_path: String) -> Result<CardInventory, String> {
    let path_for_err = card_path.clone();
    let task = tauri::async_runtime::spawn_blocking(move || {
        core_browse_card(Path::new(&card_path)).map_err(|e| e.message)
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
    card_path: String,
    rel_path: String,
    content: String,
) -> Result<ConfigSaveReport, String> {
    let journal = app_journal_dir(&app)?;
    let task = tauri::async_runtime::spawn_blocking(move || {
        executor_save_config(Path::new(&card_path), &rel_path, &content, &journal)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Save config task panicked: {e}")),
        Err(_) => Err("Timed out saving config file to SD card.".into()),
    }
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
    card_path: String,
    target: DeviceTarget,
    ensure_pico_loader: bool,
) -> Result<SwitcherStatus, String> {
    let cache = app_cache_dir(&app)?;
    switcher::install_switcher_bootloader(&cache, Path::new(&card_path), target, ensure_pico_loader)
        .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn add_community_shell(
    app: AppHandle,
    card_path: String,
    target: DeviceTarget,
    catalog_id: String,
    custom_version: Option<String>,
    hotkey: BootHotkey,
    set_default: bool,
) -> Result<SwitcherStatus, String> {
    let cache = app_cache_dir(&app)?;
    switcher::add_community_shell(
        &cache,
        Path::new(&card_path),
        target,
        catalog_id,
        custom_version,
        hotkey,
        set_default,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn add_local_shell(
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
    let task = tauri::async_runtime::spawn_blocking(move || {
        switcher::add_local_shell(
            Path::new(&card_path),
            target,
            Path::new(&local_nds_path),
            name,
            version,
            family,
            loader_dir,
            hotkey,
            set_default,
        )
    });
    match tokio::time::timeout(Duration::from_secs(30), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Add local shell task panicked: {e}")),
        Err(_) => Err("Timed out copying shell binary to SD card.".into()),
    }
}

#[tauri::command]
async fn save_switcher_config(
    card_path: String,
    target: DeviceTarget,
    config: SwitcherConfig,
) -> Result<SwitcherStatus, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        switcher::save_switcher_config(Path::new(&card_path), target, config)
    });
    match tokio::time::timeout(Duration::from_secs(10), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Save switcher config task panicked: {e}")),
        Err(_) => Err("Timed out saving switcher config.".into()),
    }
}

#[tauri::command]
async fn remove_shell(
    card_path: String,
    target: DeviceTarget,
    shell_id: String,
) -> Result<SwitcherStatus, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        switcher::remove_shell(Path::new(&card_path), target, &shell_id)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Remove shell task panicked: {e}")),
        Err(_) => Err("Timed out removing shell from SD card.".into()),
    }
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
    card_path: String,
    pack_id: String,
) -> Result<PicoLoaderInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_switch_active_pico_loader(Path::new(&card_path), &pack_id)
    });
    match tokio::time::timeout(Duration::from_secs(20), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Pico-Loader switch task panicked: {e}")),
        Err(_) => Err("Timed out switching active Pico-Loader on SD card.".into()),
    }
}

#[tauri::command]
async fn push_file_to_3ds(
    app: AppHandle,
    host_port: String,
    pairing_code: String,
    file_path: String,
) -> Result<PushReport, String> {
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
    match tokio::time::timeout(Duration::from_secs(180), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Push task panicked: {e}")),
        Err(_) => Err("Timed out pushing file to Aura on 3DS.".into()),
    }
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
    match tokio::time::timeout(Duration::from_secs(180), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Effect pack push panicked: {e}")),
        Err(_) => Err("Timed out pushing Backdrop FX pack to Aura on 3DS.".into()),
    }
}

#[tauri::command]
async fn discover_3ds_receivers() -> Result<Vec<Discovered3ds>, String> {
    let task = tauri::async_runtime::spawn_blocking(|| {
        push::discover_3ds_receivers(Duration::from_millis(1200))
    });
    match tokio::time::timeout(Duration::from_secs(5), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("UDP discovery panicked: {e}")),
        Err(_) => Err("Timed out scanning LAN for Aura 3DS receivers.".into()),
    }
}

#[tauri::command]
fn detect_local_aura_3ds_build() -> Option<(Option<String>, Option<String>)> {
    push::detect_local_aura_3ds_build()
}

#[tauri::command]
async fn stage_aura_3ds_to_sd(card_path: String) -> Result<AuraStageReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        push::stage_aura_3ds_to_sd(Path::new(&card_path))
    });
    match tokio::time::timeout(Duration::from_secs(20), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Staging Aura 3DS panicked: {e}")),
        Err(_) => Err("Timed out staging Aura 3DS onto SD card.".into()),
    }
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
async fn sweep_apple_double(card_path: String, dry_run: bool) -> Result<AppleDoubleSweepReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_sweep_apple_double(Path::new(&card_path), dry_run)
    });
    match tokio::time::timeout(Duration::from_secs(20), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("AppleDouble sweep panicked: {e}")),
        Err(_) => Err("Timed out sweeping ._* metadata files.".into()),
    }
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
    card_path: String,
    request: ArtCompileRequest,
) -> Result<ArtCompileReport, String> {
    match tokio::time::timeout(
        Duration::from_secs(30),
        compile_dual_target_art(Path::new(&card_path), &request),
    )
    .await
    {
        Ok(res) => res,
        Err(_) => Err("Timed out compiling dual-target box art.".into()),
    }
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
    card_path: String,
    display_name: String,
    avatar_id: u8,
    pin_combo: String,
    theme_id: String,
    backdrop_fx_id: String,
) -> Result<ProfilesInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_create_profile(
            Path::new(&card_path),
            &display_name,
            avatar_id,
            &pin_combo,
            &theme_id,
            &backdrop_fx_id,
        )
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Create profile task panicked: {e}")),
        Err(_) => Err("Timed out creating profile on SD card.".into()),
    }
}

#[tauri::command]
async fn update_profile(card_path: String, profile: UserProfile) -> Result<ProfilesInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_update_profile(Path::new(&card_path), profile)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Update profile task panicked: {e}")),
        Err(_) => Err("Timed out updating profile on SD card.".into()),
    }
}

#[tauri::command]
async fn delete_profile(card_path: String, uid8: String) -> Result<ProfilesInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_delete_profile(Path::new(&card_path), &uid8)
    });
    match tokio::time::timeout(Duration::from_secs(15), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Delete profile task panicked: {e}")),
        Err(_) => Err("Timed out deleting profile on SD card.".into()),
    }
}

#[tauri::command]
async fn transfer_profile_ds_save(
    card_path: String,
    rom_rel_path: String,
    game_code: String,
    from_uid8: String,
    to_uid8: String,
    move_file: bool,
) -> Result<SaveTransferReport, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_transfer_ds_save_between_profiles(
            Path::new(&card_path),
            &rom_rel_path,
            &game_code,
            &from_uid8,
            &to_uid8,
            move_file,
        )
    });
    match tokio::time::timeout(Duration::from_secs(20), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("DS save transfer task panicked: {e}")),
        Err(_) => Err("Timed out transferring DS save between profiles.".into()),
    }
}

#[tauri::command]
async fn resolve_quarantined_save(
    card_path: String,
    quarantine_dir_name: String,
    assigned_uid: String,
) -> Result<ProfilesInventory, String> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        ops_resolve_quarantined_save(Path::new(&card_path), &quarantine_dir_name, &assigned_uid)
    });
    match tokio::time::timeout(Duration::from_secs(20), task).await {
        Ok(Ok(res)) => res,
        Ok(Err(e)) => Err(format!("Quarantined save resolve task panicked: {e}")),
        Err(_) => Err("Timed out assigning quarantined 3DS save owner.".into()),
    }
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
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_builtin_pack,
            get_builtin_packs,
            list_volumes,
            inspect_card,
            check_upstream_releases,
            stage_local_uf2,
            build_migration_plan,
            run_backup_card,
            run_resume_backup_card,
            run_execute_plan,
            eject_volume,
            browse_card,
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
            push_file_to_3ds,
            validate_effect_pack,
            push_effect_pack_to_3ds,
            discover_3ds_receivers,
            detect_local_aura_3ds_build,
            stage_aura_3ds_to_sd,
            inspect_card_health,
            sweep_apple_double,
            list_save_backups,
            preview_save_restore,
            export_save_snapshot,
            compile_game_art,
            list_rosalina_screenshots,
            pull_screenshots_to_mac,
            export_library_play_card,
            inspect_profiles,
            create_profile,
            update_profile,
            delete_profile,
            transfer_profile_ds_save,
            resolve_quarantined_save,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aura Lens");
}
