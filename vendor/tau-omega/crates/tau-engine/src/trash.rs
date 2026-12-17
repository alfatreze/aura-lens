//! Safe Trash Quarantine domain models and non-colliding restore helpers (`D-027`).

use crate::library_source::VaultItemRecord;

/// Quarantined ROM or mod entry moved into `<vault_root>/.tau-trash/<id>/<filename>`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct TrashQuarantineRecord {
    pub id: String,
    pub source_id: String,
    pub original_rel_path: String,
    pub trash_rel_path: String,
    pub platform_id: Option<String>,
    pub title: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub sha256: Option<String>,
    pub reason: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub quarantined_at_unix: i64,
}

/// Result returned when restoring an item out of `.tau-trash`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct TrashRestoreResult {
    pub restored_rel_path: String,
    pub renamed_on_collision: bool,
    pub item: VaultItemRecord,
}

/// Summary returned after permanently purging trash entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct TrashPurgeReport {
    pub purged_count: usize,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub freed_bytes: u64,
}

/// Computes a non-colliding relative path when restoring `original_rel` to a vault folder.
pub fn non_colliding_restore_rel(
    original_rel: &str,
    mut exists: impl FnMut(&str) -> bool,
) -> String {
    if !exists(original_rel) {
        return original_rel.to_string();
    }
    let (dir, fname) = match original_rel.rfind('/') {
        Some(idx) => (&original_rel[..=idx], &original_rel[idx + 1..]),
        None => ("", original_rel),
    };
    let (stem, ext) = match fname.rfind('.') {
        Some(dot) if dot > 0 => (&fname[..dot], &fname[dot..]),
        _ => (fname, ""),
    };
    let first = format!("{dir}{stem} (restored){ext}");
    if !exists(&first) {
        return first;
    }
    for n in 2..10_000u32 {
        let candidate = format!("{dir}{stem} (restored {n}){ext}");
        if !exists(&candidate) {
            return candidate;
        }
    }
    format!("{dir}{stem} (restored-overflow){ext}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn non_colliding_restore_rel_avoids_overwrites() {
        let occupied = HashSet::from([
            "snes/Chrono Trigger (USA).sfc",
            "snes/Chrono Trigger (USA) (restored).sfc",
        ]);
        assert_eq!(
            non_colliding_restore_rel("gba/Mother 3.gba", |p| occupied.contains(p)),
            "gba/Mother 3.gba"
        );
        assert_eq!(
            non_colliding_restore_rel("snes/Chrono Trigger (USA).sfc", |p| occupied.contains(p)),
            "snes/Chrono Trigger (USA) (restored 2).sfc"
        );
        assert_eq!(
            non_colliding_restore_rel("readme", |p| p == "readme"),
            "readme (restored)"
        );
    }
}
