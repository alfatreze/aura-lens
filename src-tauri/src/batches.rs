use super::{ActiveVolumeJobs, run_tracked_blocking_job};
use aura_lens_ops::{batch, push::PushReport, volumes::list_volumes};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};

#[derive(Default)]
pub struct Pending(Mutex<Option<Arc<batch::Plan>>>);

#[tauri::command]
pub async fn review_games(
    jobs: State<'_, ActiveVolumeJobs>,
    app: AppHandle,
    pending: State<'_, Pending>,
    paths: Vec<String>,
    selected_card: Option<String>,
    receiver: Option<String>,
) -> Result<batch::Plan, String> {
    let key = selected_card.clone().unwrap_or_else(|| "air:".into());
    let plan = run_tracked_blocking_job(&jobs, &key, "read_review_games", None, move || {
        if let Some(ref path) = selected_card
            && !list_volumes().iter().any(|v| {
                v.path == *path
                    && !matches!(
                        v.detected_target,
                        aura_lens_core::DeviceTarget::Unknown
                            | aura_lens_core::DeviceTarget::DspicoUf2
                    )
            })
        {
            return Err(
                "Select a connected console SD or flashcart and refresh drives.".to_string(),
            );
        }
        batch::review(paths, selected_card, receiver, |name, n, total| {
            let _ = app.emit("aura-lens://game-review", (name, n, total));
        })
    })
    .await?;
    *pending.0.lock().map_err(|_| "Review unavailable")? = Some(Arc::new(plan.clone()));
    Ok(plan)
}

#[tauri::command]
pub async fn transfer_game(
    app: AppHandle,
    jobs: State<'_, ActiveVolumeJobs>,
    pending: State<'_, Pending>,
    id: u64,
    index: usize,
    code: String,
) -> Result<Option<PushReport>, String> {
    let code = zeroize::Zeroizing::new(code);
    let started = std::time::Instant::now();
    let plan = pending
        .0
        .lock()
        .map_err(|_| "Review unavailable")?
        .clone()
        .filter(|p| p.id == id)
        .ok_or("Review these files again.".to_string());
    let plan = match plan {
        Ok(plan) => plan,
        Err(e) => return super::support::finish("transfer_game", started, Err(e)),
    };
    let key = plan
        .selected_card
        .clone()
        .or_else(|| plan.receiver.as_deref().map(super::air_key))
        .ok_or("Select a receiver.")?;
    run_tracked_blocking_job(&jobs, &key, "transfer_game", None, move || {
        let mut last = std::time::Instant::now();
        let result = plan.transfer(index, &code, |done, total| {
            if done == total || last.elapsed().as_millis() >= 100 {
                last = std::time::Instant::now();
                let _ = app.emit("aura-lens://game-progress", (id, index, done, total));
            }
        });
        if let Some(item) = plan.items.get(index)
            && (result.is_ok() || result.as_ref().is_err_and(|e| e.contains("UnknownCommit")))
        {
            use aura_lens_ops::installation::{Route, local_scope};
            let (route, scope) = if let Some(path) = &plan.selected_card {
                (Route::Card, local_scope(std::path::Path::new(path)))
            } else {
                (
                    Route::Air,
                    super::installations::air(plan.receiver.as_deref().unwrap_or_default(), &code),
                )
            };
            super::installations::file(
                &app,
                scope,
                route,
                item.cia,
                &item.name,
                item.verified_hash(),
                result.is_err(),
            );
        }
        result
    })
    .await
}
