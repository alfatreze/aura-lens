//! Pure, WASI-safe Offline Intent schema and auto-reconciliation diff planner (`D-027`, `D-032`).
//!
//! When a user queues actions while a bound SD card is disconnected (e.g., copying
//! a ROM/patched ROM from the vault, removing an item, or syncing a save), the host
//! records an `OfflineIntentRecord` in SQLite. Whenever any bound SD card reconnects,
//! `reconcile_offline_intents` diffs queued intents against live card & host observations
//! to classify each item as `Ready`, `AlreadySatisfied`, `DriftConflict`, or
//! `BlockedMissingSource` without touching the card.

use crate::patch::HeaderMode;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Read, path::Path};

/// Reads and streams a file through SHA-256 using a bounded buffer (`wasm32-wasip1`-safe).
pub fn sha256_file_if_exists(path: &Path) -> (bool, u64, Option<String>) {
    let Ok(meta) = fs::metadata(path) else {
        return (false, 0, None);
    };
    if !meta.is_file() {
        return (false, 0, None);
    }
    let Ok(mut f) = fs::File::open(path) else {
        return (false, 0, None);
    };
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return (false, 0, None),
        }
    }
    (true, meta.len(), Some(format!("{:x}", hasher.finalize())))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum IntentOpKind {
    CopyToCard,
    PatchAndCopyToCard,
    RemoveFromCard,
    SyncSave,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum IntentStatus {
    Queued,
    Applied,
    Dismissed,
}

/// One patch step inside a non-destructive patch-on-sync specification or recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SyncPatchStep {
    pub patch_path: String,
    pub patch_name: String,
    pub patch_sha256: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub header_mode: HeaderMode,
}

/// Non-destructive patch-on-sync payload attached to `IntentOpKind::PatchAndCopyToCard`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SyncPatchSpec {
    pub steps: Vec<SyncPatchStep>,
    pub expected_output_crc32: Option<String>,
    pub expected_output_sha256: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub expected_output_bytes: Option<u64>,
    pub mod_label: Option<String>,
    pub version: Option<String>,
    pub recipe_id: Option<String>,
}

