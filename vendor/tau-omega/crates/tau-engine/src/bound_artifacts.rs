//! Typed Path-Bound Artifact Graph (`Move-with-Dependents` invariant, `D-027`).
//!
//! Ensures moving, renaming, or deduplicating any asset evaluates all bound dependents:
//! Re-key, Rebuild, WarnAndReKey, or Refuse — never leaving silent orphans on disk.

/// Classification of a dependent artifact tied to a primary deployed ROM/audio/core asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum BoundArtifactKind {
    SaveData,
    Savestate,
    PresetOrCheat,
    LibraryMedia,
    DerivedIndex,
    OpaqueSettings,
}

/// Deterministic action required for a bound dependent when the parent asset moves or renames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "snake_case"))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub enum BoundResolutionKind {
    ReKey,
    WarnAndReKey,
    Rebuild,
    Refuse,
}

/// Planned operation for one bound artifact discovered alongside a primary asset.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct BoundArtifactAction {
    pub kind: BoundArtifactKind,
    pub resolution: BoundResolutionKind,
    pub from_rel: String,
    pub to_rel: Option<String>,
    pub note: String,
}

/// Complete dependency plan produced before moving or renaming a primary deployed file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export))]
pub struct BoundMovePlan {
    pub from_rel: String,
    pub to_rel: String,
    pub blocked: bool,
    pub block_reason: Option<String>,
    pub actions: Vec<BoundArtifactAction>,
}

fn stem_of(rel: &str) -> &str {
    let fname = rel.rsplit('/').next().unwrap_or(rel);
    fname.rsplit_once('.').map(|(s, _)| s).unwrap_or(fname)
}

fn dir_of(rel: &str) -> &str {
    rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

fn ext_lc(rel: &str) -> String {
    rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
}

fn replace_file_stem(orig_rel: &str, old_stem: &str, new_stem: &str, new_dir: &str) -> String {
    let fname = orig_rel.rsplit('/').next().unwrap_or(orig_rel);
    let suffix = fname.strip_prefix(old_stem).unwrap_or(fname);
    if new_dir.is_empty() {
        format!("{new_stem}{suffix}")
    } else {
        format!("{new_dir}/{new_stem}{suffix}")
    }
}

/// Evaluates all `related_files` against a proposed rename/move from `from_rel` to `to_rel`.
pub fn plan_bound_move(from_rel: &str, to_rel: &str, related_files: &[String]) -> BoundMovePlan {
    let old_norm = from_rel.replace('\\', "/");
    let new_norm = to_rel.replace('\\', "/");
    let old_stem = stem_of(&old_norm);
    let new_stem = stem_of(&new_norm);
    let new_dir = dir_of(&new_norm);

    let mut actions = Vec::new();
    let mut blocked = false;
    let mut block_reason = None;

    for raw in related_files {
        let rel = raw.replace('\\', "/");
        if rel == old_norm {
            continue;
        }
        let lower = rel.to_ascii_lowercase();
        let ext = ext_lc(&rel);
        let rel_stem = stem_of(&rel);

        if lower.ends_with("tau-library.tdb") || ext == "lpl" {
            actions.push(BoundArtifactAction {
                kind: BoundArtifactKind::DerivedIndex,
                resolution: BoundResolutionKind::Rebuild,
                from_rel: rel,
                to_rel: None,
                note: "Mark derived index dirty and rebuild atomically.".into(),
            });
            continue;
        }

        if lower.contains("/settings/") && matches!(ext.as_str(), "bin" | "dat" | "cfg") {
            blocked = true;
            if block_reason.is_none() {
                block_reason = Some(format!(
                    "Opaque core-written settings file '{}' cannot be safely re-keyed without explicit override.",
                    rel
                ));
            }
            actions.push(BoundArtifactAction {
                kind: BoundArtifactKind::OpaqueSettings,
                resolution: BoundResolutionKind::Refuse,
                from_rel: rel,
                to_rel: None,
                note: "Refuse move: core manages opaque settings by path.".into(),
            });
            continue;
        }

        if !rel_stem.eq_ignore_ascii_case(old_stem)
            && !rel_stem
                .to_ascii_lowercase()
                .starts_with(&format!("{}_", old_stem.to_ascii_lowercase()))
        {
            continue;
        }

        match ext.as_str() {
            "sav" | "srm" | "eep" | "fla" => actions.push(BoundArtifactAction {
                kind: BoundArtifactKind::SaveData,
                resolution: BoundResolutionKind::ReKey,
                to_rel: Some(replace_file_stem(&rel, old_stem, new_stem, new_dir)),
                from_rel: rel,
                note: "Re-key battery save atomically with ROM.".into(),
            }),
            "sta" | "ss" | "state" => actions.push(BoundArtifactAction {
                kind: BoundArtifactKind::Savestate,
                resolution: BoundResolutionKind::WarnAndReKey,
                to_rel: Some(replace_file_stem(&rel, old_stem, new_stem, new_dir)),
                from_rel: rel,
                note: "Re-key savestate; check FPGA/core version compatibility before loading."
                    .into(),
            }),
            "cht" | "pal" | "cfg" => actions.push(BoundArtifactAction {
                kind: BoundArtifactKind::PresetOrCheat,
                resolution: BoundResolutionKind::ReKey,
                to_rel: Some(replace_file_stem(&rel, old_stem, new_stem, new_dir)),
                from_rel: rel,
                note: "Re-key companion cheat/palette preset.".into(),
            }),
            "png" | "jpg" | "jpeg" => actions.push(BoundArtifactAction {
                kind: BoundArtifactKind::LibraryMedia,
                resolution: BoundResolutionKind::ReKey,
                to_rel: Some(replace_file_stem(&rel, old_stem, new_stem, new_dir)),
                from_rel: rel,
                note: "Re-key game artwork alongside renamed ROM.".into(),
            }),
            _ => {}
        }
    }

    BoundMovePlan {
        from_rel: old_norm,
        to_rel: new_norm,
        blocked,
        block_reason,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rekeys_saves_rebuilds_index_and_refuses_opaque_settings() {
        let files = vec![
            "Assets/gba/common/Metroid Zero.sav".into(),
            "Saves/gba/Metroid Zero.sta".into(),
            "Assets/gba/common/Metroid Zero.cht".into(),
            "Assets/gba/common/tau-library.tdb".into(),
        ];
        let plan = plan_bound_move(
            "Assets/gba/common/Metroid Zero.gba",
            "Assets/gba/common/Metroid - Zero Mission.gba",
            &files,
        );
        assert!(!plan.blocked);
        assert_eq!(plan.actions.len(), 4);
        assert_eq!(plan.actions[0].resolution, BoundResolutionKind::ReKey);
        assert_eq!(
            plan.actions[0].to_rel.as_deref(),
            Some("Assets/gba/common/Metroid - Zero Mission.sav")
        );
        assert_eq!(plan.actions[3].resolution, BoundResolutionKind::Rebuild);

        let blocked_plan = plan_bound_move(
            "Assets/gba/common/Metroid Zero.gba",
            "Assets/gba/common/Metroid - Zero Mission.gba",
            &["Cores/spiritualized.GBA/settings/opaque.bin".into()],
        );
        assert!(blocked_plan.blocked);
        assert_eq!(
            blocked_plan.actions[0].resolution,
            BoundResolutionKind::Refuse
        );
    }
}
