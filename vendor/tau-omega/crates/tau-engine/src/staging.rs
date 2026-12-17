//! Host-only staging root containment guard (`D-027`).
//!
//! Ensures staging and test roots stay inside an explicit host directory with no symlink
//! components, reparse points, or `..` traversal escaping onto mounted hardware media.

use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_STAGE_ID: AtomicU64 = AtomicU64::new(1);

/// Scoped host directory root for staging operations and isolated tests.
#[derive(Debug)]
pub struct ApprovedTempRoot {
    path: PathBuf,
    cleanup_on_drop: bool,
}

impl ApprovedTempRoot {
    /// Creates an isolated staging root under an explicitly approved parent directory.
    pub fn new_under(parent: &Path, prefix: &str) -> io::Result<Self> {
        reject_symlink_chain(parent)?;
        fs::create_dir_all(parent)?;
        let canonical_parent = fs::canonicalize(parent)?;
        let clean_prefix: String = prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let stem = if clean_prefix.is_empty() {
            "tau-stage"
        } else {
            &clean_prefix
        };
        let id = NEXT_STAGE_ID.fetch_add(1, Ordering::SeqCst);
        let dir = canonical_parent.join(format!("{stem}-{id}"));
        fs::create_dir_all(&dir)?;
        reject_symlink_chain(&dir)?;
        Ok(Self {
            path: fs::canonicalize(&dir)?,
            cleanup_on_drop: true,
        })
    }

    /// Creates an isolated staging root inside the host OS temporary directory.
    #[cfg(not(target_os = "wasi"))]
    pub fn new_in_system_temp(prefix: &str) -> io::Result<Self> {
        let base = std::env::temp_dir().join("tau-omega-staging");
        Self::new_under(&base, prefix)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Resolves a strictly relative sub-path inside this staging root, rejecting traversal,
    /// absolute paths, and symlink components along existing ancestors.
    pub fn resolve_rel(&self, rel: &Path) -> io::Result<PathBuf> {
        if rel.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "staging path must be relative",
            ));
        }
        let mut cur = self.path.clone();
        for comp in rel.components() {
            match comp {
                Component::Normal(seg) => {
                    cur.push(seg);
                    if let Ok(meta) = fs::symlink_metadata(&cur)
                        && meta.file_type().is_symlink()
                    {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!(
                                "refusing symlink component inside staging: {}",
                                cur.display()
                            ),
                        ));
                    }
                }
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("unsafe path component in staging path: {}", rel.display()),
                    ));
                }
            }
        }
        Ok(cur)
    }

    /// Preserves the folder on disk after Drop (useful for debugging failed jobs).
    pub fn keep(mut self) -> PathBuf {
        self.cleanup_on_drop = false;
        self.path.clone()
    }

    /// Deletes the temporary directory immediately.
    pub fn cleanup(mut self) -> io::Result<()> {
        self.cleanup_on_drop = false;
        if self.path.exists() {
            fs::remove_dir_all(&self.path)?;
        }
        Ok(())
    }
}

impl Drop for ApprovedTempRoot {
    fn drop(&mut self) {
        if self.cleanup_on_drop && self.path.exists() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn reject_symlink_chain(path: &Path) -> io::Result<()> {
    let mut acc = PathBuf::new();
    for comp in path.components() {
        acc.push(comp);
        if let Ok(meta) = fs::symlink_metadata(&acc)
            && meta.file_type().is_symlink()
        {
            // macOS `/var` and `/tmp` are OS-managed symlinks (`/private/var`, `/private/tmp`).
            #[cfg(target_os = "macos")]
            if acc == Path::new("/var") || acc == Path::new("/tmp") {
                continue;
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("refusing symlink in staging path: {}", acc.display()),
            ));
        }
    }
    Ok(())
}

#[cfg(all(test, not(target_os = "wasi")))]
mod tests {
    use super::*;

    #[test]
    fn resolves_normal_paths_and_rejects_traversal() {
        let root = ApprovedTempRoot::new_in_system_temp("engine-test").unwrap();
        let ok = root.resolve_rel(Path::new("nested/rom.gb")).unwrap();
        assert!(ok.starts_with(root.path()));

        assert!(root.resolve_rel(Path::new("../escape.gb")).is_err());
        assert!(root.resolve_rel(Path::new("/abs/rom.gb")).is_err());
    }
}
