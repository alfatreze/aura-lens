use super::{ActiveVolumeJobs, run_tracked_blocking_job};
use aura_lens_core::{
    DeviceTarget, ShellFamily, SwitcherConfig,
    inspect::{detect_card_target, root_token},
    validate_switcher_config,
    verify::resolve_confined_card_path,
};
use aura_lens_ops::{ds_support::bundled_file, volumes::check_reviewed_root};
use serde::Serialize;
use std::{fs, io::Read, path::Path};
use tauri::{AppHandle, Manager, State};

#[derive(Serialize)]
pub struct Versions {
    files: Vec<Component>,
}
#[derive(Serialize)]
struct Component {
    label: &'static str,
    path: String,
    status: &'static str,
    review: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    native: Option<NativeStatus>,
}

use aura_lens_ops::aura_version::{NativeStatus, cia_build, receipt};

// A different file alone is never evidence of an upgrade. Only recognise
// previous program files, never a card fingerprint, player ID or log.
fn previous(name: &str, data: &[u8]) -> bool {
    const LEGACY: &[(&str, &str)] = &[
        (
            "Aura.cia",
            "4edf43349bf3c63f9e0680c2ac9cf7279cb8fca792bf8011d404091b419fa6a7",
        ),
        (
            "Aura.3dsx",
            "1b2d721bc864fc85d882770a70a05a22d685fd1ae2dc74680d873dbb14570bcb",
        ),
        (
            "Aura.3dsx",
            "590dd75c5da74857f5c0f90ed9825c3f9d1b25a9ef02b196fd79384377888beb",
        ),
        (
            "Aura.cia",
            "4b54f410fbe604eff1faac4ee96729b90d040873f50ec030bf0773bb6a9740ce",
        ),
        (
            "Aura.3dsx",
            "099152453ad783960b5d4514017a363df04e2976f23aaf0ab5ffd01dd3010c88",
        ),
        (
            "Aura.cia",
            "94ea0158535df0cf35b615d1e4ec4ff59685e4bab1b963afbfe850b99a3e4a01",
        ),
        (
            "Aura.3dsx",
            "1cef45b84aafb3fb1370aeebac04aff091f2412d49af11fd245865f01b68cead",
        ),
        (
            "Aura.cia",
            "e798c124f53af7189f569000cb1c2bdd397c552e5c2c240b77b1ebcb53f3881e",
        ),
        (
            "Aura.3dsx",
            "e119169fe7abf7017648f41b7bf5651bd278fda9e9854a0221c7ee36d1b65784",
        ),
        (
            "Aura.cia",
            "42366ca2f8262bb414b76a05386a18fb181522f8f5b585f15120fd575a3bb6d8",
        ),
        (
            "AURA_TWL_BRIDGE.nds",
            "d9e7f6974fc71a3a9c3d6240035eabe23344bc51b85f4f0dfecd59d2b4367c4c",
        ),
        (
            "Aura.3dsx",
            "25bbcb4e0ff126abed7d358362c2d81e18a051626a4f1ee6b2200155666c2603",
        ),
        (
            "Aura.3dsx",
            "ef28317c5a6b6345a6a06f476a7b6dab232fe1104fffcee9eb557add8f9664d9",
        ),
        (
            "Aura.3dsx",
            "85ca626192a3968a4b22eb895d432d5d4b377285ecbd1ef466427bc8d7f3e8c9",
        ),
        (
            "Aura.cia",
            "e19b888ac004e4fafb20bb73ba297f4f8ebacad97e3b626d0cdda7fe0fb0043e",
        ),
        (
            "Aura.cia",
            "62e431eb668371741c9d7a7b3e567e60a88d93bf7e387a16e048b15daf79ccae",
        ),
        (
            "Aura.cia",
            "e1420dc41ce98478bbec7769f957fe8426ac90cb2760024079280b63484abffe",
        ),
        (
            "AURA_TWL_BRIDGE.nds",
            "a7835c2968a9d144e05ed7c1a59955fe42d97005a59bbc416cdd4a5bd12ebbbf",
        ),
        (
            "AURA_TWL_BRIDGE.nds",
            "bcbd422a878499bdceef4605f606cdbfcf6560b1ad2d9ac441db450334a6daf6",
        ),
    ];
    let hash = aura_lens_core::verify::sha256_hex(data);
    LEGACY.contains(&(name, hash.as_str()))
}

