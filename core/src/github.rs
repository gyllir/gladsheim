//! First acquisition of a trusted public commit into an owner-controlled
//! directory. Neither a pasted URL nor a moving branch is a source of policy.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    process::{Command, Stdio},
};

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Source {
    pub github_snapshot: String,
    pub revision: String,
    pub path: PathBuf,
    /// Operator estimate for a first download. The exact pack size is unknown.
    pub reserve_mib: u64,
}

#[derive(Serialize, Debug)]
pub struct Preview {
    pub path: PathBuf,
    pub revision: String,
    pub source: String,
    pub download: bool,
    pub reserve_mib: u64,
    pub approval: String,
    pub project_key: String,
    pub host: String,
    pub size_known: bool,
    pub reserve_is_limit: bool,
}

fn absent(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn publish(stage: &Path, target: &Path) -> Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        stage,
        rustix::fs::CWD,
        target,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        // ponytail: check, then rename. Windows would otherwise replace an empty directory.
        // A window remains between the two; closing it needs a no-replace rename from the OS.
        ensure!(
            fs::symlink_metadata(target).is_err(),
            "The target already exists"
        );
        fs::rename(stage, target)?;
    }
    Ok(())
}

impl Source {
    pub fn preview(&self) -> Result<Preview> {
        let (owner, repo) = self
            .github_snapshot
            .split_once('/')
            .context("Expected owner/repository")?;
        ensure!(
            (1..=39).contains(&owner.len())
                && !owner.ends_with('-')
                && owner.as_bytes()[0].is_ascii_alphanumeric()
                && owner
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && (1..=100).contains(&repo.len())
                && !matches!(repo, "." | "..")
                && repo
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)),
            "Invalid public GitHub name"
        );
        ensure!(
            self.revision.len() == 40
                && self
                    .revision
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "Expected full lowercase GitHub commit"
        );
        ensure!(
            self.path.is_absolute()
                && self
                    .path
                    .to_str()
                    .is_some_and(|s| !s.chars().any(char::is_control)),
            "Expected an absolute local path"
        );
        let parent = self
            .path
            .parent()
            .context("Missing parent")?
            .canonicalize()?;
        // Like the owner home, Windows relies on an ACL-managed parent.
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = parent.metadata()?;
            ensure!(
                meta.is_dir()
                    && meta.mode() & 0o077 == 0
                    && meta.uid() == rustix::process::geteuid().as_raw(),
                "Use a private parent directory owned by this user (0700)"
            );
        }
        let path = parent.join(self.path.file_name().context("Missing directory name")?);
        let download = absent(&path)?;
        let bytes = self
            .reserve_mib
            .checked_mul(1 << 20)
            .filter(|n| *n > 0)
            .context("Set a positive download reserve in MiB")?;
        if download {
            let available = capacity::probe(&parent, 1)?;
            if available < bytes {
                return Err(capacity::Problem {
                    host: capacity::hostname(),
                    directory: parent.display().to_string(),
                    kind: "space".into(),
                    file: None,
                    copies: 1,
                    copy: None,
                    estimate: Some(bytes),
                    available: Some(available),
                }
                .into());
            }
        } else {
            ensure!(
                path.symlink_metadata()?.is_dir()
                    && path.join(".git").symlink_metadata()?.is_dir()
                    && fs::read_to_string(path.join(".git/gladsheim-source"))
                        .ok()
                        .as_deref()
                        == Some(&self.github_snapshot),
                "Destination already exists. Choose a new location for this source"
            );
            workspace::verify(&path, &self.revision)?;
        }
        let host = capacity::hostname();
        let approval = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(self, &path, download, &host))?)
        );
        Ok(Preview {
            project_key: project::root_key(&path),
            host,
            size_known: false,
            reserve_is_limit: false,
            path,
            revision: self.revision.clone(),
            source: self.github_snapshot.clone(),
            reserve_mib: self.reserve_mib,
            download,
            approval,
        })
    }

    pub fn acquire(&self, approval: &str) -> Result<Preview> {
        self.acquire_with(approval, |dir| self.fetch(dir))
    }

    fn acquire_with(
        &self,
        approval: &str,
        fetch: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<Preview> {
        let plan = self.preview()?;
        ensure!(plan.approval == approval, "Source changed. Preview again");
        if !plan.download {
            return Ok(plan);
        }
        let parent = plan.path.parent().context("Missing parent")?;
        let stage = tempfile::Builder::new()
            .prefix("gladsheim-fetch-")
            .tempdir_in(parent)?;
        let dir = stage.path();
        workspace::git(
            dir,
            &[
                "init",
                "--quiet",
                "--template=",
                "--initial-branch=snapshot",
                ".",
            ],
        )?;
        fetch(dir)?;
        let sha = &self.revision;
        ensure!(
            workspace::resolve_commit(dir, sha)? == *sha,
            "Unexpected public revision"
        );
        capacity::check(dir, sha, parent, 1)?;
        workspace::git(dir, &["checkout", "--quiet", "-B", "snapshot", sha])?;
        workspace::verify(dir, sha)?;
        fs::write(dir.join(".git/gladsheim-source"), &self.github_snapshot)?;
        ensure!(absent(&plan.path)?, "Destination in use");
        publish(dir, &plan.path)?;
        self.preview()
    }

    fn fetch(&self, dir: &Path) -> Result<()> {
        // No global git settings, inherited tokens, user credential helpers,
        // checkout hooks, URL rewrites, redirects or submodule recursion.
        let empty = tempfile::tempdir()?;
        let status = self.command(dir, empty.path()).status()?;
        ensure!(
            status.success(),
            "Could not fetch the approved public commit anonymously"
        );
        Ok(())
    }

    fn command(&self, dir: &Path, empty: &Path) -> Command {
        let mut cmd = Command::new("git");
        cmd.env_clear();
        for key in [
            "PATH",
            "SystemRoot",
            "SSL_CERT_FILE",
            "GIT_SSL_CAINFO",
            "TEMP",
            "TMP",
            "TMPDIR",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd.current_dir(dir)
            .env("HOME", empty)
            .env("USERPROFILE", empty)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args([
                "-c",
                "credential.helper=",
                "-c",
                "core.hooksPath=",
                "-c",
                "http.followRedirects=false",
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.https.allow=always",
                "-c",
                "http.lowSpeedLimit=1024",
                "-c",
                "http.lowSpeedTime=12",
                "-c",
                "fetch.fsckObjects=true",
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-recurse-submodules",
                "--depth=1",
                "--",
                &format!("https://github.com/{}.git", self.github_snapshot),
                &self.revision,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::git;
    fn private_parent() -> Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
        }
        Ok(dir)
    }

    #[test]
    fn public_transport_and_estimate_are_explicit() -> Result<()> {
        let tmp = private_parent()?;
        let source = Source {
            github_snapshot: "example/demo".into(),
            revision: "a".repeat(40),
            path: tmp.path().join("target"),
            reserve_mib: 1,
        };
        let plan = source.preview()?;
        assert!(plan.download && !plan.size_known && !plan.reserve_is_limit);
        let cmd = source.command(tmp.path(), Path::new("empty-home"));
        let args = cmd
            .get_args()
            .map(|x| x.to_str().unwrap())
            .collect::<Vec<_>>();
        assert!(args.ends_with(&[
            "--depth=1",
            "--",
            "https://github.com/example/demo.git",
            &source.revision
        ]));
        for opt in [
            "http.followRedirects=false",
            "credential.helper=",
            "protocol.allow=never",
            "protocol.https.allow=always",
            "--no-recurse-submodules",
        ] {
            assert!(args.contains(&opt));
        }
        let vars = cmd
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?, v?.to_str()?)))
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(vars["HOME"], "empty-home");
        assert_eq!(vars["GIT_TERMINAL_PROMPT"], "0");
        assert_eq!(vars["GIT_CONFIG_NOSYSTEM"], "1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o755))?;
            assert!(source.acquire_with(&plan.approval, |_| panic!()).is_err());
        }
        Ok(())
    }

    #[test]
    fn exact_first_use_and_retry() -> Result<()> {
        let tmp = private_parent()?;
        let src = tmp.path().join("upstream");
        fs::create_dir(&src)?;
        git(&src, &["init", "--quiet"])?;
        let commit = |text: &str| -> Result<String> {
            fs::write(src.join("README"), text)?;
            git(&src, &["add", "README"])?;
            git(
                &src,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "commit",
                    "-qm",
                    text,
                ],
            )?;
            git(&src, &["rev-parse", "HEAD"])
        };
        let source = Source {
            github_snapshot: "example/public".into(),
            revision: commit("approved")?,
            path: tmp.path().join("checkout"),
            reserve_mib: 1,
        };
        let plan = source.preview()?;
        assert!(plan.download && !plan.path.exists());
        let next = commit("newer")?;
        let changed = Source {
            revision: next.clone(),
            ..source.clone()
        };
        assert!(changed.acquire_with(&plan.approval, |_| panic!()).is_err());
        assert!(
            source
                .acquire_with(&plan.approval, |_| anyhow::bail!("offline"))
                .is_err()
        );
        assert!(!plan.path.exists());
        let ready = source.acquire_with(&plan.approval, |dir| {
            git(
                dir,
                &[
                    "fetch",
                    "--quiet",
                    "--no-tags",
                    "--depth=1",
                    "--",
                    src.to_str().unwrap(),
                    &source.revision,
                ],
            )?;
            Ok(())
        })?;
        assert!(!ready.download);
        assert_eq!(plan.project_key, ready.project_key);
        assert_eq!(plan.project_key, project::key(&ready.path)?);
        assert!(changed.preview().is_err());
        let copies = workspace::prepare(&ready.path, &ready.revision, Some(tmp.path()), 2)?.1;
        assert_ne!(copies[0].path(), copies[1].path());
        for copy in &copies {
            assert_eq!(fs::read_to_string(copy.path().join("README"))?, "approved");
        }
        source.acquire_with(&ready.approval, |_| panic!())?;
        fs::write(ready.path.join("README"), "local edit")?;
        assert!(source.preview().is_err());
        assert_eq!(fs::read_to_string(ready.path.join("README"))?, "local edit");
        Ok(())
    }
    /// Run explicitly with an approved public repository and commit.
    #[test]
    #[ignore = "uses public GitHub over HTTPS"]
    fn public_first_use() -> Result<()> {
        let tmp = private_parent()?;
        let source = Source {
            github_snapshot: std::env::var("GLADSHEIM_TEST_PUBLIC_REPO")?,
            revision: std::env::var("GLADSHEIM_TEST_PUBLIC_SHA")?,
            path: tmp.path().join("checkout"),
            reserve_mib: 128,
        };
        let plan = source.preview()?;
        ensure!(
            plan.download && !plan.path.exists(),
            "expected a new checkout"
        );
        println!(
            "{} git fetch --depth=1 https://github.com/{}.git {}",
            plan.host, plan.source, plan.revision
        );
        let ready = source.acquire(&plan.approval)?;
        assert!(!ready.download);
        assert_eq!(plan.project_key, ready.project_key);
        assert_eq!(plan.project_key, project::key(&ready.path)?);
        let (sha, dirs) = workspace::prepare(&ready.path, &ready.revision, Some(tmp.path()), 2)?;
        assert_ne!(dirs[0].path(), dirs[1].path());
        for dir in &dirs {
            workspace::verify(dir.path(), &plan.revision)?;
        }
        println!("Two distinct verified workspaces at {sha}");
        Ok(())
    }

    #[test]
    fn refuses_unsafe_or_unknown_input() -> Result<()> {
        let tmp = private_parent()?;
        let mut s = Source {
            github_snapshot: "example/demo".into(),
            revision: "a".repeat(40),
            path: tmp.path().join("dest"),
            reserve_mib: 0,
        };
        assert!(s.preview().is_err());
        s.reserve_mib = 1 << 40;
        assert!(s.preview().unwrap_err().is::<capacity::Problem>());
        s.reserve_mib = 1;
        for slug in [
            "bad",
            "a/..",
            "a/b/c",
            "https://example.com/a",
            "a/b?x",
            "a/b#f",
        ] {
            assert!(
                Source {
                    github_snapshot: slug.into(),
                    ..s.clone()
                }
                .preview()
                .is_err()
            );
        }
        fs::create_dir(&s.path)?;
        let other = private_parent()?;
        assert!(publish(other.path(), &s.path).is_err());
        assert!(other.path().exists());
        assert!(s.preview().is_err());
        Ok(())
    }
}
