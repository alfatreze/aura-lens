use super::{ActiveVolumeJobs, run_tracked_blocking_job};
use aura_lens_ops::{
    batch::compatibility::{self, Assessment},
    volumes::{check_reviewed_root, list_volumes},
};
use std::path::Path;
use tauri::State;

#[tauri::command]
pub async fn game_compatibility(
    jobs: State<'_, ActiveVolumeJobs>,
    card_path: String,
    rel: String,
) -> Result<Assessment, String> {
    let key = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &key,
        "read_game_compatibility",
        Some(30),
        move || {
            if !list_volumes().iter().any(|v| v.path == card_path) {
                return Err("Connect the card to check launch support.".into());
            }
            let root = Path::new(&card_path);
            check_reviewed_root(root)?;
            compatibility::on_card(root, &rel)
        },
    )
    .await
}
