use super::{ActiveVolumeJobs, run_tracked_async_job};
use aura_lens_ops::releases;
use tauri::{AppHandle, Manager, State};
#[tauri::command]
pub async fn lens_release(
    app: AppHandle,
    jobs: State<'_, ActiveVolumeJobs>,
    channel: String,
    selection: Option<(String, bool)>,
) -> Result<releases::Offer, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let version = app.package_info().version.to_string();
    let job = dir.join("verified-releases").to_string_lossy().to_string();
    run_tracked_async_job(&jobs, &job, "release_check", None, async move {
        releases::check(&dir, &channel, &version, selection).await
    })
    .await
}
