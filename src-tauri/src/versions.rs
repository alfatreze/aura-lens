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
    #[serde(skip_serializing_if = "Option::is_none")]
    native: Option<NativeStatus>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
struct NativeStatus {
    state: &'static str,
    build: u16,
    target: u16,
}

// A receipt is a local observation for this card, never permission to install.
fn receipt(root: &Path) -> Option<NativeStatus> {
    let path = resolve_confined_card_path(root, "_aura/update/status.txt").ok()?;
    let m = fs::symlink_metadata(&path).ok()?;
    if !m.is_file() || m.len() > 80 {
        return None;
    }
    let mut line = String::new();
    fs::File::open(path)
        .ok()?
        .take(81)
        .read_to_string(&mut line)
        .ok()?;
    let fields: Vec<_> = line.strip_suffix('\n')?.split(' ').collect();
    let ["AURADEV1", phase, from, to] = fields.as_slice() else {
        return None;
    };
    let build = from.parse::<u16>().ok()?;
    let target = to.parse::<u16>().ok()?;
    if build == 0 || target < build {
        return None;
    }
    let state = match *phase {
        "running" if build == target => "running",
        "restart" if target > build => "restart",
        "installing" | "recovery" if target > build => "recovery",
        _ => return None,
    };
    Some(NativeStatus {
        state,
        build,
        target,
    })
}

// A different file alone is never evidence of an upgrade. Only recognise
// previous program files, never a card fingerprint, player ID or log.
fn previous(name: &str, data: &[u8]) -> bool {
    const LEGACY: &[(&str, &str)] = &[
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

// The title metadata identifies the SD installer, never a HOME Menu installation.
fn cia_build(data: &[u8]) -> Option<u16> {
    let field = |offset: usize| {
        Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?) as usize)
    };
    let mut tmd = 0usize;
    for offset in [0, 8, 12] {
        let n = field(offset)?;
        if n == 0 || n > data.len() {
            return None;
        }
        tmd = tmd.checked_add(n.checked_add(63)? & !63)?;
    }
    if data.get(tmd..tmd + 4)? != [0, 1, 0, 4] || field(16)? < 0x1e4 {
        return None;
    }
    let body = data.get(tmd + 0x140..tmd.checked_add(field(16)?)?)?;
    if body.get(0x4c..0x54)? != 0x000400000a0a0000u64.to_be_bytes() {
        return None;
    }
    Some(u16::from_be_bytes(body.get(0x9c..0x9e)?.try_into().ok()?))
}

fn classify(name: &str, data: &[u8], expected: &[u8]) -> &'static str {
    if data == expected {
        return "same";
    }
    if name == "Aura.aup"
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
fn compare(root: &Path, path: &str, expected: &[u8]) -> &'static str {
    let Ok(target) = resolve_confined_card_path(root, path) else {
        return "unknown";
    };
    const LIMIT: u64 = 16 << 20;
    match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "missing",
        Ok(m) if m.is_file() && m.len() <= LIMIT => {
            let mut data = Vec::new();
            match fs::File::open(target).and_then(|f| f.take(m.len() + 1).read_to_end(&mut data)) {
                Ok(_) if data.len() as u64 == m.len() => {
                    classify(path.rsplit('/').next().unwrap_or(""), &data, expected)
                }
                _ => "unknown",
            }
        }
        _ => "unknown",
    }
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
                let mut status = compare(root, path, &bytes);
                let mut path = path;
                if name == "Aura.3dsx" && status == "missing" {
                    let alternate = "3ds/Aura.3dsx";
                    let other = compare(root, alternate, &bytes);
                    if other != "missing" {
                        path = alternate;
                        status = other
                    }
                }
                files.push(Component {
                    label,
                    path: path.into(),
                    status,
                    native: if name == "Aura.cia" {
                        receipt(root)
                    } else {
                        None
                    },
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
        .any(|n| n.target > build)
    {
        return Err("Your console reported a newer Aura build. Update Lens first.".into());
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
            .map(|f| format!("{}:{}", f.path, f.status))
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
        move || inspect(Path::new(&path), &bundle, &token),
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
        assert_eq!(cia_build(&expected), Some(3));
        let mut sample = expected.clone();
        let offset = [0, 8, 12]
            .into_iter()
            .map(|n| (u32::from_le_bytes(sample[n..n + 4].try_into().unwrap()) as usize + 63) & !63)
            .sum::<usize>()
            + 0x140;
        for (build, status) in [(0u16, "older"), (4, "newer"), (3, "same")] {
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
        let label: Vec<_> = "Aura 0.4.0-dev.3 |"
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
