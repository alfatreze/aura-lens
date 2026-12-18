use aura_lens_ops::art_cache::{Action, ArtCache, Summary};
use tauri::AppHandle;

pub(super) fn resolve(app: &AppHandle) -> Result<ArtCache, String> {
    let downloads = super::app_cache_dir(app)?;
    let journals = super::app_journal_dir(app)?;
    for dir in [&downloads, &journals] {
        if !dir
            .parent()
            .is_some_and(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
        {
            return Err("Check for a linked or blocked Lens folder.".into());
        }
    }
    Ok(ArtCache::new(downloads, journals))
}

async fn inspect(app: AppHandle, action: Option<Action>) -> Result<Summary, String> {
    let cache = resolve(&app)?;
    tauri::async_runtime::spawn_blocking(move || cache.manage(action))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn art_cache_status(app: AppHandle) -> Result<Summary, String> {
    inspect(app, None).await
}

#[tauri::command]
pub async fn art_cache_manage(app: AppHandle, action: Action) -> Result<Summary, String> {
    inspect(app, Some(action)).await
}