fn classify(name: &str, data: &[u8], expected: &[u8]) -> &'static str {
    if data == expected {
        return "same";
    }
    if matches!(name, "Aura.aup" | "card.aup")
        && data.starts_with(b"AURADEV1")
        && data.len() > 512
        && expected.len() > 512
    {
        let cmp = classify("Aura.cia", &data[512..], &expected[512..]);
        return if cmp == "same" { "different" } else { cmp };
    }
    if previous(name, data) {
        return "older";
    }
    if name == "Aura.cia"
        && let (Some(a), Some(b)) = (cia_build(data), cia_build(expected))
    {
        if a > b {
            return "newer";
        }
        if a < b {
            return "older";
        }
    }
    "different"
}
fn fingerprint(root: &Path, path: &str, expected: &[u8]) -> (&'static str, String) {
    let Ok(target) = resolve_confined_card_path(root, path) else {
        return ("unknown", String::new());
    };
    const LIMIT: u64 = 16 << 20;
    match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ("missing", String::new()),
        Ok(m) if m.is_file() && m.len() <= LIMIT => {
            let mut data = Vec::new();
            match fs::File::open(target).and_then(|f| f.take(m.len() + 1).read_to_end(&mut data)) {
                Ok(_) if data.len() as u64 == m.len() => (
                    classify(path.rsplit('/').next().unwrap_or(""), &data, expected),
                    aura_lens_core::verify::sha256_hex(&data),
                ),
                _ => ("unknown", String::new()),
            }
        }
        _ => ("unknown", String::new()),
    }
}

fn compare(root: &Path, path: &str, expected: &[u8]) -> &'static str {
    fingerprint(root, path, expected).0
}

fn lite_locations(root: &Path) -> Result<Vec<String>, String> {
    let conf = resolve_confined_card_path(root, "_switcher/config.json")?;
    let mut list = Vec::<String>::new();
    match fs::symlink_metadata(&conf) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Ok(m) if m.is_file() && m.len() <= 262144 => {
            let mut bytes = Vec::new();
            fs::File::open(&conf)
                .and_then(|f| f.take(262145).read_to_end(&mut bytes))
                .map_err(|e| e.to_string())?;
            if bytes.len() > 262144 {
                return Err("Switcher configuration too large.".into());
            }
            let mut cfg: SwitcherConfig = serde_json::from_slice(&bytes)
                .map_err(|_| "Review the Lumen configuration first.")?;
            validate_switcher_config(&mut cfg).map_err(|e| e.message)?;
            for shell in cfg.shells {
                if shell.family != ShellFamily::AuraLite {
                    continue;
                }
                let name = shell.nds_path.trim_start_matches('/');
                if !list.iter().any(|p| p.eq_ignore_ascii_case(name)) {
                    list.push(name.to_owned())
                }
            }
        }
        _ => return Err("Check the Lumen configuration on the card.".into()),
    }
    if list.is_empty() {
        list.push("LAUNCHER.nds".to_owned())
    }
    Ok(list)
}

