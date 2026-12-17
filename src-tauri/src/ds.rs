use super::{ActiveVolumeJobs, app_cache_dir, run_tracked_async_job};
use aura_lens_ops::{
    ds_support::{self, Route, Status},
    volumes::list_volumes,
};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};

fn mounted(path: &str) -> Result<PathBuf, String> {
    if !list_volumes()
        .iter()
        .any(|v| v.path == path && v.detected_target == aura_lens_core::DeviceTarget::Nintendo3ds)
    {
        return Err("Reconnect the console SD and try again.".into());
    }
    Ok(path.into())
}

#[tauri::command]
pub async fn ds_status(app: AppHandle, path: String) -> Result<Status, String> {
    let bundle = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("ds");
    tauri::async_runtime::spawn_blocking(move || ds_support::inspect(&mounted(&path)?, &bundle))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ds_setup(
    app: AppHandle,
    jobs: State<'_, ActiveVolumeJobs>,
    path: String,
    route: Route,
    token: String,
    install: bool,
) -> Result<Status, String> {
    let bundle = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("ds");
    let cache = app_cache_dir(&app)?;
    let root = mounted(&path)?;
    run_tracked_async_job(&jobs, &path, "ds_setup", None, async move {
        ds_support::apply(&root, &cache, &bundle, &token, route, install).await
    })
    .await
}
