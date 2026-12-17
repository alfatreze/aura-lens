use aura_lens_ops::{support, volumes::list_volumes};
use serde::Serialize;
use std::{collections::VecDeque, fs, io::Write, path::Path, sync::Mutex, time::Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Serialize)]
struct Event {
    operation: &'static str,
    result: &'static str,
    elapsed_ms: u64,
}
static RECENT: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());

fn outcome(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    for (pattern, tag) in [
        ("unresolved_sd_job", "volume_busy"),
        ("timed out", "timeout"),
        ("permission denied", "permission"),
        ("operation not permitted", "permission"),
        ("read-only", "read_only"),
        ("no space", "storage_full"),
        ("checksum", "checksum"),
        ("sha-256", "checksum"),
        ("changed", "changed_since_review"),
        ("declined", "declined"),
        ("pairing", "pairing"),
        ("connection", "connection"),
        ("github", "upstream"),
        ("panicked", "worker_failure"),
        ("missing", "missing_input"),
        ("cancelled", "cancelled"),
    ] {
        if lower.contains(pattern) {
            return tag;
        }
    }
    "failed"
}

pub fn finish<T>(
    operation: &'static str,
    start: Instant,
    res: Result<T, String>,
) -> Result<T, String> {
    if let Ok(mut log) = RECENT.lock() {
        if log.len() == 24 {
            log.pop_front();
        }
        let result = match &res {
            Ok(_) => "ok",
            Err(e) => outcome(e),
        };
        log.push_back(Event {
            operation,
            result,
            elapsed_ms: start.elapsed().as_millis() as u64,
        });
    }
    res
}

#[tauri::command]
pub async fn support_snapshot(
    app: AppHandle,
    path: Option<String>,
    history: bool,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let card = if let Some(path) = path {
            if !list_volumes().iter().any(|v| v.path == path) {
                return Err("Reconnect the selected card or omit card details.".into());
            }
            Some(
                support::inspect(Path::new(&path))
                    .map_err(|_| "Card unavailable. Omit card details to continue.")?,
            )
        } else {
            None
        };
        let session = if history {
            RECENT.lock().ok().map(|s| s.clone())
        } else {
            None
        };
        let identity = &app.config().identifier;
        Ok(serde_json::json!({
            "version":app.package_info().version.to_string(),
            "channel":if identity.ends_with(".dev"){"dev"}else{"release"},
            "revision":env!("AURA_LENS_REVISION"),
            "aura_source_revision":if identity.ends_with(".dev"){Some(env!("AURA_DS_REVISION"))}else{None},
            "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
            "session":session,"card":card
        }))
    })
    .await
    .map_err(|_| "Could not prepare diagnostics.".to_owned())?
}

#[tauri::command]
pub async fn save_support_file(app: AppHandle, report: Option<String>) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (name, ext, data) = if let Some(text) = report {
            if text.len() > 64 * 1024
                || serde_json::from_str::<serde_json::Value>(&text)
                    .ok()
                    .is_none_or(|v| v["schema"] != "aura.support.v1")
            {
                return Err("Check the report preview.".to_string());
            }
            ("Aura-report.json", "json", text.into_bytes())
        } else {
            let path = app
                .path()
                .resource_dir()
                .map_err(|_| "App resources unavailable.")?
                .join("ds/AuraProbe.nds");
            let data =
                fs::read(path).map_err(|_| "The read-only test is available in Lens DEV.")?;
            ("AuraProbe.nds", "nds", data)
        };
        let Some(file) = app
            .dialog()
            .file()
            .set_file_name(name)
            .add_filter(name, &[ext])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file.into_path().map_err(|_| "Choose a local file.")?;
        if path.extension().and_then(|v| v.to_str()) != Some(ext) {
            return Err(format!("Choose a .{ext} filename."));
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| "Choose a new filename in a writable folder.")?;
        if file.write_all(&data).and_then(|_| file.sync_all()).is_err() {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err("Could not save the file. Check free space.".to_string());
        }
        Ok(true)
    })
    .await
    .map_err(|_| "Save dialog unavailable.".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_buffer_omits_raw_errors() {
        let _: Result<(), _> = finish(
            "transfer_game",
            Instant::now(),
            Err("Permission denied on /Users/Alice/Game.nds".to_owned()),
        );
        let log = RECENT.lock().unwrap();
        assert!(
            log.iter()
                .any(|e| e.operation == "transfer_game" && e.result == "permission")
        );
        assert!(!serde_json::to_string(&*log).unwrap().contains("Alice"));
    }
}
