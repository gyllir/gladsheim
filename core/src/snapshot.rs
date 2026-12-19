//! Offline worktree snapshots for trusted, quiescent directories. No cleanup
//! authority. The caller retains the receipt separately from the copy.
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Serialize, PartialEq, Eq)]
enum Entry {
    Directory,
    File {
        bytes: u64,
        digest: [u8; 32],
        mode: u32,
    },
}
type Manifest = BTreeMap<Vec<String>, Entry>;

fn inspect(path: &Path) -> Result<fs::Metadata> {
    let info = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(info.file_attributes() & 0x400 == 0, "reparse point");
    }
    ensure!(
        info.is_dir() || info.is_file(),
        "unsupported filesystem entry"
    );
    Ok(info)
}

fn scan(source: &Path, out: Option<&Path>, skip_git: bool) -> Result<Vec<u8>> {
    scan_tree(source, out, skip_git, false)
}
/// Offline home backups include private Git history as well as worktrees.
pub fn archive_tree(source: &Path, out: Option<&Path>) -> Result<String> {
    if let Some(dest) = out {
        ensure!(
            !dest.canonicalize()?.starts_with(source.canonicalize()?),
            "destination inside source"
        );
    }
    Ok(format!(
        "{:x}",
        Sha256::digest(scan_tree(source, out, false, true)?)
    ))
}
fn scan_tree(source: &Path, out: Option<&Path>, skip_git: bool, archive: bool) -> Result<Vec<u8>> {
    ensure!(inspect(source)?.is_dir(), "expected directory");
    let mut files = Manifest::new();
    let mut queue = vec![(
        source.to_owned(),
        Vec::<String>::new(),
        out.map(Path::to_owned),
    )];
    while let Some((dir, prefix, target)) = queue.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("non-UTF8 path"))?;
            let path = entry.path();
            let info = inspect(&path)?;
            if !archive && name.eq_ignore_ascii_case(".git") {
                ensure!(
                    skip_git && prefix.is_empty() && info.is_dir(),
                    "nested or unexpected Git metadata"
                );
                continue;
            }
            let mut key = prefix.clone();
            key.push(name.clone());
            let dest = target.as_ref().map(|d| d.join(name));
            if info.is_dir() {
                if let Some(d) = &dest {
                    fs::create_dir(d)?;
                }
                files.insert(key.clone(), Entry::Directory);
                queue.push((path, key, dest));
            } else {
                let mut stream = fs::File::open(&path)?;
                let mut hash = Sha256::new();
                let bytes = io::copy(&mut stream, &mut hash)?;
                ensure!(bytes == info.len(), "file changed while reading");
                #[cfg(unix)]
                let mode = {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = info.permissions().mode() & 0o7777;
                    ensure!(mode & 0o7000 == 0, "special permission bits");
                    mode
                };
                #[cfg(not(unix))]
                let mode = u32::from(info.permissions().readonly());
                if let Some(d) = dest {
                    let mut file = fs::File::create_new(d)?;
                    io::copy(&mut fs::File::open(&path)?, &mut file)?;
                    file.set_permissions(info.permissions())?;
                    file.sync_all()?;
                }
                files.insert(
                    key,
                    Entry::File {
                        bytes,
                        digest: hash.finalize().into(),
                        mode,
                    },
                );
            }
        }
    }
    Ok(serde_json::to_vec(&files.iter().collect::<Vec<_>>())?)
}

#[derive(Debug)]
pub struct Receipt {
    pub directory: PathBuf,
    pub manifest_sha256: [u8; 32],
}

fn fresh(source: &Path, parent: &Path) -> Result<tempfile::TempDir> {
    let parent = parent.canonicalize()?;
    ensure!(
        !parent.starts_with(source.canonicalize()?),
        "destination inside source"
    );
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.prefix("gladsheim-copy-").tempdir_in(parent)?)
}

pub fn save(source: &Path, parent: &Path) -> Result<Receipt> {
    let tmp = fresh(source, parent)?;
    let tree = tmp.path().join("tree");
    fs::create_dir(&tree)?;
    let manifest = scan(source, Some(&tree), true)?;
    ensure!(
        scan(&tree, None, false)? == manifest && scan(source, None, true)? == manifest,
        "unstable worktree"
    );
    let index = tmp.path().join("manifest.json");
    let mut file = fs::File::create_new(index)?;
    io::Write::write_all(&mut file, &manifest)?;
    file.sync_all()?;
    Ok(Receipt {
        directory: tmp.keep(),
        manifest_sha256: Sha256::digest(manifest).into(),
    })
}

impl Receipt {
    fn verified_manifest(&self) -> Result<Vec<u8>> {
        ensure!(
            inspect(&self.directory)?.is_dir(),
            "invalid snapshot directory"
        );
        let index = self.directory.join("manifest.json");
        ensure!(inspect(&index)?.is_file(), "invalid manifest");
        let manifest = fs::read(index).context("missing manifest")?;
        ensure!(
            <[u8; 32]>::from(Sha256::digest(&manifest)) == self.manifest_sha256,
            "wrong receipt"
        );
        ensure!(
            scan(&self.directory.join("tree"), None, false)? == manifest,
            "snapshot mismatch"
        );
        Ok(manifest)
    }
    pub fn matches_source(&self, source: &Path) -> Result<bool> {
        Ok(self.verified_manifest()? == scan(source, None, true)?)
    }
    pub fn restore(&self, parent: &Path) -> Result<PathBuf> {
        let manifest = self.verified_manifest()?;
        let tmp = fresh(&self.directory, parent)?;
        ensure!(
            scan(&self.directory.join("tree"), Some(tmp.path()), false)? == manifest
                && scan(tmp.path(), None, false)? == manifest,
            "restore mismatch"
        );
        Ok(tmp.keep())
    }
}
