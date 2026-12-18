use super::{app_journal_dir, run_tracked_blocking_job, ActiveVolumeJobs};
use aura_lens_ops::console_saves::sync::history;
use std::path::Path;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn ds_save_history(
    app: AppHandle,
    jobs: State<'_, ActiveVolumeJobs>,
    card_path: String,
    request: history::Request,
) -> Result<history::Review, String> {
    let journal = app_journal_dir(&app)?;
    let path = card_path.clone();
    run_tracked_blocking_job(&jobs, &card_path, "ds_save_history", None, move || {
        history::run(Path::new(&path), &journal, request)
    })
    .await
}
