//! Keep pairing bindings only in memory. An unaffiliated transfer stays unassigned.
use super::app_journal_dir;
use aura_lens_ops::installation::{self, Event, Observation, Phase, Route};
use std::{path::Path, sync::Mutex, time::Instant};
use tauri::{AppHandle, Emitter};

static PAIR: Mutex<Option<(String, String, Instant)>> = Mutex::new(None);
fn session(host: &str, secret: &str) -> String {
    let key = zeroize::Zeroizing::new(format!("{host}\0{secret}"));
    aura_lens_core::sha256_hex(key.as_bytes())
}
pub fn bind(app: &AppHandle, host: &str, secret: &str, obs: Observation) {
    if let Ok(mut p) = PAIR.lock() {
        *p = Some((session(host, secret), obs.scope.clone(), Instant::now()));
    }
    observe(app, obs)
}
pub fn air(host: &str, secret: &str) -> String {
    PAIR.lock()
        .ok()
        .and_then(|p| {
            p.as_ref()
                .filter(|(token, _, when)| {
                    when.elapsed().as_secs() < 900 && *token == session(host, secret)
                })
                .map(|(_, scope, _)| scope.clone())
        })
        .unwrap_or_default()
}
fn notify(app: &AppHandle, success: bool) {
    let _ = app.emit("aura-lens://installation-history", success);
}
pub fn log(app: &AppHandle, event: Event) {
    notify(
        app,
        app_journal_dir(app)
            .and_then(|dir| installation::append(&dir, event))
            .is_ok(),
    );
}
pub fn aura(app: &AppHandle, bundle: &Path, scope: String, route: Route, uncertain: bool) {
    if let Some(row) = aura_lens_ops::ds_support::bundled_file(bundle, "Aura.aup")
        .ok()
        .and_then(|pkg| Event::aura(scope, route, &pkg))
    {
        log(app, if uncertain { row.uncertain() } else { row });
    } else {
        notify(app, false)
    }
}
pub fn observe(app: &AppHandle, obs: Observation) {
    notify(
        app,
        app_journal_dir(app)
            .and_then(|dir| installation::observe(&dir, obs))
            .is_ok(),
    );
}
pub fn file(
    app: &AppHandle,
    scope: String,
    route: Route,
    cia: bool,
    name: &str,
    sha: &str,
    uncertain: bool,
) {
    use installation::Kind;
    let phase = if uncertain {
        Phase::Unconfirmed
    } else if cia {
        Phase::Delivered
    } else {
        Phase::Copied
    };
    let event = Event::new(
        scope,
        if cia { Kind::Cia } else { Kind::Ds },
        route,
        phase,
        name,
        "",
        sha,
    );
    log(app, event)
}
#[tauri::command]
pub async fn installation_history(app: AppHandle) -> Result<Vec<Event>, String> {
    let dir = app_journal_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || installation::history(&dir))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn clear_installation_history(app: AppHandle) -> Result<(), String> {
    installation::clear(&app_journal_dir(&app)?)?;
    notify(&app, true);
    Ok(())
}

pub fn setup(
    app: &AppHandle,
    root: &Path,
    plan: &super::MigrationPlan,
    artifacts: &std::collections::BTreeMap<String, super::ResolvedArtifact>,
) {
    use aura_lens_core::PlanOp::*;
    let ids = plan
        .operations
        .iter()
        .filter_map(|op| match op {
            StageArtifact { artifact_id, .. }
            | ExtractArchiveEntry { artifact_id, .. }
            | ExtractArchiveDir { artifact_id, .. }
            | ExtractArchiveRoot { artifact_id, .. } => Some(artifact_id),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    if ids.is_empty() {
        return;
    }
    let scope = installation::local_scope(root);
    for id in ids {
        if let Some(pkg) = artifacts.get(id) {
            log(
                app,
                Event::new(
                    scope.clone(),
                    installation::Kind::Setup,
                    Route::Card,
                    Phase::Copied,
                    &format!("{} · {}", plan.title, id),
                    &pkg.version_tag,
                    &pkg.sha256,
                ),
            );
        }
    }
}

pub fn launcher(app: &AppHandle, root: &Path, status: &super::SwitcherStatus, boot: bool) {
    // Both shell installers append the new entry before saving the configuration.
    let (name, version, rel) = if boot {
        ("Lumen Switcher", "", status.boot_entry_rel_path.as_str())
    } else if let Some(entry) = status.config.shells.last() {
        (
            entry.name.as_str(),
            entry.version.as_str(),
            entry.nds_path.as_str(),
        )
    } else {
        return notify(app, false);
    };
    let digest =
        aura_lens_core::verify::resolve_confined_card_path(root, rel.trim_start_matches('/'))
            .ok()
            .filter(|p| {
                std::fs::symlink_metadata(p)
                    .is_ok_and(|m| m.is_file() && m.len() <= 512 * 1024 * 1024)
            })
            .and_then(|path| aura_lens_ops::push::sha256_file(&path).ok())
            .map(|(bytes, _)| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
    if let Some(hash) = digest {
        log(
            app,
            Event::new(
                installation::local_scope(root),
                installation::Kind::Launcher,
                Route::Card,
                Phase::Copied,
                name,
                version,
                &hash,
            ),
        );
    } else {
        notify(app, false)
    }
}
