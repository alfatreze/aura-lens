use sha2::{Digest, Sha256};
use std::{fs, process::Command};

fn git(dir: &str, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

// Emit only a short commit ID. Never embed a path, branch name or author.
fn revision(dir: &str) -> String {
    let git_path = |name: &str| {
        git(
            dir,
            &["rev-parse", "--path-format=absolute", "--git-path", name],
        )
    };
    if let Some(head) = git_path("HEAD") {
        println!("cargo:rerun-if-changed={head}");
    }
    if let Some(branch) = git(dir, &["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git_path(&branch)
    {
        println!("cargo:rerun-if-changed={path}");
    }
    if let Some(index) = git_path("index") {
        println!("cargo:rerun-if-changed={index}");
    }
    let Some(commit) = git(dir, &["rev-parse", "HEAD"])
        .filter(|s| s.len() >= 12 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    else {
        return "unknown".into();
    };
    let dirty = if git(dir, &["--no-optional-locks", "status", "--porcelain"])
        .is_some_and(|s| s.is_empty())
    {
        ""
    } else {
        "-dirty"
    };
    format!("{}{dirty}", &commit[..12])
}

fn verify_resources() -> String {
    let inventory: serde_json::Value = serde_json::from_slice(
        &fs::read("../packs/PROVENANCE.json").expect("Missing ARM manifest"),
    )
    .expect("Invalid ARM manifest");
    let rows = inventory["embeddedBinaries"].as_array().unwrap();
    let mut revision = None;
    for name in [
        "Aura.3dsx",
        "Aura.cia",
        "Aura.aup",
        "AURA_TWL_BRIDGE.nds",
        "AuraProbe.nds",
        "LAUNCHER.nds",
    ] {
        let path = format!("ds/{name}");
        let mut entries = rows.iter().filter(|r| r["path"] == path);
        let row = entries
            .next()
            .unwrap_or_else(|| panic!("Missing manifest entry for {name}"));
        assert!(
            entries.next().is_none(),
            "Duplicate ARM manifest entry for {name}"
        );
        let data = fs::read(format!("../packs/{path}"))
            .unwrap_or_else(|_| panic!("Missing resource {name}"));
        let hash = format!("{:x}", Sha256::digest(&data));
        assert_eq!(row["sha256"], hash, "Incorrect digest for {name}");
        assert_eq!(row["sizeBytes"], data.len(), "Incorrect length for {name}");
        if name == "Aura.3dsx" {
            let source = row["sourceRevision"].as_str().unwrap();
            let id = source.trim_end_matches("-dirty");
            assert!(id.len() == 40 && id.bytes().all(|c| c.is_ascii_hexdigit()));
            let dirty = if source.ends_with("-dirty")
                || row["coreRevision"]
                    .as_str()
                    .is_some_and(|s| s.ends_with("-dirty"))
            {
                "-dirty"
            } else {
                ""
            };
            revision = Some(format!("{}{dirty}@{}", &id[..12], &hash[..12]));
        }
    }
    revision.unwrap()
}

fn main() {
    println!("cargo:rustc-env=AURA_LENS_REVISION={}", revision("."));
    println!("cargo:rustc-env=AURA_DS_REVISION={}", verify_resources());
    for path in [
        "src",
        "../crates",
        "../packs",
        "../ui/src",
        "../scripts",
        "../NOTICE",
        "../Cargo.lock",
        "tauri.conf.json",
        "tauri.dev.conf.json",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    tauri_build::build()
}