/// Virtual mod recipe stored without duplicating base ROM bytes inside the host vault.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct SyncPatchRecipe {
    pub id: String,
    pub source_id: String,
    pub base_rel_path: String,
    pub platform_id: Option<String>,
    pub title: String,
    pub output_filename: String,
    pub steps: Vec<SyncPatchStep>,
    pub mod_label: Option<String>,
    pub version: Option<String>,
    pub expected_output_crc32: Option<String>,
    pub expected_output_sha256: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub expected_output_bytes: Option<u64>,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at_unix: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub updated_at_unix: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct OfflineIntentRecord {
    pub id: String,
    pub card_key: String,
    pub card_label: String,
    pub target_id: String,
    pub op_kind: IntentOpKind,
    pub title: String,
    pub source_path: Option<String>,
    pub dest_rel_path: String,
    pub expected_source_sha256: Option<String>,
    pub expected_card_sha256: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub patch_spec: Option<SyncPatchSpec>,
    pub status: IntentStatus,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created_at: i64,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ObservedCardFile {
    pub rel_path: String,
    pub exists: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ObservedHostFile {
    pub path: String,
    pub exists: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes: u64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum ReconcileVerdict {
    Ready,
    AlreadySatisfied,
    DriftConflict,
    BlockedMissingSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ReconcileItem {
    pub intent: OfflineIntentRecord,
    pub verdict: ReconcileVerdict,
    pub reason: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_delta: i64,
    pub card_sha256_now: Option<String>,
    pub host_sha256_now: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ReconcilePlan {
    pub plan_id: String,
    pub card_key: String,
    pub card_label: String,
    pub hardware_id: String,
    pub items: Vec<ReconcileItem>,
    pub ready_count: usize,
    pub satisfied_count: usize,
    pub conflict_count: usize,
    pub blocked_count: usize,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_to_write: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct ReconcileExecuteReport {
    pub applied: usize,
    pub already_satisfied: usize,
    pub skipped: usize,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub bytes_written: u64,
    pub backup_dir: Option<String>,
    pub activity_id: String,
}

/// Normalizes and validates a card-relative destination path (forward slashes, FAT32-safe).
pub fn validate_intent_dest_rel(rel: &str) -> Result<String, String> {
    let trimmed = rel.trim().replace('\\', "/");
    let clean = trimmed.trim_start_matches("./");
    if clean.is_empty() || clean.starts_with('/') {
        return Err("Destination path on card cannot be empty or absolute.".into());
    }
    if clean.contains("//") {
        return Err("Destination path contains an empty folder segment.".into());
    }
    let mut parts = Vec::new();
    for seg in clean.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.starts_with('.') {
            return Err("Destination path cannot contain '.', '..', or hidden segments.".into());
        }
        if seg.len() > 200 {
            return Err("Path segment exceeds the 200-byte SD filesystem limit.".into());
        }
        if seg
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
            || seg.ends_with('.')
            || seg.ends_with(' ')
        {
            return Err(
                "Destination path contains characters not allowed on FAT32/exFAT SD cards.".into(),
            );
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}

fn hash_verdict_tag(v: ReconcileVerdict) -> u8 {
    match v {
        ReconcileVerdict::Ready => 1,
        ReconcileVerdict::AlreadySatisfied => 2,
        ReconcileVerdict::DriftConflict => 3,
        ReconcileVerdict::BlockedMissingSource => 4,
    }
}

/// Pure reconciliation diff across queued offline intents and live observed card/host state.
pub fn reconcile_offline_intents(
    card_key: &str,
    card_label: &str,
    hardware_id: &str,
    intents: &[OfflineIntentRecord],
    observed_card: &BTreeMap<String, ObservedCardFile>,
    observed_host: &BTreeMap<String, ObservedHostFile>,
) -> ReconcilePlan {
    let mut items = Vec::new();
    let mut ready_count = 0usize;
    let mut satisfied_count = 0usize;
    let mut conflict_count = 0usize;
    let mut blocked_count = 0usize;
    let mut bytes_to_write = 0u64;

    let mut hasher = Sha256::new();
    hasher.update(card_key.as_bytes());
    hasher.update([0]);
    hasher.update(hardware_id.as_bytes());

    for intent in intents
        .iter()
        .filter(|i| i.status == IntentStatus::Queued && i.card_key == card_key)
    {
        let card_obs = observed_card.get(&intent.dest_rel_path);
        let card_exists = card_obs.is_some_and(|c| c.exists);
        let card_sha = card_obs.and_then(|c| c.sha256.clone());
        let card_bytes = card_obs.map_or(0, |c| c.bytes);

        let host_obs = intent
            .source_path
            .as_deref()
            .and_then(|p| observed_host.get(p));
        let host_exists = host_obs.is_some_and(|h| h.exists);
        let host_sha = host_obs.and_then(|h| h.sha256.clone());
        let host_bytes = host_obs.map_or(0, |h| h.bytes);

        let (verdict, reason, bytes_delta) = match intent.op_kind {
            IntentOpKind::CopyToCard => {
                if !host_exists || intent.source_path.is_none() {
                    (
                        ReconcileVerdict::BlockedMissingSource,
                        "Host source file is no longer reachable or missing.".into(),
                        0,
                    )
                } else if card_exists && card_sha.is_some() && card_sha == host_sha {
                    (
                        ReconcileVerdict::AlreadySatisfied,
                        "Card already has this exact file (SHA-256 matches).".into(),
                        0,
                    )
                } else if let (Some(exp_src), Some(now_src)) =
                    (&intent.expected_source_sha256, &host_sha)
                    && exp_src != now_src
                {
                    (
                        ReconcileVerdict::DriftConflict,
                        "Host source file changed since this intent was queued.".into(),
                        i64::try_from(host_bytes).unwrap_or(0),
                    )
                } else if card_exists {
                    let msg = match (&intent.expected_card_sha256, &card_sha) {
                        (Some(exp), Some(now)) if exp == now => None,
                        (Some(_), _) => {
                            Some("Card file was modified externally since this intent was queued.")
                        }
                        (None, _) => Some(
                            "Destination file already exists on the card with different contents.",
                        ),
                    };
                    if let Some(reason) = msg {
                        (
                            ReconcileVerdict::DriftConflict,
                            reason.into(),
                            i64::try_from(host_bytes).unwrap_or(0),
                        )
                    } else {
                        (
                            ReconcileVerdict::Ready,
                            "Ready to update file on card.".into(),
                            i64::try_from(host_bytes).unwrap_or(0),
                        )
                    }
                } else {
                    (
                        ReconcileVerdict::Ready,
                        "Ready to copy file to card.".into(),
                        i64::try_from(host_bytes).unwrap_or(0),
                    )
                }
            }
            IntentOpKind::PatchAndCopyToCard => {
                let spec_opt = intent.patch_spec.as_ref().filter(|s| !s.steps.is_empty());
                if !host_exists || intent.source_path.is_none() {
                    (
                        ReconcileVerdict::BlockedMissingSource,
                        "Base ROM file is missing on host.".into(),
                        0,
                    )
                } else if let Some(spec) = spec_opt {
                    let out_bytes = spec.expected_output_bytes.unwrap_or(host_bytes);
                    let out_delta = i64::try_from(out_bytes).unwrap_or(0);
                    let missing_patch = spec.steps.iter().find(|step| {
                        !observed_host
                            .get(&step.patch_path)
                            .is_some_and(|obs| obs.exists)
                    });
                    if let Some(step) = missing_patch {
                        (
                            ReconcileVerdict::BlockedMissingSource,
                            format!("Patch file is missing on host: {}.", step.patch_name),
                            0,
                        )
                    } else if card_exists
                        && card_sha.is_some()
                        && spec.expected_output_sha256.is_some()
                        && card_sha == spec.expected_output_sha256
                    {
                        (
                            ReconcileVerdict::AlreadySatisfied,
                            "Card already has this exact patched ROM (SHA-256 matches).".into(),
                            0,
                        )
                    } else if let (Some(exp_src), Some(now_src)) =
                        (&intent.expected_source_sha256, &host_sha)
                        && exp_src != now_src
                    {
                        (
                            ReconcileVerdict::DriftConflict,
                            "Base ROM changed since patch-on-sync was queued.".into(),
                            out_delta,
                        )
                    } else if let Some(drifted_step) = spec.steps.iter().find(|step| {
                        let obs_sha = observed_host
                            .get(&step.patch_path)
                            .and_then(|obs| obs.sha256.as_ref());
                        matches!((step.patch_sha256.as_ref(), obs_sha), (Some(exp), Some(now)) if exp != now)
                    }) {
                        (
                            ReconcileVerdict::DriftConflict,
                            format!(
                                "Patch file changed since patch-on-sync was queued: {}.",
                                drifted_step.patch_name
                            ),
                            out_delta,
                        )
                    } else if card_exists {
                        let msg = match (&intent.expected_card_sha256, &card_sha) {
                            (Some(exp), Some(now)) if exp == now => None,
                            (Some(_), _) => Some(
                                "Card file was modified externally since patch-on-sync was queued.",
                            ),
                            (None, _) => Some(
                                "Destination file already exists on the card with different contents.",
                            ),
                        };
                        if let Some(reason) = msg {
                            (ReconcileVerdict::DriftConflict, reason.into(), out_delta)
                        } else {
                            (
                                ReconcileVerdict::Ready,
                                "Ready to patch non-destructively in memory and write to card."
                                    .into(),
                                out_delta,
                            )
                        }
                    } else {
                        (
                            ReconcileVerdict::Ready,
                            "Ready to patch non-destructively in memory and write to card.".into(),
                            out_delta,
                        )
                    }
                } else {
                    (
                        ReconcileVerdict::BlockedMissingSource,
                        "Patch-on-sync specification is empty or missing.".into(),
                        0,
                    )
                }
            }
            IntentOpKind::RemoveFromCard => {
                if !card_exists {
                    (
                        ReconcileVerdict::AlreadySatisfied,
                        "Target file is already absent from the card.".into(),
                        0,
                    )
                } else if let (Some(exp), Some(now)) = (&intent.expected_card_sha256, &card_sha)
                    && exp != now
                {
                    (
                        ReconcileVerdict::DriftConflict,
                        "Card file changed since removal was queued; review before deleting."
                            .into(),
                        -(i64::try_from(card_bytes).unwrap_or(0)),
                    )
                } else {
                    (
                        ReconcileVerdict::Ready,
                        "Ready to back up and remove file from card.".into(),
                        -(i64::try_from(card_bytes).unwrap_or(0)),
                    )
                }
            }
            IntentOpKind::SyncSave => {
                if !host_exists || intent.source_path.is_none() {
                    (
                        ReconcileVerdict::BlockedMissingSource,
                        "Host save source file is missing.".into(),
                        0,
                    )
                } else if card_exists && card_sha.is_some() && card_sha == host_sha {
                    (
                        ReconcileVerdict::AlreadySatisfied,
                        "Card save is already up to date.".into(),
                        0,
                    )
                } else if let (Some(exp_card), Some(now_card)) =
                    (&intent.expected_card_sha256, &card_sha)
                    && exp_card != now_card
                    && card_exists
                {
                    (
                        ReconcileVerdict::DriftConflict,
                        "Card save changed while disconnected (conflict with host save).".into(),
                        i64::try_from(host_bytes).unwrap_or(0),
                    )
                } else {
                    (
                        ReconcileVerdict::Ready,
                        "Ready to sync save to card (previous card save backed up).".into(),
                        i64::try_from(host_bytes).unwrap_or(0),
                    )
                }
            }
        };

        match verdict {
            ReconcileVerdict::Ready => {
                ready_count += 1;
                if bytes_delta > 0 {
                    bytes_to_write += bytes_delta as u64;
                }
            }
            ReconcileVerdict::AlreadySatisfied => satisfied_count += 1,
            ReconcileVerdict::DriftConflict => conflict_count += 1,
            ReconcileVerdict::BlockedMissingSource => blocked_count += 1,
        }

        hasher.update([0]);
        hasher.update(intent.id.as_bytes());
        hasher.update([hash_verdict_tag(verdict)]);
        hasher.update(intent.dest_rel_path.as_bytes());
        hasher.update(card_sha.as_deref().unwrap_or("").as_bytes());
        hasher.update([0]);
        hasher.update(host_sha.as_deref().unwrap_or("").as_bytes());
        if let Some(spec) = &intent.patch_spec {
            hasher.update([0]);
            hasher.update(
                spec.expected_output_sha256
                    .as_deref()
                    .unwrap_or("")
                    .as_bytes(),
            );
            for step in &spec.steps {
                let step_obs = observed_host
                    .get(&step.patch_path)
                    .and_then(|h| h.sha256.as_deref())
                    .unwrap_or("");
                hasher.update([0]);
                hasher.update(step.patch_path.as_bytes());
                hasher.update([0]);
                hasher.update(step_obs.as_bytes());
            }
        }

        items.push(ReconcileItem {
            intent: intent.clone(),
            verdict,
            reason,
            bytes_delta,
            card_sha256_now: card_sha,
            host_sha256_now: host_sha,
        });
    }

    let mut warnings = Vec::new();
    if conflict_count > 0 {
        warnings.push(format!(
            "{conflict_count} queued item(s) detected card or host drift and are skipped unless explicitly allowed (overwritten files are backed up first)."
        ));
    }
    if blocked_count > 0 {
        warnings.push(format!(
            "{blocked_count} queued item(s) reference missing host source files and cannot be applied right now."
        ));
    }

    ReconcilePlan {
        plan_id: format!("{:x}", hasher.finalize()),
        card_key: card_key.to_string(),
        card_label: card_label.to_string(),
        hardware_id: hardware_id.to_string(),
        items,
        ready_count,
        satisfied_count,
        conflict_count,
        blocked_count,
        bytes_to_write,
        warnings,
    }
}
