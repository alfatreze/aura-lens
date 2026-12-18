use super::{ActiveVolumeJobs, app_cache_dir, run_tracked_async_job, run_tracked_blocking_job};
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
pub async fn ds_status(
    app: AppHandle,
    jobs: State<'_, ActiveVolumeJobs>,
    path: String,
) -> Result<Status, String> {
    let key = path.clone();
    run_tracked_blocking_job(&jobs, &key, "read_ds_status", Some(30), move || {
        let bundle = app
            .path()
            .resource_dir()
            .map_err(|e| e.to_string())?
            .join("ds");
        let root = mounted(&path)?;
        // Transfers can target a different card from the one in the sidebar.
        aura_lens_ops::volumes::review_root(&root)?;
        ds_support::inspect(&root, &bundle)
    })
    .await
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
    let key = path.clone();
    run_tracked_async_job(&jobs, &key, "ds_setup", None, async move {
        let bundle = app
            .path()
            .resource_dir()
            .map_err(|e| e.to_string())?
            .join("ds");
        let cache = app_cache_dir(&app)?;
        let root = mounted(&path)?;
        let state = ds_support::apply(&root, &cache, &bundle, &token, route, install).await?;
        if install {
            use aura_lens_ops::installation::{Route as Source, local_scope};
            super::installations::aura(&app, &bundle, local_scope(&root), Source::Card, false);
            super::installations::observe(&app, aura_lens_ops::installation::local(&root));
        }
        Ok(state)
    })
    .await
}
