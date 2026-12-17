use std::process::Command;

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
    git(dir, &["rev-parse", "--short=12", "HEAD"])
        .filter(|s| s.len() == 12 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or_else(|| "unknown".into())
}

fn main() {
    println!("cargo:rustc-env=AURA_LENS_REVISION={}", revision("."));
    println!(
        "cargo:rustc-env=AURA_DS_REVISION={}",
        revision("../../aura")
    );
    println!("cargo:rerun-if-changed=src");
    tauri_build::build()
}
