use super::*;
use aura_lens_core::inspect::{empty_setup_root, root_token};
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

type Identity = (String, DeviceTarget);
static REVIEWS: LazyLock<Mutex<BTreeMap<PathBuf, Identity>>> = LazyLock::new(Default::default);
const CHANGED: &str = "The selected card changed. Refresh drives and review the operation again.";

fn snapshot(root: &Path) -> Result<(PathBuf, Identity), String> {
    let token = root_token(root).map_err(|e| e.message)?;
    let path = fs::canonicalize(root).map_err(|e| e.to_string())?;
    if path.parent().is_none() {
        return Err("Select a card, not the system drive.".into());
    }
    let target = detect_card_target(&path);
    #[cfg(target_os = "macos")]
    if path.starts_with("/Volumes") {
        let media = media::mounted_media()
            .get(&path)
            .copied()
            .unwrap_or_default();
        let uf2 = target == DeviceTarget::DspicoUf2
            && verified_uf2(
                &path,
                path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
                media,
            );
        if !uf2
            && (media.fixed_drive()
                || (target == DeviceTarget::Unknown && media != MediaKind::Sd)
                || target == DeviceTarget::DspicoUf2)
        {
            return Err(
                "Select a recognized card at its mount point. Check the SD reader and file system."
                    .into(),
            );
        }
    }
    if token != root_token(&path).map_err(|e| e.message)? {
        return Err(CHANGED.into());
    }
    Ok((path, (token, target)))
}

/// Cache the identity only on deliberate inspection. Listing drives must never rebind it.
pub fn review_root(root: &Path) -> Result<(), String> {
    let (path, id) = snapshot(root)?;
    if id.1 == DeviceTarget::Unknown {
        return Err("Identify the card before making changes.".into());
    }
    let mut reviews = REVIEWS.lock().map_err(|_| CHANGED)?;
    if reviews.get(&path).is_some_and(|old| *old != id) {
        return Err(CHANGED.into());
    }
    reviews.insert(path, id);
    Ok(())
}

pub fn bind_report(report: &aura_lens_core::CardReport) -> Result<(), String> {
    let (path, id) = snapshot(Path::new(&report.card_path))?;
    if id != (report.root_token.clone(), report.detected_target) {
        return Err(CHANGED.into());
    }
    if id.1 == DeviceTarget::Unknown {
        if report.target == DeviceTarget::Unknown {
            return Ok(());
        }
        if !report.is_empty || !empty_setup_root(&path) || !is_sd(&path) {
            return Err("New setup requires an empty SD card in a recognized reader.".into());
        }
    }
    REVIEWS.lock().map_err(|_| CHANGED)?.insert(path, id);
    Ok(())
}

fn is_sd(path: &Path) -> bool {
    media::mounted_media().get(path) == Some(&MediaKind::Sd)
}

pub fn require_review(root: &Path, allow_setup: bool) -> Result<(), String> {
    let (path, id) = snapshot(root)?;
    if REVIEWS.lock().map_err(|_| CHANGED)?.get(&path) != Some(&id) {
        return Err(CHANGED.into());
    }
    if id.1 == DeviceTarget::Unknown && (!allow_setup || !empty_setup_root(&path) || !is_sd(&path))
    {
        return Err("Select an identified card or review setup on an empty SD card.".into());
    }
    Ok(())
}

/// Consult only an existing review for diagnostic labels. Never probe a disconnected volume.
pub fn reviewed_target(path: &Path) -> Option<DeviceTarget> {
    REVIEWS.lock().ok()?.get(path).map(|(_, target)| *target)
}

/// Also used by standalone CLI jobs which may have their own review token.
pub fn check_reviewed_root(root: &Path) -> Result<(), String> {
    let path = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let expected = REVIEWS.lock().map_err(|_| CHANGED)?.get(&path).cloned();
    if let Some(expected) = expected {
        if snapshot(root)?.1 != expected {
            return Err(CHANGED.into());
        }
    } else if path.starts_with("/Volumes") {
        let (_, id) = snapshot(root)?;
        if id.1 == DeviceTarget::Unknown && !empty_setup_root(root) {
            return Err(CHANGED.into());
        }
    }
    Ok(())
}

pub fn check_plan_root(root: &Path, plan: &aura_lens_core::MigrationPlan) -> Result<(), String> {
    let Some((reviewed, token, target)) = &plan.reviewed_root else {
        return Err(CHANGED.into());
    };
    let (path, id) = snapshot(root)?;
    if path != fs::canonicalize(reviewed).map_err(|_| CHANGED)? || &id.0 != token || &id.1 != target
    {
        return Err(CHANGED.into());
    }
    if *target == DeviceTarget::Unknown && (!empty_setup_root(&path) || !is_sd(&path)) {
        return Err("Setup requires an empty SD card.".into());
    }
    let payload = serde_json::to_vec(&(&plan.reviewed_root, &plan.phase, &plan.operations))
        .map_err(|e| e.to_string())?;
    if aura_lens_core::sha256_hex(&payload)[..16] != plan.plan_id {
        return Err("Plan changed. Review it again.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_reused_path_and_changed_target() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("card");
        fs::create_dir_all(root.join("Nintendo 3DS")).unwrap();
        review_root(&root).unwrap();
        require_review(&root, false).unwrap();
        fs::rename(&root, temp.path().join("old")).unwrap();
        fs::create_dir_all(root.join("Nintendo 3DS")).unwrap();
        assert!(check_reviewed_root(&root).is_err());
        assert!(review_root(&root).is_err());
        bind_report(&aura_lens_core::inspect::inspect_card(&root).unwrap()).unwrap();
        fs::remove_dir(root.join("Nintendo 3DS")).unwrap();
        assert!(require_review(&root, true).is_err());
    }
    #[test]
    fn arbitrary_folder_never_enables_new_card_writes() {
        let temp = tempfile::tempdir().unwrap();
        for populated in [false, true] {
            if populated {
                fs::write(temp.path().join("important"), b"keep").unwrap();
            }
            let report = aura_lens_core::inspect::inspect_card_for_target(
                temp.path(),
                Some(DeviceTarget::DspicoSd),
            )
            .unwrap();
            assert!(bind_report(&report).is_err());
        }
    }
}
