use aura_lens_ops::{support, volumes::list_volumes};
use serde::Serialize;
use std::{collections::VecDeque, fs, io::Write, path::Path, sync::Mutex, time::Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Serialize)]
struct Event {
    operation: &'static str,
    target_kind: &'static str,
    result: &'static str,
    elapsed_ms: u64,
}
static RECENT: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());

fn outcome(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    for (pattern, tag) in [
        ("unknowncommit", "unknown_commit"),
        ("partialpack", "unknown_commit"),
        ("ack authentication", "unknown_commit"),
        (":timed_out:", "timeout"),
        ("timed out", "timeout"),
        ("timeout", "timeout"),
        ("unresolved_sd_job", "volume_busy"),
        ("already writing", "volume_busy"),
        ("not enough free space", "storage_full"),
        ("insufficient space", "storage_full"),
        ("permission denied", "permission"),
        ("operation not permitted", "permission"),
        ("read-only", "read_only"),
        ("no space", "storage_full"),
        ("checksum", "checksum"),
        ("sha-256", "checksum"),
        ("changed", "changed_since_review"),
        ("pairing", "pairing"),
        ("locked after", "pairing"),
        ("declined", "declined"),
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
    finish_at(operation, start, res, "")
}

pub fn finish_at<T>(
    operation: &'static str,
    start: Instant,
    res: Result<T, String>,
    key: &str,
) -> Result<T, String> {
    use aura_lens_core::DeviceTarget;
    let target_kind = if key.starts_with("air:")
        || operation.starts_with("air_sync")
        || operation.starts_with("secure_")
    {
        "air"
    } else {
        match aura_lens_ops::volumes::reviewed_target(Path::new(key)) {
            Some(DeviceTarget::Nintendo3ds) => "3ds",
            Some(DeviceTarget::DspicoUf2) => "uf2",
            Some(DeviceTarget::Unknown) | None => "unknown",
            Some(_) => "flashcart",
        }
    };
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
            target_kind,
            result,
            elapsed_ms: start.elapsed().as_millis() as u64,
        });
    }
    res
}

#[tauri::command]
pub fn support_destination() -> Option<String> {
    support::intake::destination()
}

#[tauri::command]
pub fn support_preview(report: String) -> Result<String, String> {
    support::intake::preview(&report)
}

#[tauri::command]
pub async fn submit_support_report(
    origin: String,
    code: String,
    report: String,
    confirmed: bool,
) -> Result<String, String> {
    support::intake::exchange(&origin, code, Some(report), confirmed)
        .await?
        .ok_or_else(|| "Missing confirmation.".into())
}

#[tauri::command]
pub async fn delete_support_report(
    origin: String,
    code: String,
    confirmed: bool,
) -> Result<(), String> {
    support::intake::exchange(&origin, code, None, confirmed)
        .await
        .map(|_| ())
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
            "aura_source_revision":env!("AURA_DS_REVISION"),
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
            let timestamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            (
                format!("Aura-report-{timestamp}.json"),
                "json",
                text.into_bytes(),
            )
        } else {
            let path = app
                .path()
                .resource_dir()
                .map_err(|_| "App resources unavailable.")?
                .join("ds");
            let data = aura_lens_ops::ds_support::bundled_file(&path, "AuraProbe.nds")?;
            ("AuraProbe.nds".to_string(), "nds", data)
        };
        let Some(file) = app
            .dialog()
            .file()
            .set_file_name(&name)
            .add_filter(&name, &[ext])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file.into_path().map_err(|_| "Choose a local file.")?;
        save_selected_file(&path, ext, &data)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Save dialog unavailable.".to_string())?
}

// The native save panel confirms replacements. Never truncate an existing
// destination if writing, flushing or validating the staged file fails.
fn save_selected_file(path: &Path, ext: &str, data: &[u8]) -> Result<(), String> {
    if !path
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|v| v.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Choose a .{ext} filename."));
    }
    let exists = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        _ => return Err("Choose a regular file in a writable folder.".into()),
    };
    let folder = path.parent().ok_or("Choose a local file.")?;
    let mut tmp =
        tempfile::NamedTempFile::new_in(folder).map_err(|_| "Choose a writable folder.")?;
    tmp.write_all(data)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| "Could not save the file. Check free space.")?;
    if exists {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    }
    .map_err(|_| "Could not finish saving. Choose another filename.")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_specific_failures_before_generic_wrappers() {
        for (error, tag) in [
            (
                "UNRESOLVED_SD_JOB:backup_card:timed_out:Timed out waiting",
                "timeout",
            ),
            ("UNRESOLVED_SD_JOB:backup_card:running", "volume_busy"),
            ("Not enough free space on the card", "storage_full"),
            (
                "Aura 3DS declined push: ERR:Invalid pairing code HMAC",
                "pairing",
            ),
            (
                "Aura 3DS declined push: ERR:Locked after 3 attempts",
                "pairing",
            ),
            ("Aura 3DS declined push: ERR:user", "declined"),
            ("UnknownCommit: connection timed out", "unknown_commit"),
            ("ACK authentication failed", "unknown_commit"),
            ("operation not permitted", "permission"),
            ("Server unreachable", "failed"),
        ] {
            assert_eq!(outcome(error), tag);
        }
    }

    #[test]
    fn atomic_export_replaces_selected_regular_file_and_rejects_links() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("report.JSON");
        save_selected_file(&path, "json", b"old").unwrap();
        save_selected_file(&path, "json", b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(save_selected_file(&path, "nds", b"no").is_err());
        #[cfg(unix)]
        {
            let alias = t.path().join("alias.json");
            std::os::unix::fs::symlink(&path, &alias).unwrap();
            assert!(save_selected_file(&alias, "json", b"no").is_err());
            assert_eq!(fs::read(&path).unwrap(), b"new");
        }
    }

    #[test]
    fn air_diagnostics_do_not_serialize_host_addresses() {
        finish_at("review_games", Instant::now(), Ok(()), "air:192.168.10.11").unwrap();
        let log = RECENT.lock().unwrap();
        assert!(
            log.iter()
                .any(|e| e.operation == "review_games" && e.target_kind == "air")
        );
        assert!(!serde_json::to_string(&*log).unwrap().contains("192.168"));
    }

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
