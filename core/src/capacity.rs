//! Workspace preparation failures are safe to retry only before publication.
//! Never forward Git stderr, source URLs or file contents to a chat adapter.
use crate::workspace::git;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fmt, fs, io, path::Path};

const MIB: u64 = 1 << 20;
#[derive(Debug, Serialize, Deserialize)]
pub struct Problem {
    pub host: String,
    pub directory: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<ChangedFile>,
    pub copies: usize,
    pub copy: Option<usize>,
    pub available: Option<u64>,
    pub estimate: Option<u64>,
}
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} workspace {:?}: ", self.host, self.directory)?;
        if let Some(i) = self.copy {
            write!(f, "copy {i}/{}: ", self.copies)?;
        }
        if let Some(file) = &self.file {
            return write!(f, "{file}");
        }
        match self.kind.as_str() {
            "space" => write!(
                f,
                "insufficient space or quota. Free space or change GLADSHEIM_WORK."
            ),
            "git" => write!(
                f,
                "Git 2.45 or later is missing from the engine's PATH. After installing it, run gladsheim shutdown and start again."
            ),
            "access" => write!(
                f,
                "check create, write, rename and delete permissions or change GLADSHEIM_WORK."
            ),
            "unknown" => write!(
                f,
                "cannot determine space. Check the volume and complete local Git object store."
            ),
            "submodules" => write!(
                f,
                "submodules are not materialized. Choose a self-contained revision."
            ),
            "lfs" => write!(
                f,
                "Git LFS content is not materialized. Choose a self-contained revision."
            ),
            _ => write!(
                f,
                "checkout failed. Check source, pinned commit, permissions and quota."
            ),
        }?;
        if let (Some(a), Some(n)) = (self.available, self.estimate) {
            write!(
                f,
                " {} MiB available, about {} MiB needed for {} copies.",
                a / MIB,
                n.div_ceil(MIB),
                self.copies
            )?;
        }
        Ok(())
    }
}
impl std::error::Error for Problem {}
#[cfg(unix)]
fn volume(root: &Path) -> Result<u64> {
    let s = rustix::fs::statvfs(root)?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}
#[cfg(windows)]
fn volume(root: &Path) -> Result<u64> {
    let mut available = 0;
    let path = root
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("invalid work directory"))?;
    winsafe::GetDiskFreeSpaceEx(Some(path), Some(&mut available), None, None)
        .map_err(|_| anyhow::anyhow!("cannot read volume"))?;
    Ok(available)
}
pub fn hostname() -> String {
    #[cfg(unix)]
    let host = rustix::system::uname()
        .nodename()
        .to_string_lossy()
        .into_owned();
    #[cfg(windows)]
    let host = winsafe::GetComputerName().unwrap_or_else(|_| "Windows".into());
    host
}
fn problem(root: &Path, count: usize, kind: &str) -> Problem {
    let host = hostname();
    Problem {
        host,
        directory: root.display().to_string(),
        kind: kind.into(),
        file: None,
        copies: count,
        copy: None,
        available: None,
        estimate: None,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChangedFile(pub String);
impl fmt::Display for ChangedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "checkout differs from HEAD at {:?}. Check .gitattributes and local edits.",
            self.0
        )
    }
}
impl std::error::Error for ChangedFile {}

pub(crate) fn failure(root: &Path, count: usize, error: &anyhow::Error) -> Problem {
    if let Some(file) = error.downcast_ref::<ChangedFile>() {
        return Problem {
            file: Some(file.clone()),
            ..problem(root, count, "changed")
        };
    }
    let kind = match error.downcast_ref::<io::Error>().map(io::Error::kind) {
        Some(io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => "space",
        Some(
            io::ErrorKind::PermissionDenied
            | io::ErrorKind::ReadOnlyFilesystem
            | io::ErrorKind::NotFound,
        ) => "access",
        Some(io::ErrorKind::Unsupported) if error.to_string().contains("Git") => "git",
        _ => "checkout",
    };
    problem(root, count, kind)
}
fn writable(root: &Path) -> io::Result<()> {
    let tmp = tempfile::Builder::new()
        .prefix("gladsheim-check-")
        .tempdir_in(root)?;
    let a = tmp.path().join("probe");
    let b = tmp.path().join("renamed");
    fs::write(&a, b"workspace probe")?;
    fs::rename(a, &b)?;
    fs::remove_file(b)?;
    tmp.close()
}
pub fn probe(root: &Path, count: usize) -> Result<u64> {
    if let Err(e) = writable(root) {
        return Err(failure(root, count, &e.into()).into());
    }
    volume(root).map_err(|_| problem(root, count, "unknown").into())
}
// Estimate full object database + materialized tree, allowing for per-file
// allocation and Git metadata. A preflight is not a reservation.
fn estimate(repo: &Path, sha: &str, count: usize, root: &Path) -> Result<u64> {
    let objects = git(repo, &["count-objects", "-v"])?;
    let kib = |key: &str| -> Result<u64> {
        Ok(objects
            .lines()
            .find_map(|s| s.strip_prefix(key))
            .ok_or_else(|| anyhow::anyhow!("size missing"))?
            .parse()?)
    };
    ensure!(
        !objects.lines().any(|l| l.starts_with("alternate:")),
        "unknown alternate store"
    );
    let mut bytes = kib("size: ")?
        .saturating_add(kib("size-pack: ")?)
        .saturating_mul(1024);
    let tree = git(repo, &["ls-tree", "-rl", sha])?;
    for entry in tree.lines() {
        let (meta, name) = entry
            .split_once('\t')
            .ok_or_else(|| anyhow::anyhow!("missing metadata"))?;
        let mut fields = meta.split_whitespace();
        if fields.nth(1) == Some("commit") {
            return Err(problem(root, count, "submodules").into());
        }
        let oid = fields
            .next()
            .ok_or_else(|| anyhow::anyhow!("missing object"))?;
        let size = fields
            .next()
            .ok_or_else(|| anyhow::anyhow!("missing size"))?
            .parse::<u64>()?;
        if name.trim_end_matches('"').rsplit('/').next() == Some(".gitattributes") {
            ensure!(size <= MIB, "large attributes");
            if git(repo, &["cat-file", "blob", oid])?.lines().any(|l| {
                !l.trim_start().starts_with('#') && l.split_whitespace().any(|f| f == "filter=lfs")
            }) {
                return Err(problem(root, count, "lfs").into());
            }
        }
        bytes = bytes.saturating_add(size.saturating_add(4096));
    }
    Ok(bytes
        .saturating_add(bytes / 5)
        .saturating_add(2 * MIB)
        .saturating_mul(count as u64))
}
pub(crate) fn check(repo: &Path, sha: &str, root: &Path, count: usize) -> Result<(u64, u64)> {
    let available = probe(root, count)?;
    let needed = estimate(repo, sha, count, root).map_err(|e| {
        if e.is::<Problem>() {
            e
        } else {
            problem(root, count, "unknown").into()
        }
    })?;
    if available < needed {
        return Err(Problem {
            available: Some(available),
            estimate: Some(needed),
            ..problem(root, count, "space")
        }
        .into());
    }
    Ok((available, needed))
}