fn inspect(root: &Path, bundle: &Path, token: &str) -> Result<Versions, String> {
    let check = || {
        check_reviewed_root(root)?;
        if token.is_empty() || root_token(root).map_err(|e| e.message)? != token {
            return Err("The card changed. Refresh the card first.".into());
        }
        Ok::<(), String>(())
    };
    check()?;
    let mut files = vec![];
    match detect_card_target(root) {
        DeviceTarget::Unknown | DeviceTarget::DspicoUf2 => {
            return Err("Select an identified SD card.".into());
        }
        DeviceTarget::Nintendo3ds => {
            for (label, path, name) in [
                (
                    "Aura · Homebrew Launcher",
                    "3ds/Aura/Aura.3dsx",
                    "Aura.3dsx",
                ),
                ("Aura · CIA installer", "cias/Aura.cia", "Aura.cia"),
                ("Signed update", "_aura/update/card.aup", "Aura.aup"),
                (
                    "DS bridge · SD copy",
                    "_aura/AURA_TWL_BRIDGE.nds",
                    "AURA_TWL_BRIDGE.nds",
                ),
            ] {
                let bytes = bundled_file(bundle, name)?;
                let (mut status, mut digest) = fingerprint(root, path, &bytes);
                let mut path = path;
                if name == "Aura.3dsx" && status == "missing" {
                    let alternate = "3ds/Aura.3dsx";
                    let (other, alt_digest) = fingerprint(root, alternate, &bytes);
                    if other != "missing" {
                        path = alternate;
                        digest = alt_digest;
                        status = other
                    }
                }
                let native = (name == "Aura.cia").then(|| receipt(root)).flatten();
                // Bind review to the actual bytes and receipt, including custom builds
                // which would otherwise all receive the same "different" label.
                let review = format!("{path}:{status}:{digest}:{native:?}");
                files.push(Component {
                    label,
                    path: path.into(),
                    status,
                    native,
                    review,
                });
            }
        }
        _ => {
            let bytes = bundled_file(bundle, "LAUNCHER.nds")?;
            for path in lite_locations(root)? {
                let mut status = compare(root, &path, &bytes);
                if path.eq_ignore_ascii_case("LAUNCHER.nds") && status == "different" {
                    status = "unknown";
                }
                files.push(Component {
                    label: "Aura Lite",
                    review: String::new(),
                    native: None,
                    path,
                    status,
                });
            }
        }
    }
    check()?;
    Ok(Versions { files })
}

