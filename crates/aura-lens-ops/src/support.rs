//! Allowlisted facts only. Never return the input strings or log lines to the caller.
pub mod intake;
use crate::batch;
use aura_lens_core::DeviceTarget;
use serde::Serialize;
use std::{fs, io::Read, path::Path};

#[derive(Serialize, Debug)]
pub struct CardFacts {
    target: DeviceTarget,
    files: Vec<&'static str>,
    aura: Events,
    bridge: Events,
}

#[derive(Default, Serialize, Debug)]
struct Events {
    status: &'static str,
    boot: Option<&'static str>,
    recent: Vec<&'static str>,
    warnings: usize,
    errors: usize,
}

const AURA: &[&str] = &[
    "AURA.boot_n3ds",
    "AURA.boot_o3ds",
    "AURA.boot_unknown",
    "DS1.path_invalid",
    "DS1.save_probe_failed",
    "DS1.binding_failed",
    "DS1.legacy_probe_failed",
    "DS1.migration_failed",
    "DS1.ini_failed",
    "DS1.slot_selected",
    "DS1.slot_changed",
    "DS1.sd_selected",
    "DS1.bridge_missing",
    "DS1.runtime_missing",
    "DS1.rom_invalid",
    "DS1.recovery_blocked",
    "DS1.save_collision",
    "DS1.legacy_conflict",
    "DS1.save_blocked",
    "DS1.state_failed",
    "DS1.request_failed",
    "DS1.bridge_armed",
];
const BRIDGE: &[&str] = &[
    "DS1.boot",
    "DS1.request_expired",
    "DS1.request_invalid",
    "DS1.request",
    "DS1.claim_failed",
    "DS1.bootstrap_invalid",
    "DS1.restore_failed",
    "DS1.stage_failed",
    "DS1.handoff_started",
    "DS1.handoff_failed",
];

fn events(root: &Path, rel: &str, bridge: bool) -> Events {
    let mut result = Events {
        status: "unavailable",
        ..Default::default()
    };
    if batch::directory(root, rel, false).is_err() {
        return result;
    }
    let path = root.join(rel);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            result.status = "absent";
            return result;
        }
        Err(_) => return result,
    };
    if !meta.is_file() || meta.len() > 128 * 1024 {
        return result;
    }
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let Ok(f) = options.open(path) else {
        return result;
    };
    if !f
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 128 * 1024)
    {
        return result;
    };
    let mut bytes = Vec::new();
    if f.take(128 * 1024 + 1).read_to_end(&mut bytes).is_err() || bytes.len() > 128 * 1024 {
        return result;
    }
    result.status = "read";
    let allowed = if bridge { BRIDGE } else { AURA };
    for line in bytes.split(|&v| v == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let message = if bridge {
            line.strip_prefix(b"[TWL] ")
        } else if let Some(msg) = line.strip_prefix(b"[WARN] ") {
            result.warnings += 1;
            Some(msg)
        } else if let Some(msg) = line.strip_prefix(b"[ERR] ") {
            result.errors += 1;
            Some(msg)
        } else {
            line.strip_prefix(b"[INFO] ")
        };
        if let Some(code) = allowed.iter().find(|code| Some(code.as_bytes()) == message) {
            if matches!(
                *code,
                "DS1.boot" | "AURA.boot_n3ds" | "AURA.boot_o3ds" | "AURA.boot_unknown"
            ) {
                // Older runs can include an already-resolved error.
                result.recent.clear();
                result.boot = Some(*code);
                result.errors = 0;
                result.warnings = 0;
            }
            if bridge
                && (code.ends_with("_failed")
                    || matches!(
                        *code,
                        "DS1.bootstrap_invalid" | "DS1.request_expired" | "DS1.request_invalid"
                    ))
            {
                result.errors += 1;
            }
            if result.recent.len() == 16 {
                result.recent.remove(0);
            }
            result.recent.push(*code);
        }
    }
    result
}