pub(super) fn check_before_copy(
    root: &Path,
    bundle: &Path,
    token: &str,
    reviewed: &[String],
) -> Result<(), String> {
    let current = inspect(root, bundle, token)?;
    let build =
        cia_build(&bundled_file(bundle, "Aura.cia")?).ok_or("Invalid bundled Aura version.")?;
    if current
        .files
        .iter()
        .filter_map(|f| f.native)
        .any(|n| n.target > build || n.state != "running")
    {
        return Err("Check the newer or pending Aura installation on your console first.".into());
    }
    if current.files.iter().any(|f| f.status == "newer") {
        return Err(
            "A newer Aura installer is on the card. Keep it and check Lens releases.".into(),
        );
    }
    if current.files.iter().any(|f| f.status == "unknown")
        || !current
            .files
            .iter()
            .map(|f| f.review.clone())
            .eq(reviewed.iter().cloned())
    {
        return Err("The Aura files changed or could not be verified. Refresh the card and review them again.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn launcher_versions(
    app: AppHandle,
    jobs: State<'_, ActiveVolumeJobs>,
    card_path: String,
    token: String,
) -> Result<Versions, String> {
    let bundle = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("ds");
    let path = card_path.clone();
    run_tracked_blocking_job(
        &jobs,
        &card_path,
        "read_launcher_versions",
        Some(30),
        move || {
            let root = Path::new(&path);
            let result = inspect(root, &bundle, &token)?;
            if result.files.iter().any(|f| f.label == "Signed update") {
                super::installations::observe(&app, aura_lens_ops::installation::local(root));
            }
            Ok(result)
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aura_title_build_is_specific_and_ordered() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packs/ds");
        let expected = bundled_file(&root, "Aura.cia").unwrap();
        assert_eq!(cia_build(&expected), Some(5));
        let mut sample = expected.clone();
        let offset = [0, 8, 12]
            .into_iter()
            .map(|n| (u32::from_le_bytes(sample[n..n + 4].try_into().unwrap()) as usize + 63) & !63)
            .sum::<usize>()
            + 0x140;
        for (build, status) in [(0u16, "older"), (6, "newer"), (5, "same")] {
            sample[offset + 0x9c..offset + 0x9e].copy_from_slice(&build.to_be_bytes());
            assert_eq!(classify("Aura.cia", &sample, &expected), status);
        }
        sample[offset + 0x4c] ^= 1;
        assert_eq!(cia_build(&sample), None);
        assert_eq!(classify("Aura.cia", &sample, &expected), "different");
        assert_eq!(cia_build(&sample[..offset]), None);
        assert_eq!(cia_build(&[255; 64]), None);
        assert_eq!(classify("Aura.3dsx", b"custom", &expected), "different");
        let dsx = bundled_file(&root, "Aura.3dsx").unwrap();
        let label: Vec<_> = "Aura 0.4.0-dev.5 |"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(dsx.windows(label.len()).any(|w| w == label));
    }
    #[test]
    #[ignore = "read-only check of a selected legacy Aura installation"]
    fn legacy_card_offers_aura_update() {
        let root =
            std::path::PathBuf::from(std::env::var_os("AURA_TEST_SD").expect("set AURA_TEST_SD"));
        let bundle = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packs/ds");
        for file in [
            "3ds/Aura/Aura.3dsx",
            "cias/Aura.cia",
            "_aura/AURA_TWL_BRIDGE.nds",
        ] {
            let bytes = bundled_file(&bundle, file.rsplit('/').next().unwrap()).unwrap();
            assert_eq!(compare(&root, file, &bytes), "older", "{file}");
        }
    }

    #[test]
    fn update_receipts_are_bounded_and_fail_closed() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let dir = root.join("_aura/update");
        fs::create_dir_all(&dir).unwrap();
        for (row, want) in [
            ("running 2 2", Some("running")),
            ("restart 2 3", Some("restart")),
            ("installing 2 3", Some("recovery")),
            ("running 1 2", None),
            ("running 0 0", None),
            ("recovery 3 2", None),
            ("running 1 1 extra", None),
        ] {
            fs::write(dir.join("status.txt"), format!("AURADEV1 {row}\n")).unwrap();
            assert_eq!(receipt(root).map(|r| r.state), want);
        }
    }
    #[test]
    fn review_rejects_replaced_custom_files_and_changed_receipts() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let bundle = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packs/ds");
        fs::create_dir(root.join("Nintendo 3DS")).unwrap();
        fs::create_dir_all(root.join("_aura/update")).unwrap();
        fs::write(root.join("boot.firm"), b"mock").unwrap();
        let path = root.join("_aura/update/card.aup");
        fs::write(&path, b"custom1").unwrap();
        let token = root_token(root).unwrap();
        let reviewed: Vec<_> = inspect(root, &bundle, &token)
            .unwrap()
            .files
            .into_iter()
            .map(|f| f.review)
            .collect();
        check_before_copy(root, &bundle, &token, &reviewed).unwrap();
        fs::write(&path, b"custom2").unwrap();
        assert!(check_before_copy(root, &bundle, &token, &reviewed).is_err());
        fs::write(&path, b"custom1").unwrap();
        fs::write(
            root.join("_aura/update/status.txt"),
            b"AURADEV1 running 2 2\n",
        )
        .unwrap();
        assert!(check_before_copy(root, &bundle, &token, &reviewed).is_err());
        let signed = bundled_file(&bundle, "Aura.aup").unwrap();
        let mut old = signed.clone();
        let tmd = [0, 8, 12]
            .into_iter()
            .map(|o| 512 + o)
            .map(|o| (u32::from_le_bytes(old[o..o + 4].try_into().unwrap()) as usize + 63) & !63)
            .sum::<usize>()
            + 512
            + 0x140;
        old[tmd + 0x9c..tmd + 0x9e].copy_from_slice(&2u16.to_be_bytes());
        assert_eq!(classify("card.aup", &old, &signed), "older");
    }

    #[test]
    fn checks_actual_bytes_and_refuses_links() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        assert_eq!(compare(root, "3ds/test.3dsx", b"123"), "missing");
        fs::write(root.join("file.nds"), b"123").unwrap();
        assert_eq!(compare(root, "file.nds", b"123"), "same");
        assert_eq!(compare(root, "file.nds", b"124"), "different");
        assert_eq!(compare(root, "../file.nds", b"124"), "unknown");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("file.nds"), root.join("link.nds")).unwrap();
            assert_eq!(compare(root, "link.nds", b"123"), "unknown");
        }
        assert_eq!(lite_locations(root).unwrap(), ["LAUNCHER.nds"]);
        fs::create_dir(root.join("_switcher")).unwrap();
        fs::write(root.join("_switcher/config.json"), "invalid").unwrap();
        assert!(lite_locations(root).is_err());
    }
}