pub fn inspect(root: &Path) -> Result<CardFacts, String> {
    let mount = batch::mount(root)?;
    let mut files = Vec::new();
    for (name, rel) in [
        ("boot_firm", "boot.firm"),
        ("aura_3dsx", "3ds/Aura/Aura.3dsx"),
        ("aura_installer", "cias/Aura.cia"),
        ("bridge_staged", "_aura/AURA_TWL_BRIDGE.nds"),
        ("ds_request_pending", "_aura/ds/pending.ini"),
        (
            "bootstrap_transaction",
            "_aura/backups/nds-bootstrap.tx.json",
        ),
        ("bootstrap", "_nds/nds-bootstrap-release.nds"),
        ("save_size_table", "_aura/ds/ROMList.h"),
        ("cart_loader7", "_pico/picoLoader7.bin"),
        ("cart_loader9", "_pico/picoLoader9.bin"),
        ("picoboot", "_picoboot.nds"),
    ] {
        if batch::directory(root, rel, false).is_ok()
            && fs::symlink_metadata(root.join(rel)).is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            files.push(name);
        }
    }
    let aura = events(root, "_aura/logs/aura.log", false);
    let bridge = events(root, "_aura/logs/twl_bridge.log", true);
    if batch::mount(root)? != mount {
        return Err("The card changed. Please review again.".into());
    }
    Ok(CardFacts {
        target: mount.target,
        files,
        aura,
        bridge,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_only_contains_allowlisted_evidence() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        fs::create_dir(d.join("Nintendo 3DS")).unwrap();
        fs::create_dir_all(d.join("_aura/logs")).unwrap();
        fs::write(d.join("_aura/logs/aura.log"),b"[INFO] DS1.sd_selected\n[WARN] Alice 123456 192.168.10.2\n[ERR] /Users/Private/Game.nds\n[INFO] DS1.sd_selected secret\n[WARN] DS1.save_blocked\n").unwrap();
        fs::write(
            d.join("_aura/logs/twl_bridge.log"),
            b"[TWL] DS1.request\n[TWL] /roms/private.nds\n[TWL] DS1.handoff_started\n",
        )
        .unwrap();
        let result = inspect(d).unwrap();
        assert_eq!(result.aura.recent, ["DS1.sd_selected", "DS1.save_blocked"]);
        assert_eq!(result.bridge.recent, ["DS1.request", "DS1.handoff_started"]);
        assert_eq!(result.aura.warnings, 2);
        assert_eq!(result.aura.errors, 1);
        let report = serde_json::to_string(&result).unwrap();
        for secret in [
            "Alice",
            "123456",
            "192.168",
            "private",
            "secret",
            ".nds",
            "Users",
            d.to_str().unwrap(),
        ] {
            assert!(!report.contains(secret));
        }
    }
    #[test]
    fn only_counts_recognized_bridge_failures_in_the_last_run() {
        let t = tempfile::tempdir().unwrap();
        let log = t.path().join("test");
        fs::write(&log, b"[TWL] DS1.handoff_failed\n[TWL] DS1.boot\n[TWL] DS1.bootstrap_invalid\n[TWL] DS1.stage_failed\n[TWL] DS1.secret_failed\n[TWL] DS1.handoff_failed\n").unwrap();
        let data = events(t.path(), "test", true);
        assert_eq!(data.errors, 3);
        assert_eq!(data.boot, Some("DS1.boot"));
        assert!(!data.recent.contains(&"DS1.secret_failed"));
        fs::write(log,b"[INFO] AURA.boot_o3ds\n[ERR] secret\n[INFO] AURA.boot_n3ds\n[WARN] DS1.binding_failed\n").unwrap();
        let data = events(t.path(), "test", false);
        assert_eq!(data.errors, 0);
        assert_eq!(data.warnings, 1);
        assert_eq!(data.boot, Some("AURA.boot_n3ds"));
        assert_eq!(data.recent, ["AURA.boot_n3ds", "DS1.binding_failed"]);
    }

    #[test]
    fn log_evidence_is_bounded() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("test"), "[TWL] DS1.request\n".repeat(100)).unwrap();
        assert_eq!(events(t.path(), "test", true).recent.len(), 16);
        fs::write(t.path().join("test"), vec![0; 131073]).unwrap();
        assert_eq!(events(t.path(), "test", true).status, "unavailable");
    }
    #[cfg(unix)]
    #[test]
    fn refuses_linked_logs() {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("test"), "[TWL] DS1.request\n").unwrap();
        let t = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), t.path().join("logs")).unwrap();
        assert_eq!(events(t.path(), "logs/test", true).status, "unavailable");
    }
}
