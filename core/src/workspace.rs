use crate::{capacity, secrets::Scan};
use anyhow::{Context, Result, bail, ensure};
use std::io::{BufRead, BufReader, Read, Write};
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::{Builder, TempDir};

pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(raw_git(dir, args)?.trim().to_owned())
}
/// Read a single, size-checked blob from a pinned commit. Never follow a
/// working tree path, checkout filter or symlink to a local file.
pub fn git_text(repo: &Path, revision: &str, path: &str) -> Result<(String, String)> {
    let sha = resolve_commit(repo, revision)?;
    ensure!(
        !path.is_empty() && path.split('/').all(|c| !matches!(c, "" | "." | "..")),
        "Use a path relative to the repository root"
    );
    let object = format!("{sha}:{path}");
    let size = git(repo, &["cat-file", "-s", &object])?.parse::<usize>()?;
    ensure!(size <= 2_097_152, "Choose a file up to 2 MiB");
    let blob = local_git(repo)?
        .args(["cat-file", "blob", &object])
        .output()?;
    ensure!(
        blob.status.success() && !blob.stdout.contains(&0),
        "Choose a text file"
    );
    Ok((sha, String::from_utf8_lossy(&blob.stdout).into_owned()))
}
/// Count lines in the pinned blobs. One deadline covers the entire reveal.
/// On timeout or Git failure leave unchecked places unmarked.
pub(super) fn line_counts(
    dir: &Path,
    revision: &str,
    paths: std::collections::BTreeSet<String>,
) -> Result<std::collections::HashMap<String, u64>> {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        process::Stdio,
        time::Duration,
    };
    if paths.is_empty() {
        return Ok(Default::default());
    }
    let mut child = local_git(dir)?
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let (send, recv) = std::sync::mpsc::channel();
    let revision = revision.to_owned();
    std::thread::spawn(move || {
        let read = || -> Result<()> {
            // A missing commit tells us nothing about the paths in it.
            for path in std::iter::once(String::new()).chain(paths) {
                let object = if path.is_empty() {
                    revision.clone()
                } else {
                    format!("{revision}:{path}")
                };
                writeln!(input, "{object}")?;
                let mut header = String::new();
                output.read_line(&mut header)?;
                if !path.is_empty() && header.ends_with(" missing\n") {
                    send.send((path, 0))?;
                    continue;
                }
                let mut parts = header.split_whitespace();
                let kind = parts.nth(1).context("missing Git object")?;
                let size = parts
                    .next()
                    .context("missing object size")?
                    .parse::<u64>()?;
                ensure!(!path.is_empty() || kind == "commit", "missing commit");
                let mut bytes = (&mut output).take(size);
                let mut lines = 0;
                let mut partial = false;
                while bytes.limit() > 0 {
                    let chunk = bytes.fill_buf()?;
                    ensure!(!chunk.is_empty(), "incomplete blob");
                    lines += chunk.iter().filter(|&&b| b == b'\n').count() as u64;
                    partial = !chunk.ends_with(b"\n");
                    let n = chunk.len();
                    bytes.consume(n);
                }
                output.read_exact(&mut [0])?;
                if !path.is_empty() {
                    send.send((
                        path,
                        if kind == "blob" {
                            lines + u64::from(partial)
                        } else {
                            0
                        },
                    ))?;
                }
            }
            Ok(())
        };
        let _ = read();
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    let mut counts = std::collections::HashMap::new();
    while let Ok((path, n)) =
        recv.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
    {
        counts.insert(path, n);
    }
    let _ = child.kill();
    child.wait()?;
    Ok(counts)
}

/// Files a copy of the current commit would lack or show in an older state.
pub fn local_edits(dir: &Path) -> Result<usize> {
    let own = owner_files(dir)?;
    let mut args: Vec<&str> = own.iter().flat_map(|set| ["-c", set]).collect();
    args.extend([
        "--no-optional-locks",
        "status",
        "--porcelain",
        "--untracked-files=all",
    ]);
    Ok(git(dir, &args)?.lines().count())
}
/// local_git leaves the owner's Git config out. What decides which files belong into a
/// commit, and with which line endings, still counts.
fn owner_files(repo: &Path) -> Result<Vec<String>> {
    let mut own = vec![];
    for (key, kind) in [
        ("core.excludesFile", "--type=path"),
        ("core.autocrlf", "--no-type"),
        ("core.eol", "--no-type"),
    ] {
        let value = owner_config(repo, kind, key)?;
        if !value.is_empty() {
            own.push(format!("{key}={value}"));
        }
    }
    Ok(own)
}
/// The checkout as it is now, as a commit on top of HEAD: edits, deletions and new files
/// that Git does not ignore. The owner's index, branches and files stay as they are; the
/// commit hangs from no branch, so Git clears it away later. Equal content gives an equal
/// commit, which is what an approval binds to. Also returns the changed paths.
/// Without `keep` nothing is written to the repository: a preview leaves no copy behind.
pub fn snapshot(repo: &Path, keep: bool) -> Result<(String, Vec<String>)> {
    snapshot_with_scan(repo, keep, None)
}

pub fn preview_edits(
    repo: &Path,
    scan: &mut Scan,
    base: Option<&str>,
    limit: usize,
) -> Result<(String, Vec<String>)> {
    snapshot_with_scan(repo, false, Some((scan, base, limit)))
}

fn snapshot_with_scan(
    repo: &Path,
    keep: bool,
    preview: Option<(&mut Scan, Option<&str>, usize)>,
) -> Result<(String, Vec<String>)> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let head = resolve_commit(repo, "HEAD")?;
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("index");
    let current = repo.join(git(repo, &["rev-parse", "--git-path", "index"])?);
    if current.try_exists()? {
        std::fs::copy(&current, &index)?;
        // Git compares against this time to spot files changed right after they were staged.
        let time = current.metadata()?.modified()?;
        std::fs::File::options()
            .write(true)
            .open(&index)?
            .set_modified(time)?;
    }
    let own = owner_files(repo)?;
    let objects = repo.join(git(repo, &["rev-parse", "--git-path", "objects"])?);
    let objects = std::path::absolute(objects)?;
    let command = || -> Result<Command> {
        let mut cmd = local_git(repo)?;
        cmd.env("GIT_INDEX_FILE", &index);
        if !keep {
            cmd.env("GIT_OBJECT_DIRECTORY", dir.path().join("objects"))
                .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &objects);
        }
        for set in &own {
            cmd.args(["-c", set]);
        }
        Ok(cmd)
    };
    let run = |args: &[&str]| -> Result<String> {
        let mut cmd = command()?;
        let at = git(repo, &["show", "-s", "--format=%ct +0000", &head])?;
        for who in ["AUTHOR", "COMMITTER"] {
            cmd.env(format!("GIT_{who}_NAME"), "Gladsheim")
                .env(format!("GIT_{who}_EMAIL"), "local@example.invalid")
                .env(format!("GIT_{who}_DATE"), &at);
        }
        let out = cmd.args(args).output()?;
        ensure!(
            out.status.success(),
            "Uncommitted files could not be read: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
    };
    std::fs::create_dir(dir.path().join("objects"))?;
    let mut paths = run(&["ls-files", "-z", "-m", "-o", "--exclude-standard"])? + "\0";
    paths += &run(&["diff-index", "--cached", "--name-only", "-z", &head])?;
    let size: u64 = paths
        .split('\0')
        .collect::<std::collections::HashSet<_>>()
        .iter()
        .filter_map(|f| std::fs::symlink_metadata(repo.join(f)).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum();
    ensure!(
        size <= LIMIT,
        "The uncommitted files are larger than 64 MiB. Let Git ignore what the question does not need"
    );
    run(&["add", "--all", "--", "."])?;
    let tree = run(&["write-tree"])?;
    if tree == git(repo, &["rev-parse", &format!("{head}^{{tree}}")])? {
        if let Some((scan, Some(base), _)) = preview {
            scan.review(repo, base, &head)?;
        }
        return Ok((head, vec![]));
    }
    let message = format!("Uncommitted changes on top of {head}");
    let sha = run(&["commit-tree", &tree, "-p", &head, "-m", &message])?;
    // Raw entries: OLDMODE NEWMODE OLD NEW STATUS, then the path as it is.
    let raw = run(&["diff-tree", "-r", "-z", "--no-renames", &head, &sha])?;
    // Lowercase or S: the owner told Git to overlook the file, so the index may hold an
    // older version than the one they see.
    let flags = run(&["ls-files", "-v", "-z"])?;
    let overlooked: std::collections::HashSet<&str> = flags
        .split('\0')
        .filter(|l| l.starts_with(|c: char| c.is_ascii_lowercase() || c == 'S'))
        .filter_map(|l| l.get(2..))
        .collect();
    let mut blobs = Vec::new();
    let mut changed = vec![];
    let mut parts = raw.split('\0');
    while let (Some(entry), Some(path)) = (parts.next(), parts.next()) {
        ensure!(
            !overlooked.contains(path),
            "{path} is marked assume-unchanged or skip-worktree, but another version is staged. Unstage it first"
        );
        let field: Vec<_> = entry.split(' ').collect();
        ensure!(
            field.get(1) != Some(&"160000"),
            "{path} is a Git repository of its own and cannot go along. Let Git ignore it or ask without the uncommitted files"
        );
        let shown = path.replace(char::is_control, "?");
        if preview.is_some() && field[1].starts_with("100") {
            blobs.push((field[3], path));
        }
        changed.push(format!("{}  {shown}", field.last().unwrap_or(&"?")));
    }
    if let Some((scan, base, limit)) = preview {
        // Read the exact Git blobs, even if a working tree file has since changed.
        let mut input = tempfile::tempfile()?;
        for (oid, _) in &blobs {
            writeln!(input, "{oid}")?;
        }
        std::io::Seek::rewind(&mut input)?;
        let mut child = command()?
            .args(["cat-file", "--batch"])
            .stdin(input)
            .stdout(std::process::Stdio::piped())
            .spawn()?;
        let mut output = BufReader::new(child.stdout.take().context("Missing Git output")?);
        let mut left = LIMIT;
        let mut scanned = std::collections::HashSet::new();
        for (_, path) in blobs {
            let mut header = String::new();
            output.read_line(&mut header)?;
            let size: u64 = header
                .split_whitespace()
                .nth(2)
                .context("Missing Git blob")?
                .parse()?;
            left = left.checked_sub(size).context("Snapshot exceeds 64 MiB")?;
            let mut bytes = vec![0; size as usize + 1];
            output.read_exact(&mut bytes)?;
            if !bytes.contains(&0) {
                scan.inspect(path, &String::from_utf8_lossy(&bytes));
                scanned.insert(path);
            }
        }
        ensure!(child.wait()?.success(), "Cannot read snapshot");
        // New and context lines are already covered by the blobs.
        let fork = match base {
            Some(base) => {
                let fork = run(&["merge-base", base, &sha])?;
                ensure!(
                    run(&["rev-parse", &format!("{fork}^{{tree}}")])? != tree,
                    "Nothing changed since {base}. Choose an older base"
                );
                fork
            }
            None => head,
        };
        scan.diff(&change_text(command, &fork, &sha, limit)?, &scanned);
    }
    Ok((sha, changed))
}
fn local_git(dir: &Path) -> Result<Command> {
    ensure!(dir.is_dir(), "expected local repository");
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "core.hooksPath=",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.file.allow=always",
            "-c",
            "core.fsmonitor=false",
            "--no-replace-objects",
            "--no-lazy-fetch",
        ]);
    Ok(cmd)
}
/// Git with the owner's own settings, always for this repository.
fn owner_git(repo: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(repo);
    for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR"] {
        cmd.env_remove(key);
    }
    cmd
}
/// One value of the owner's own Git settings for a repository, empty if unset.
/// `local_git` leaves these out.
pub(crate) fn owner_config(repo: &Path, kind: &str, key: &str) -> Result<String> {
    let value = owner_git(repo)
        .args(["config", kind, "--get", key])
        .output()?;
    Ok(String::from_utf8(value.stdout)?.trim().to_owned())
}
/// Where a push to this remote goes with the owner's Git settings. Contacts nothing.
pub(crate) fn push_urls(repo: &Path, remote: &str) -> Result<Vec<String>> {
    let value = owner_git(repo)
        .args(["remote", "get-url", "--push", "--all", "--", remote])
        .output()?;
    Ok(String::from_utf8(value.stdout)?
        .lines()
        .map(str::to_owned)
        .collect())
}
/// A commit of `tree` on `parent` by one person at a given time. No reference moves.
pub(crate) fn commit_tree(
    dir: &Path,
    tree: &str,
    parent: &str,
    (name, email): (&str, &str),
    date: &str,
    message: &str,
) -> Result<String> {
    let mut cmd = local_git(dir)?;
    for who in ["AUTHOR", "COMMITTER"] {
        cmd.env(format!("GIT_{who}_NAME"), name)
            .env(format!("GIT_{who}_EMAIL"), email)
            .env(format!("GIT_{who}_DATE"), date);
    }
    let out = cmd
        .args(["commit-tree", tree, "-p", parent, "-m", message])
        .output()?;
    ensure!(
        out.status.success(),
        "Git refused the commit: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
/// Exit code and output of a Git command whose failure is an answer, e.g. a trial merge.
pub(crate) fn git_code(dir: &Path, args: &[&str]) -> Result<(Option<i32>, String)> {
    let out = local_git(dir)?.args(args).output()?;
    Ok((out.status.code(), String::from_utf8(out.stdout)?))
}
pub(crate) fn raw_git(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(git_bytes(dir, args)?)?)
}
pub(crate) fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = local_git(dir)?.args(args).output().map_err(|e| {
        // A missing directory gives the same error as a missing program.
        if e.kind() == std::io::ErrorKind::NotFound && dir.is_dir() {
            std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "Git is missing from PATH. Install Git 2.45 or later",
            )
        } else {
            e
        }
    })?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
        if msg.contains("unknown option: --no-lazy-fetch") {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "Update Git to 2.45 or later, --no-lazy-fetch is missing",
            )
            .into());
        }
        for (marker, kind) in [
            ("no space left", std::io::ErrorKind::StorageFull),
            ("disk quota exceeded", std::io::ErrorKind::QuotaExceeded),
            ("permission denied", std::io::ErrorKind::PermissionDenied),
            (
                "not enough space on the disk",
                std::io::ErrorKind::StorageFull,
            ),
        ] {
            if msg.contains(marker) {
                return Err(std::io::Error::from(kind).into());
            }
        }
        anyhow::bail!("git {} failed", args[0])
    }
    Ok(out.stdout)
}
/// Inspect a trusted, idle checkout without refreshing its index.
pub fn rescue_status(path: &Path) -> Result<serde_json::Value> {
    let gitdir = path.join(".git");
    ensure!(
        gitdir.symlink_metadata()?.is_dir()
            && !gitdir.join("objects/info/alternates").try_exists()?
            && !gitdir.join("commondir").try_exists()?
            && !gitdir.join("worktrees").try_exists()?
            && !gitdir.join("index.lock").try_exists()?,
        "requires an idle, self-contained Git checkout"
    );
    let head = resolve_commit(path, "HEAD")?;
    git(path, &["fsck", "--no-progress", "--no-dangling"])?;
    let status = raw_git(
        path,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain",
            "--ignored",
            "--untracked-files=all",
        ],
    )?;
    Ok(serde_json::json!({"head":head,"changes":status.lines().collect::<Vec<_>>()}))
}
pub fn verify(path: &Path, sha: &str) -> Result<()> {
    ensure!(
        !path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
        "The working copy {} is gone. Was the temporary directory emptied? This room cannot go on, its answers stay readable. Open a new one. If GLADSHEIM_WORK is set, let it name a permanent directory",
        path.display()
    );
    // Reject a replaced checkout or a fallback to an enclosing repository.
    for entry in [path.to_owned(), path.join(".git")] {
        ensure!(
            entry.symlink_metadata()?.file_type().is_dir(),
            "missing or redirected checkout"
        );
    }
    // Git status can silently omit entries marked assume-unchanged or skip-worktree.
    ensure!(
        git(path, &["rev-parse", "HEAD"])? == sha
            && git(path, &["ls-files", "-v"])?
                .lines()
                .all(|line| line.starts_with("H ")),
        "changed worktree or revision"
    );
    check_status(path, false)
}

// Git can report a freshly checked out CRLF blob as modified because adding it
// would normalize it. Require the actual file to match the committed bytes too.
fn normalization(dir: &Path, name: &str) -> Result<bool> {
    let (code, _) = git_code(
        dir,
        &[
            "--literal-pathspecs",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-cr-at-eol",
            "--quiet",
            "HEAD",
            "--",
            name,
        ],
    )?;
    Ok(code == Some(0)
        && dir.join(name).symlink_metadata()?.is_file()
        && git(dir, &["hash-object", "--no-filters", "--", name])?
            == git(dir, &["rev-parse", "--verify", &format!("HEAD:{name}")])?)
}

pub(crate) fn check_status(dir: &Path, tracked_only: bool) -> Result<()> {
    let mut args = vec!["status", "--porcelain", "-z", "--no-renames"];
    if tracked_only {
        args.push("--untracked-files=no");
    } else {
        args.extend(["--ignored", "--untracked-files=all"]);
    }
    for entry in raw_git(dir, &args)?.split_terminator('\0') {
        let name = entry.get(3..).context("Invalid Git status")?;
        if !entry.starts_with(" M ") || !normalization(dir, name)? {
            return Err(capacity::ChangedFile(name.into()).into());
        }
    }
    Ok(())
}
/// Where the work under review began: the last commit it shares with `base`.
/// It is part of the revision's own history, so every copy of it has it too.
pub(crate) fn fork(repo: &Path, base: &str, sha: &str) -> Result<Option<String>> {
    let base = resolve_commit(repo, base)?;
    let (code, out) = git_code(repo, &["merge-base", &base, sha])?;
    match code {
        Some(0) => Ok(Some(out.trim().to_owned())),
        Some(1) => Ok(None),
        _ => bail!("git merge-base failed"),
    }
}
/// Resolve the base used for both the context preview and the review.
pub fn review_base(repo: &Path, base: &str, sha: &str) -> Result<String> {
    let fork = fork(repo, base, sha)?.context("The base shares no history with this revision")?;
    let tree = |rev: &str| {
        git(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{rev}^{{tree}}"),
            ],
        )
    };
    ensure!(
        tree(&fork)? != tree(sha)?,
        "Nothing changed since {base}. Choose an older base"
    );
    Ok(fork)
}

/// The change from `base` to `sha` for a reader without a shell: every changed path, then
/// the diff file by file as far as `limit` bytes reach.
pub fn changes(repo: &Path, base: &str, sha: &str, limit: usize) -> Result<String> {
    change_text(|| local_git(repo), base, sha, limit)
}

impl Scan {
    pub fn review(&mut self, repo: &Path, base: &str, sha: &str) -> Result<String> {
        let fork = review_base(repo, base, sha)?;
        self.changes(repo, &fork, sha)?;
        Ok(fork)
    }

    /// The diff of an open review. After a revision it can be empty.
    pub fn changes(&mut self, repo: &Path, base: &str, sha: &str) -> Result<()> {
        self.diff(&changes(repo, base, sha, 100_000)?, &Default::default());
        Ok(())
    }
}

// Only the patch is for display. Keep paths and object IDs exact.
fn display_patch(bytes: &[u8]) -> (std::borrow::Cow<'_, str>, Vec<usize>) {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (text.into(), Vec::new());
    }
    let mut text = String::new();
    let mut non_utf8 = Vec::new();
    let mut files = 0;
    let mut header = None;
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        if line.starts_with(b"diff --git ") {
            header = Some(text.len());
            files += 1;
        }
        let line = String::from_utf8_lossy(line);
        if matches!(line, std::borrow::Cow::Owned(_))
            && let Some(start) = header.take()
        {
            non_utf8.push(files - 1);
            text.insert_str(start + "diff --git ".len(), "[non-UTF-8] ");
        }
        text.push_str(&line);
    }
    (text.into(), non_utf8)
}

fn change_text(
    command: impl Fn() -> Result<Command>,
    base: &str,
    sha: &str,
    limit: usize,
) -> Result<String> {
    let diff = |flag: &str| -> Result<_> {
        let mut child = command()?
            .args([
                "-c",
                "core.quotePath=false",
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--no-color",
                flag,
                base,
                sha,
                "--",
            ])
            .stdout(std::process::Stdio::piped())
            .spawn()?;
        let out = BufReader::new(child.stdout.take().context("Missing diff")?);
        Ok((child, out))
    };
    let (mut git, names) = diff("--name-status")?;
    let (mut text, mut more) = (String::new(), 0);
    for name in names.split(b'\n') {
        // The list goes into every prompt, so a huge generated change needs an end.
        if text.len() < 64 * 1024 {
            text.push_str(&String::from_utf8_lossy(&name?));
            text.push('\n');
        } else {
            name?;
            more += 1;
        }
    }
    if more > 0 {
        text += &format!("and {more} more files\n");
    }
    ensure!(git.wait()?.success(), "git diff failed");
    if limit == 0 {
        return Ok(text);
    }
    let (mut left_out, mut room) = (0, limit);
    text.push('\n');
    let (mut git, mut patch) = diff("--patch")?;
    // Keep at most one candidate file. Even one line can exceed the whole allowance.
    let mut file = Vec::new();
    let mut line = Vec::new();
    let mut start = true;
    loop {
        line.clear();
        let done = (&mut patch).take(16384).read_until(b'\n', &mut line)? == 0;
        if done || start && line.starts_with(b"diff --git ") {
            let (bytes, _) = display_patch(&file);
            // Trailing spaces belong to the change.
            let body = bytes.trim_start_matches("diff --git ");
            let body = body.strip_suffix('\n').unwrap_or(body);
            if file.len() > limit + 16 || body.len() > room {
                left_out += 1;
            } else if !body.is_empty() {
                room -= body.len();
                text += &format!("diff --git {body}\n");
            }
            file.clear();
        }
        if done {
            break;
        }
        if file.len() <= limit + 16 {
            file.extend_from_slice(&line);
        }
        start = line.ends_with(b"\n");
    }
    ensure!(git.wait()?.success(), "git diff failed");
    if left_out > 0 {
        text += &format!(
            "Too long to include: the diff of {left_out} files. Read them in the checkout.\n"
        );
    }
    Ok(text)
}
/// Say what Git's refusal means. A missing or old Git and file errors keep their own message.
fn explain(e: anyhow::Error, meaning: impl FnOnce() -> String) -> anyhow::Error {
    if e.is::<std::io::Error>() {
        e
    } else {
        e.context(meaning())
    }
}
/// Use Git's relative path so checkout names with whitespace survive intact.
pub fn repository_root(directory: &Path) -> Result<std::path::PathBuf> {
    let directory = directory
        .canonicalize()
        .with_context(|| format!("No such repository: {}", directory.display()))?;
    let up = git(&directory, &["rev-parse", "--show-cdup"]).map_err(|e| {
        explain(e, || {
            format!("Not a Git repository: {}", directory.display())
        })
    })?;
    ensure!(
        up.chars().all(|c| matches!(c, '.' | '/')),
        "invalid repository path"
    );
    if up.is_empty() {
        return Ok(directory);
    }
    Ok(directory.join(up).canonicalize()?)
}
/// Git looks upwards for a repository. A registered checkout that is gone must
/// not stand for the project around it.
pub(crate) fn check_root(dir: &Path) -> Result<()> {
    ensure!(
        dir.canonicalize()
            .ok()
            .zip(repository_root(dir).ok())
            .is_some_and(|(real, root)| real == root),
        "{} is no longer the root of a Git checkout. Register it again",
        dir.display()
    );
    Ok(())
}
pub fn resolve_commit(repo: &Path, revision: &str) -> Result<String> {
    let sha = git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
    )
    .map_err(|e| {
        explain(e, || {
            format!(
                "No commit {revision}. Choose a Git repository with at least one commit: {}",
                repo.display()
            )
        })
    })?;
    ensure!(
        matches!(sha.len(), 40 | 64) && sha.bytes().all(|c| c.is_ascii_hexdigit()),
        "expected one commit"
    );
    Ok(sha)
}

pub(super) fn prepare_turn(
    seat: &Path,
    repo: Option<&Path>,
    commit: Option<&str>,
    brief: &str,
) -> Result<(TempDir, String)> {
    let root = seat.parent().context("missing workspace root")?;
    if let Some(commit) = commit {
        let (sha, mut dirs) = prepare(repo.unwrap_or(seat), commit, Some(root), 1)?;
        ensure!(sha == commit, "Selected commit changed");
        Ok((dirs.pop().context("missing checkout")?, sha))
    } else {
        capacity::probe(root, 1)?;
        let dir = topic_source(brief, Some(root))?;
        let sha = resolve_commit(dir.path(), "HEAD")?;
        Ok((dir, sha))
    }
}

pub fn prepare(
    repo: &Path,
    revision: &str,
    root: Option<&Path>,
    count: usize,
) -> Result<(String, Vec<TempDir>)> {
    let (sha, copies, _) = prepare_source(repo, revision, root, count)?;
    Ok((sha, copies))
}

pub(crate) fn git_source(repo: &Path) -> Result<&str> {
    let source = repo
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("non UTF-8 repository"))?;
    // Git interprets Rust's verbatim drive prefix as an scp-style remote.
    #[cfg(windows)]
    let source = {
        use std::path::{Component, Prefix};
        ensure!(
            matches!(repo.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_))),
            "local drive required"
        );
        source.strip_prefix(r"\\?\").unwrap_or(source)
    };
    Ok(source)
}

pub(crate) fn prepare_source(
    repo: &Path,
    revision: &str,
    root: Option<&Path>,
    count: usize,
) -> Result<(String, Vec<TempDir>, std::path::PathBuf)> {
    let repo = repository_root(repo)?;
    let sha = resolve_commit(&repo, revision)?;
    let root = work_root(root);
    let root = root
        .canonicalize()
        .map_err(|e| capacity::failure(&root, count, &e.into()))?;
    ensure!(
        !root.starts_with(&repo),
        "The working copies would be inside this repository. Set GLADSHEIM_WORK to a private directory outside it"
    );
    let wanted = Wanted {
        repo,
        sha,
        root,
        count,
    };
    let prepared = DESK.with_borrow_mut(|desk| match std::mem::take(desk) {
        Desk::Inline => None,
        Desk::Ready(p) if p.wanted == wanted => Some(p.copies),
        // Also when the branch moved in the meantime: ask for the new commit.
        _ => {
            *desk = Desk::Asked(wanted.clone());
            Some(Err(anyhow::anyhow!("The copies are still being prepared")))
        }
    });
    let copies = prepared.unwrap_or_else(|| wanted.copies())?;
    Ok((wanted.sha, copies, wanted.repo))
}

static DEFAULT_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Name the place for working copies when a request names none. The program does so at start.
pub fn set_default_root(path: PathBuf) {
    let _ = DEFAULT_ROOT.set(path);
}

pub(crate) fn work_root(root: Option<&Path>) -> PathBuf {
    root.or(DEFAULT_ROOT.get().map(PathBuf::as_path))
        .map(Path::to_owned)
        .unwrap_or_else(std::env::temp_dir) // library use without a home
}

/// Private copies a request needs. Fetching a long history takes many seconds, so the
/// engine has them made in another thread and then handles the request again.
#[derive(Clone, PartialEq)]
pub struct Wanted {
    repo: std::path::PathBuf,
    sha: String,
    root: std::path::PathBuf,
    count: usize,
}
pub struct Prepared {
    wanted: Wanted,
    copies: Result<Vec<TempDir>>,
}
#[derive(Default)]
enum Desk {
    #[default]
    Inline,
    Ask,
    Asked(Wanted),
    Ready(Prepared),
}
thread_local! {
    static DESK: std::cell::RefCell<Desk> = const { std::cell::RefCell::new(Desk::Inline) };
}

/// Handle a request up to the point where it needs copies, and name them instead. With
/// these it runs again. What it then does not use is removed.
/// Nothing may be saved before that point that a second run would not find again.
pub fn or_wanted<T>(
    prepared: Option<Prepared>,
    run: impl FnOnce() -> Result<T>,
) -> std::result::Result<Result<T>, Wanted> {
    DESK.set(prepared.map_or(Desk::Ask, Desk::Ready));
    let result = run();
    match (DESK.take(), result) {
        (Desk::Asked(wanted), Err(_)) => Err(wanted),
        (_, result) => Ok(result),
    }
}

impl Wanted {
    pub fn prepare(self) -> Prepared {
        Prepared {
            copies: self.copies(),
            wanted: self,
        }
    }

    fn copies(&self) -> Result<Vec<TempDir>> {
        let Self {
            repo,
            sha,
            root,
            count,
        } = self;
        let source = git_source(repo)?;
        let (available, needed) = capacity::check(repo, sha, root, *count)?;
        let mut copies: Vec<TempDir> = Vec::with_capacity(*count);
        for index in 1..=*count {
            let copy = (|| -> Result<TempDir> {
                let mut builder = Builder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    builder.permissions(std::fs::Permissions::from_mode(0o700));
                }
                let dir = builder.prefix("gladsheim-").tempdir_in(root)?;
                if let Some(first) = copies.first() {
                    // The history is the slow part. Copy it, never link it: each seat may write.
                    copy_tree(&first.path().join(".git"), &dir.path().join(".git"))?;
                } else {
                    fetch(dir.path(), source, sha)?;
                }
                Ok(dir)
            })();
            copies.push(copy.map_err(|e| self.failed(index, available, needed, &e))?);
        }
        for (i, dir) in copies.iter().enumerate() {
            git(dir.path(), &["checkout", "--detach", sha])
                .and_then(|_| verify(dir.path(), sha))
                .map_err(|e| self.failed(i + 1, available, needed, &e))?;
        }
        Ok(copies)
    }

    fn failed(&self, copy: usize, available: u64, needed: u64, e: &anyhow::Error) -> anyhow::Error {
        anyhow::Error::new(capacity::Problem {
            copy: Some(copy),
            available: Some(available),
            estimate: Some(needed),
            ..capacity::failure(&self.root, self.count, e)
        })
    }
}

fn fetch(dir: &Path, source: &str, sha: &str) -> Result<()> {
    let format = if sha.len() == 64 { "sha256" } else { "sha1" };
    git(
        dir,
        &[
            "init",
            "--quiet",
            "--template=",
            &format!("--object-format={format}"),
        ],
    )?;
    // A snapshot may have no branch. Ask only for the selected history.
    git(
        dir,
        &[
            "fetch",
            // It would go on in the background and move files while the next seat's copy is made.
            "--no-auto-maintenance",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            // The source may itself be a shallow clone.
            "--update-shallow",
            "--upload-pack=git -c uploadpack.allowAnySHA1InWant=true upload-pack",
            "--",
            source,
            sha,
        ],
    )?;
    Ok(())
}

/// A repository Git just created holds only folders and regular files.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            ensure!(kind.is_file(), "unexpected file in a new repository");
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Build a fresh source for a discussion without copying the caller's repository.
pub(crate) fn topic_source(brief: &str, root: Option<&Path>) -> Result<TempDir> {
    let mut builder = Builder::new();
    builder.prefix("gladsheim-topic-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(work_root(root))?;
    let path = dir.path();
    git(
        path,
        &["init", "--quiet", "--template=", "--object-format=sha1"],
    )?;
    std::fs::write(path.join("BRIEF.md"), brief)?;
    git(path, &["add", "--", "BRIEF.md"])?;
    git(
        path,
        &[
            "-c",
            "user.name=Gladsheim",
            "-c",
            "user.email=local@example.invalid",
            "commit",
            "-qm",
            "Discussion brief",
        ],
    )?;
    // Tiny, and a second run would create another commit: copy it right away.
    DESK.set(Desk::Inline);
    Ok(dir)
}

/// Digest of the clone's Git metadata that could make the engine's own Git run code:
/// config, info, hooks, HEAD, refs files and alternates. Taken before the writer starts.
pub fn git_state(dir: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let git_dir = dir.join(".git");
    let mut hash = Sha256::new();
    let mut add = |path: &Path| -> Result<()> {
        hash.update(
            path.strip_prefix(&git_dir)
                .unwrap_or(path)
                .to_string_lossy()
                .as_bytes(),
        );
        match std::fs::symlink_metadata(path) {
            // A client's sandbox leaves empty files and folders where it blocked a path.
            // Git reads nothing from them.
            Ok(m) if m.is_file() && m.len() == 0 => hash.update(b"absent"),
            Ok(m) if m.is_file() => hash.update(std::fs::read(path)?),
            Ok(m) => hash.update(format!("{:?}", m.file_type())),
            Err(_) => hash.update(b"absent"),
        }
        Ok(())
    };
    for name in [
        "config",
        "HEAD",
        "packed-refs",
        "commondir",
        "objects/info/alternates",
        "info/attributes",
        "info/exclude",
        "info/sparse-checkout",
    ] {
        add(&git_dir.join(name))?;
    }
    for sub in ["hooks", "info"] {
        if let Ok(dir) = std::fs::read_dir(git_dir.join(sub)) {
            let mut names: Vec<_> = dir.flatten().map(|e| e.path()).collect();
            names.sort();
            for name in names {
                let empty = match std::fs::symlink_metadata(&name)? {
                    m if m.is_dir() => std::fs::read_dir(&name)?.next().is_none(),
                    m => m.is_file() && m.len() == 0,
                };
                if empty {
                    continue;
                }
                add(&name)?;
            }
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Files that steer an agent working in the checkout, e.g. the next reviewer.
fn instruction_file(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    matches!(
        base.as_str(),
        "claude.md" | "claude.local.md" | "agents.md" | "agents.override.md"
    )
}

pub const DIFF_TRUNCATED: &str = "\n[diff truncated, read the checkout]\n";

/// The stored writer diff can end at 128 KiB. Read the whole reviewed range,
/// including earlier corrections, without consulting the index or working tree.
pub fn reviewed_diff(dir: &Path, base: &str, reviewed: &str) -> Result<serde_json::Value> {
    use serde_json::json;
    ensure!(
        dir.symlink_metadata()?.is_dir() && dir.join(".git").symlink_metadata()?.is_dir(),
        "missing or redirected checkout"
    );
    let output = git_bytes(
        dir,
        &[
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            // Check both ends of a rename, including a move out of tests.
            "--no-renames",
            "--numstat",
            "-z",
            "--patch",
            "--end-of-options",
            base,
            reviewed,
            "--",
        ],
    )?;
    let (stats, patch) = match output.windows(2).position(|w| w == b"\0\0") {
        Some(i) => (std::str::from_utf8(&output[..i])?, &output[i + 2..]),
        None => ("", &[][..]),
    };
    let (patch, non_utf8) = display_patch(patch);
    let mut files = Vec::new();
    let mut tests = Vec::new();
    let mut changes = patch.split("\ndiff --git ");
    for row in stats.split_terminator('\0') {
        let mut fields = row.splitn(3, '\t');
        // Git reports a dash for each count on a binary file.
        let added = fields.next().and_then(|n| n.parse::<u64>().ok());
        let removed = fields.next().and_then(|n| n.parse::<u64>().ok());
        let path = fields.next().context("missing path in Git line counts")?;
        files.push(json!({"path":path,"added":added,"removed":removed}));
        let change = changes.next().unwrap_or_default();
        if !test_file(path) {
            continue;
        }
        let status = match change.lines().nth(1).unwrap_or_default() {
            line if line.starts_with("deleted file mode ") => "deleted",
            line if line.starts_with("new file mode ") => "added",
            _ => "changed",
        };
        let rust = path.ends_with(".rs");
        let skip = change
            .lines()
            .skip_while(|line| !line.starts_with("@@ "))
            .any(|line| {
                // In Rust .skip( belongs to iterators. Its attribute can state a reason.
                if rust {
                    // ponytail: by line. A string that spans lines can still look like one.
                    let line = line.replace([' ', '\t'], "").replace("\\\"", "");
                    let code: String = line.split('"').step_by(2).collect();
                    let code = code.split("//").next().unwrap_or_default();
                    return code.starts_with('+')
                        && (code.contains("#[ignore]") || code.contains("#[ignore="));
                }
                line.starts_with('+')
                    && (["#[ignore]", "@skip", ".skip(", "t.Skip("]
                        .iter()
                        .any(|marker| line.contains(marker))
                        || line.match_indices("xit(").any(|(i, _)| {
                            !line[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_')
                        }))
            });
        tests
            .push(json!({"path":path,"status":status,"added":added,"removed":removed,"skip":skip}));
    }
    for i in non_utf8 {
        files
            .get_mut(i)
            .context("Missing file in Git line counts")?["non_utf8"] = json!(true);
    }
    let mut diff = json!({"files":files,"lines":patch.lines().count(),"text":patch});
    if !tests.is_empty() {
        tests.sort_by_key(|t| {
            (
                t["status"] != "deleted",
                t["removed"].as_u64() <= t["added"].as_u64(),
            )
        });
        diff["changed_tests"] = json!(tests);
    }
    Ok(diff)
}

fn test_file(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let mut parts = path.rsplit('/');
    let name = parts.next().unwrap_or_default();
    parts.any(|p| matches!(p, "test" | "tests" | "spec" | "__tests__"))
        || name.starts_with("test_")
        || ["_test.", ".test.", ".spec."]
            .iter()
            .any(|pattern| name.contains(pattern))
}

/// Fetch the candidate so both trees are available, then restore only literal test paths.
pub fn red_green(
    dir: &Path,
    plan: &serde_json::Value,
    record: &mut serde_json::Value,
    stop: &dyn Fn() -> bool,
    permitted: &dyn Fn() -> Result<()>,
) -> Result<()> {
    use serde_json::json;
    let Some(tests) = record["changed_tests"].as_array().filter(|a| !a.is_empty()) else {
        record["red_green"] = json!("no test files changed");
        return Ok(());
    };
    let run = || -> Result<serde_json::Value> {
        let revision = record["revision"]
            .as_str()
            .context("Missing writer commit")?;
        let base = crate::work::review_base(plan)
            .as_str()
            .context("Missing base")?;
        let (_, copies) = prepare(dir, revision, dir.parent(), 1)?;
        let copy = copies[0].path();
        git(copy, &["checkout", "--detach", base])?;
        let mut names: Vec<_> = tests.iter().filter_map(|t| t["path"].as_str()).collect();
        names.sort_unstable();
        let mut args = vec![
            "--literal-pathspecs",
            "restore",
            "--source",
            revision,
            "--staged",
            "--worktree",
            "--",
        ];
        args.extend_from_slice(&names);
        git(copy, &args)?;
        // A path that became a directory could also restore non-test files.
        let restored = raw_git(
            copy,
            &["diff", "--cached", "--no-renames", "--name-only", "-z"],
        )?;
        ensure!(
            restored.split_terminator('\0').eq(names),
            "Could not isolate the changed tests"
        );
        ensure!(!stop(), "Red-green stopped");
        permitted()?;
        // The restored tests are staged. Compare Git's settings before anything else.
        let state = || -> Result<_> {
            Ok((
                git_state(copy)?,
                raw_git(
                    copy,
                    &["status", "--porcelain", "-z", "--no-renames", "-uno"],
                )?,
                git(copy, &["write-tree"])?,
            ))
        };
        let before = state()?;
        let test = assignment_test(copy, plan, stop, permitted)?;
        ensure!(
            git_state(copy)? == before.0 && state()? == before,
            "The project test changed tracked files on the base"
        );
        Ok(test)
    };
    let test = match run() {
        Ok(test) => test,
        Err(e) => json!({"tests":e.to_string()}),
    };
    record["red_green"] = json!(match test["test_status"].as_str() {
        Some("failed") => "proven",
        Some("passed") => "not proven",
        _ => "could not run",
    });
    record["red_green_output"] = json!(test["test_output"].as_str().unwrap_or_default());
    record["red_green_test"] = test["tests"].clone();
    Ok(())
}

/// Compare both ends of a rename and include deletions, even after a correction.
pub(crate) fn required_reviews(
    dir: &Path,
    plan: &serde_json::Value,
    revision: &str,
) -> Result<Vec<serde_json::Value>> {
    let base = crate::work::review_base(plan)
        .as_str()
        .context("Missing assignment base")?;
    let names = raw_git(
        dir,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            "--end-of-options",
            base,
            revision,
            "--",
        ],
    )?;
    Ok(crate::work::reviewers(plan, Some(&names)))
}

// A line of equals signs alone can be a heading. Look for an added conflict block.
fn check_conflicts(dir: &Path, base: &str) -> Result<()> {
    let patch = git_bytes(
        dir,
        &[
            "diff",
            "--cached",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--unified=0",
            base,
            "--",
        ],
    )?;
    let mut width = 0;
    let mut middle = false;
    for line in patch.split(|&b| b == b'\n') {
        if line.starts_with(b"diff --git ") {
            width = 0;
        }
        let Some(line) = line.strip_prefix(b"+") else {
            continue;
        };
        let Some(&mark @ (b'<' | b'=' | b'>')) = line.first() else {
            continue;
        };
        let n = line.iter().take_while(|&&b| b == mark).count();
        if n < 7 || line.get(n).is_some_and(|b| !b.is_ascii_whitespace()) {
            continue;
        }
        match mark {
            b'<' => {
                width = n;
                middle = false;
            }
            b'=' if n == width => middle = true,
            b'>' if n == width && middle => {
                bail!("Unresolved conflict markers in the saved worktree")
            }
            _ => {}
        }
    }
    Ok(())
}

/// Commit what the writer changed in its private checkout, then run the owner's project test.
/// Nothing from model output is executed by Gladsheim itself; the test is the owner's argv,
/// run in a sandbox unless the owner explicitly allowed otherwise.
pub fn commit_worktree(
    dir: &Path,
    base: &str,
    plan: &serde_json::Value,
    before: &str,
    stop: &dyn Fn() -> bool,
) -> Result<serde_json::Value> {
    writer_result(dir, base, plan, before, stop, &|| Ok(()), None, base)
}

/// Save partial edits under the same file rules. Only a finished attempt goes to the test.
#[allow(clippy::too_many_arguments)]
pub fn writer_result(
    dir: &Path,
    base: &str,
    plan: &serde_json::Value,
    before: &str,
    stop: &dyn Fn() -> bool,
    permitted: &dyn Fn() -> Result<()>,
    question: Option<&str>,
    attempt_base: &str,
) -> Result<serde_json::Value> {
    use serde_json::json;
    let approved = crate::work::review_base(plan)
        .as_str()
        .context("Missing assignment base")?;
    for entry in [dir.to_owned(), dir.join(".git")] {
        ensure!(
            entry.symlink_metadata()?.file_type().is_dir(),
            "missing or redirected checkout"
        );
    }
    ensure!(
        git_state(dir)? == before,
        "The writer changed Git settings of its checkout. Inspect it; nothing was committed"
    );
    ensure!(
        git(dir, &["rev-parse", "HEAD"])? == base,
        "The writer moved HEAD itself. Inspect the retained checkout"
    );
    // Build output of the writer is not part of the change; name what is dropped.
    let mut dropped: Vec<String> = git(dir, &["clean", "-nffdX"])?
        .lines()
        .filter_map(|l| l.strip_prefix("Would remove "))
        .map(str::to_owned)
        .collect();
    if dropped.len() > 50 {
        let more = dropped.len() - 50;
        dropped.truncate(50);
        dropped.push(format!("and {more} more"));
    }
    git(dir, &["clean", "-ffdXq"])?;
    git(dir, &["add", "-A", "--", "."])?;
    let checked = (|| -> Result<bool> {
        let raw = raw_git(dir, &["diff", "--cached", "--raw", "-z", "--no-renames"])?;
        let mut edited = false;
        let files = plan["policy"]["files"].as_array();
        let mut fields = raw.split('\0').filter(|f| !f.is_empty());
        while let Some(meta) = fields.next() {
            let name = fields.next().context("unexpected diff")?;
            let mut modes = meta.trim_start_matches(':').split(' ');
            let old_mode = modes.next().unwrap_or_default();
            let new_mode = modes.next().unwrap_or_default();
            // Deleting or replacing a link counts like adding one.
            ensure!(
                ![old_mode, new_mode]
                    .iter()
                    .any(|mode| matches!(*mode, "120000" | "160000")),
                "{name}: links and submodules need the owner's decision"
            );
            if meta.ends_with(" M") && normalization(dir, name)? {
                git(
                    dir,
                    &["--literal-pathspecs", "restore", "--staged", "--", name],
                )?;
                continue;
            }
            edited = true;
            let allowed = match files {
                // Instruction files stay excluded even when listed (H12).
                Some(list) => list.iter().any(|f| f == name) && !instruction_file(name),
                None => name.split('/').all(|c| !c.starts_with('.')) && !instruction_file(name),
            };
            ensure!(
                allowed,
                "{name} is outside the permitted files. Does the owner authorize it? Review the plan before changing scope"
            );
        }
        if plan["scope"] == crate::work::TEXT_SCOPE {
            let stats = raw_git(
                dir,
                &[
                    "diff",
                    "--cached",
                    "--numstat",
                    "-z",
                    "--no-renames",
                    "--no-textconv",
                ],
            )?;
            for row in stats.split_terminator('\0') {
                if let Some(path) = row.strip_prefix("-\t-\t") {
                    bail!("Binary change outside the text-only scope: {path}");
                }
            }
        }
        if question.is_some() {
            return Ok(edited);
        }
        let differs = |from: &str| -> Result<bool> {
            let names = [
                "diff",
                "--cached",
                "--no-renames",
                "--name-only",
                "-z",
                from,
            ];
            Ok(!raw_git(dir, &names)?.is_empty())
        };
        // Edits before a question can be undone after it.
        ensure!(
            edited && attempt_base == approved || differs(attempt_base)?,
            "writer supplied no tracked difference"
        );
        check_conflicts(dir, approved)?;
        if plan["tests"] == "diff-check+json" {
            let names = raw_git(
                dir,
                // As in the scope check: a rename is a deletion plus an addition (N21).
                &[
                    "diff",
                    "--cached",
                    "--name-only",
                    "-z",
                    "--no-renames",
                    "--diff-filter=AMT",
                    attempt_base,
                ],
            )?;
            for name in names.split('\0').filter(|n| n.ends_with(".json")) {
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(dir.join(name))?)
                    .with_context(|| format!("{name}: JSON validation failed"))?;
            }
        }
        ensure!(
            differs(approved)?,
            "The writer undid the whole change. Nothing differs from the approved base"
        );
        Ok(edited)
    })();
    let edited = checked.inspect_err(|_| {
        // Leave the writer's files for inspection, but nothing staged by Gladsheim.
        let _ = git(dir, &["reset", "-q"]);
    })?;
    if edited {
        git(
            dir,
            &[
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "user.name=Gladsheim local work",
                "-c",
                "user.email=local@example.invalid",
                "commit",
                "--no-gpg-sign",
                "--no-verify",
                "-qm",
                if question.is_some() {
                    "Unfinished edits before an owner question"
                } else {
                    "Proposed change for independent review"
                },
            ],
        )?;
    }
    let sha = resolve_commit(dir, "HEAD")?;
    verify(dir, &sha)
        .with_context(|| format!("Commit {sha} left changes behind. Inspect the checkout"))?;
    if let Some(question) = question {
        return Ok(
            json!({"role":"writer","profile":plan["writer"],"revision":sha,
            "attempt_base":attempt_base,"verdict":"question","finding":question,"dropped_ignored":dropped}),
        );
    }
    let mut reviewed = reviewed_diff(dir, approved, &sha)?;
    let serde_json::Value::String(mut diff) = reviewed["text"].take() else {
        bail!("Missing writer diff");
    };
    if diff.len() > 128 * 1024 {
        let mut cut = 128 * 1024;
        while !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        diff.truncate(cut);
        diff.push_str(DIFF_TRUNCATED);
    }
    // Our own commit moves a detached HEAD: compare against the state right before the test.
    let committed = git_state(dir)?;
    let mut record = assignment_test(dir, plan, stop, permitted)?;
    let passed = record["tests_passed"] == true;
    // The test sees .git read-only; a changed state here means something else wrote it.
    let intact = git_state(dir)? == committed;
    if record["tests_passed"].is_null() {
        // The setup ended early. Its reason counts, not what it left behind.
        ensure!(intact, "{}", record["tests"].as_str().unwrap_or_default());
        restore(dir, &sha)?;
    }
    ensure!(
        intact,
        "Git settings of the checkout changed during the project test. Inspect it before any further Git command"
    );
    ensure!(
        check_status(dir, true).is_ok() && git(dir, &["rev-parse", "HEAD"])? == sha,
        "The project test changed tracked files. Inspect the retained checkout"
    );
    // Build output is not part of the revision. Leave the checkout as committed.
    git(dir, &["clean", "-ffdxq"])?;
    verify(dir, &sha)?;
    record["role"] = json!("writer");
    record["revision"] = json!(sha);
    record["diff"] = json!(diff);
    if reviewed["changed_tests"].is_array() {
        record["changed_tests"] = reviewed["changed_tests"].take();
    }
    record["dropped_ignored"] = json!(dropped);
    if passed
        && plan["policy"]["review_files"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
    {
        record["reviewers"] = json!(required_reviews(dir, plan, &sha)?);
    }
    Ok(record)
}

/// A read-only path for the project test. Returns the resolved path to bind,
/// or why it is refused: it must not contain or lie in the home directory itself,
/// Gladsheim's home (engine socket), runtime or secret directories, and its
/// tree must hold no socket. Missing paths stay allowed and bind nothing.
/// What a sandboxed project test sees of the host: programs, libraries and the
/// public part of /etc. Other host data (/srv, /opt, private /etc files) stays out (N11).
pub const SYSTEM: &[&str] = &[
    "/nix",
    "/usr",
    "/bin",
    "/lib",
    "/lib64",
    "/etc/static",
    "/etc/profiles",
    "/etc/ssl",
    "/etc/pki",
    "/etc/ca-certificates",
    "/etc/alternatives",
    "/etc/hosts",
    "/etc/resolv.conf",
    "/etc/nsswitch.conf",
    "/etc/passwd",
    "/etc/group",
    "/etc/localtime",
];

pub fn readable(path: &Path) -> std::result::Result<PathBuf, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("{} must be absolute without ..", path.display()));
    }
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let home = var("HOME");
    let gladsheim = var("GLADSHEIM_HOME").or_else(|| home.as_ref().map(|h| h.join(".gladsheim")));
    let resolve = |p: PathBuf| p.canonicalize().unwrap_or(p);
    let mut guarded: Vec<PathBuf> = [home.clone(), gladsheim.clone(), var("XDG_RUNTIME_DIR")]
        .into_iter()
        .flatten()
        .map(resolve)
        .collect();
    guarded.extend(
        [
            "/run",
            "/var/run",
            "/proc",
            "/dev",
            "/sys",
            "/tmp",
            "/var/tmp",
            "/nix/var/nix",
        ]
        // Resolved like the named path: on macOS /tmp is /private/tmp.
        .map(|p| resolve(PathBuf::from(p))),
    );
    let secret: Vec<PathBuf> = home
        .iter()
        .flat_map(|h| {
            [
                ".ssh",
                ".gnupg",
                ".config",
                ".local/share/keyrings",
                ".docker",
                ".kube",
                ".aws",
            ]
            .map(|d| resolve(h.join(d)))
        })
        .chain(gladsheim.into_iter().map(resolve))
        .chain(
            ["/run", "/var/run", "/proc", "/dev", "/sys", "/etc/ssh"]
                .map(|p| resolve(PathBuf::from(p))),
        )
        .collect();
    // Below the home, hidden trees hold credentials (~/.codex, ~/.mcp.json, ~/.claude ...).
    // Only named build caches are readable.
    // ponytail: fixed list, extend when a toolchain cache is missing.
    const CACHES: &[&str] = &[
        ".cargo/registry",
        ".cargo/git",
        ".rustup",
        ".npm/_cacache",
        ".cache/pip",
        ".cache/go-build",
        ".m2/repository",
        ".gradle/caches",
    ];
    // Any dot component below the home counts, also behind a symlink (~/dotfiles/.mcp.json).
    let hidden = |p: &Path| {
        home.iter()
            .flat_map(|h| [h.clone(), resolve(h.clone())])
            .any(|h| {
                p.strip_prefix(&h).is_ok_and(|rest| {
                    rest.components()
                        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                        && !CACHES.iter().any(|c| rest.starts_with(c))
                })
            })
    };
    // Below the home outside the caches, hidden entries inside count too (.env, .git; C2).
    let strict = home
        .iter()
        .any(|h| real.starts_with(resolve(h.clone())) || real.starts_with(h))
        && !home.iter().any(|h| {
            CACHES
                .iter()
                .any(|c| real.starts_with(resolve(h.join(c))) || real.starts_with(h.join(c)))
        });
    let hidden = hidden(path) || hidden(&real);
    if hidden
        || guarded.iter().any(|g| g.starts_with(&real))
        || secret
            .iter()
            .any(|s| real.starts_with(s) || s.starts_with(&real))
    {
        return Err(format!(
            "{} would expose the home, the Gladsheim engine, sockets or secrets to the test. Name a narrower path",
            path.display()
        ));
    }
    // A socket anywhere below would hand the test a live service (tmux, an agent, the engine).
    let mut seen = 0usize;
    // The named path itself may be a socket too (R08).
    if std::fs::symlink_metadata(&real).is_ok_and(|m| is_socket(&m.file_type())) {
        return Err(format!(
            "{} is a socket. Name a folder or file",
            path.display()
        ));
    }
    let mut stack = vec![real.clone()];
    while let Some(dir) = stack.pop() {
        if !dir.is_dir() {
            continue;
        }
        // An unreadable folder could hide a secret or a socket: refuse (C2, N11).
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Err(format!(
                "{} cannot be checked completely ({} is not readable). Name a narrower path",
                path.display(),
                dir.display()
            ));
        };
        for entry in entries {
            // An entry that cannot be read cannot be checked (R08).
            let Ok(entry) = entry else {
                return Err(format!(
                    "{} cannot be checked completely. Name a narrower path",
                    path.display()
                ));
            };
            seen += 1;
            if seen > 100_000 {
                return Err(format!(
                    "{} is too large to check for sockets. Name a narrower path",
                    path.display()
                ));
            }
            if strict && entry.file_name().to_string_lossy().starts_with('.') {
                return Err(format!(
                    "{} contains a hidden entry ({}) that may hold credentials. Name a narrower path",
                    path.display(),
                    entry.path().display()
                ));
            }
            let Ok(kind) = entry.file_type() else {
                return Err(format!(
                    "{} cannot be checked completely ({}). Name a narrower path",
                    path.display(),
                    entry.path().display()
                ));
            };
            if is_socket(&kind) {
                return Err(format!(
                    "{} contains a socket ({}). Name a narrower path",
                    path.display(),
                    entry.path().display()
                ));
            }
            if kind.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    Ok(real)
}

#[cfg(unix)]
fn is_socket(kind: &std::fs::FileType) -> bool {
    use std::os::unix::fs::FileTypeExt;
    kind.is_socket()
}
#[cfg(not(unix))]
fn is_socket(_: &std::fs::FileType) -> bool {
    false
}

fn which(program: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join(program))
            .find(|p| p.is_file())
    })
}

pub(crate) fn project_test(
    dir: &Path,
    policy: &serde_json::Value,
    stop: &dyn Fn() -> bool,
) -> Result<(bool, String, String)> {
    let (status, mut summary, log) = run_command(dir, policy, "test", stop, true)?;
    if status == "unavailable" {
        summary = format!("Test could not run. {summary}");
    }
    Ok((status == "passed", summary, log))
}

/// Run the owner's setup command in a fresh checkout, e.g. to install dependencies.
/// It has the rights and time limit of the project test and may only leave files Git
/// ignores, so nothing it creates can reach a commit. Returns None when the checkout is
/// ready, otherwise a record. A failure here says nothing about the project test.
pub fn setup(
    dir: &Path,
    policy: &serde_json::Value,
    stop: &dyn Fn() -> bool,
) -> Result<Option<serde_json::Value>> {
    if policy["setup"].as_array().is_none_or(Vec::is_empty) {
        return Ok(None);
    }
    let status = || {
        raw_git(
            dir,
            &[
                "status",
                "--porcelain",
                "-z",
                "--no-renames",
                "--untracked-files=normal",
            ],
        )
    };
    let (settings, before) = (git_state(dir)?, status()?);
    // Git can list a file as changed from the start, e.g. for its line endings.
    // Its status then stays the same whatever the setup writes.
    let listed = || -> Vec<_> {
        before
            .split_terminator('\0')
            .filter_map(|line| line.get(3..))
            .map(|name| {
                let path = dir.join(name);
                let file = path.symlink_metadata().ok().filter(|m| m.is_file());
                (
                    name,
                    file.map(|m| (m.permissions(), std::fs::read(path).ok())),
                )
            })
            .collect()
    };
    let contents = listed();
    let run = || -> Result<(Option<String>, String)> {
        let (result, summary, output) = run_command(dir, policy, "setup", stop, true)?;
        // Compare first: with changed settings Git itself could run foreign code.
        ensure!(
            git_state(dir)? == settings,
            "Git settings of the checkout changed"
        );
        if result != "passed" {
            let hint = if policy["test_unsandboxed"] == true || stop() {
                ""
            } else {
                " · The sandbox has no network. Allow a local package cache with --test-read"
            };
            return Ok((
                Some(format!("Project setup did not finish: {summary}{hint}")),
                output,
            ));
        }
        let after = status()?;
        let known: Vec<_> = before.split_terminator('\0').collect();
        let mut changed: Vec<_> = after
            .split_terminator('\0')
            .filter(|line| !known.contains(line))
            .map(|line| line.get(3..).unwrap_or(line))
            .collect();
        for (old, new) in contents.iter().zip(listed()) {
            if *old != new && !changed.contains(&old.0) {
                changed.push(old.0);
            }
        }
        if after == before && changed.is_empty() {
            return Ok((None, output));
        }
        let more = if changed.len() > 10 { ", …" } else { "" };
        Ok((
            Some(format!(
                "Project setup changed files that Git does not ignore: {}{more}. Use a command that keeps tracked files, or add generated files to .gitignore",
                changed[..changed.len().min(10)].join(", ")
            )),
            output,
        ))
    };
    let (reason, output) = run().unwrap_or_else(|e| {
        (
            Some(format!("Project setup did not finish: {e:#}")),
            String::new(),
        )
    });
    Ok(reason.map(|reason| {
        serde_json::json!({"tests":reason,"test_output":output,"tests_passed":null,
            "test_status":if stop() { "stopped" } else { "setup failed" }})
    }))
}

/// Return a checkout Gladsheim owns to its commit after an interrupted setup.
pub fn restore(dir: &Path, sha: &str) -> Result<()> {
    for entry in [dir.to_owned(), dir.join(".git")] {
        ensure!(
            entry.symlink_metadata()?.file_type().is_dir(),
            "missing or redirected checkout"
        );
    }
    // Another commit means another checkout or someone's own work. Never clean that.
    ensure!(
        git(dir, &["rev-parse", "HEAD"])? == sha,
        "The checkout is at another commit"
    );
    git(dir, &["reset", "-q", "--hard", sha])?;
    git(dir, &["clean", "-ffdxq"])?;
    Ok(())
}

/// Prepare the checkout, then run the project test in it. The owner can withdraw the
/// permission while the setup runs, so `permitted` is asked before each command.
pub fn assignment_test(
    dir: &Path,
    plan: &serde_json::Value,
    stop: &dyn Fn() -> bool,
    permitted: &dyn Fn() -> Result<()>,
) -> Result<serde_json::Value> {
    let tested = plan["policy"]["test"]
        .as_array()
        .is_some_and(|t| !t.is_empty());
    if tested {
        let refused = |e: anyhow::Error| {
            serde_json::json!({"tests":format!("{e:#}"),"test_output":"","tests_passed":null,
                "test_status":"stopped"})
        };
        if let Err(e) = permitted() {
            return Ok(refused(e));
        }
        if let Some(record) = setup(dir, &plan["policy"], stop)? {
            return Ok(record);
        }
        if let Err(e) = permitted() {
            return Ok(refused(e));
        }
    }
    let follow_up = plan["follow_up"] == true;
    let (status, tests, output) = match run_command(dir, &plan["policy"], "test", stop, follow_up) {
        Err(e) if follow_up => ("unavailable", e.to_string(), String::new()),
        other => other?,
    };
    Ok(
        serde_json::json!({"tests":tests,"test_output":output,"tests_passed":status=="passed","test_status":status}),
    )
}

/// Run the owner's `test` or `setup` argv with a time limit. Returns a summary and the
/// output tail. Both can run model-written code: by default without network, with the
/// home directory hidden and only a minimal environment (bubblewrap on Linux).
fn run_command(
    dir: &Path,
    policy: &serde_json::Value,
    kind: &str,
    stop: &dyn Fn() -> bool,
    check_start: bool,
) -> Result<(&'static str, String, String)> {
    use std::io::Seek;
    let argv: Vec<&str> = policy[kind]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    let Some((program, args)) = argv.split_first() else {
        return Ok((
            "passed",
            "diff-check passed, no project test configured".into(),
            String::new(),
        ));
    };
    let minutes = policy["test_minutes"].as_u64().unwrap_or(15);
    let unsandboxed = policy["test_unsandboxed"] == true;
    let (reader, writer) = std::io::pipe()?;
    let scratch = tempfile::tempdir()?;
    let bwrap = if unsandboxed { None } else { which("bwrap") };
    ensure!(
        unsandboxed || (cfg!(target_os = "linux") && bwrap.is_some()),
        "The project {kind} needs bubblewrap (bwrap) on this host to run without network and home. \
         Install it, or let the owner allow an unsandboxed test (source allow ... --unsandboxed-test)"
    );
    // Bubblewrap reports an exit code only after a successful exec.
    let mut report = (check_start && bwrap.is_some())
        .then(tempfile::tempfile)
        .transpose()?;
    let mut cmd = match &bwrap {
        Some(bwrap) => {
            let home = std::env::var_os("HOME").unwrap_or_else(|| "/nonexistent".into());
            let mut c = if report.is_some() {
                // Pass the report on fd 3 and keep stdin at EOF. No test argument is shell code.
                let mut c = Command::new("/bin/sh");
                c.args(["-c", r#"exec "$@" 3<&0 </dev/null"#, "sh"])
                    .arg(bwrap)
                    .args(["--json-status-fd", "3"]);
                c
            } else {
                Command::new(bwrap)
            };
            c.args([
                "--die-with-parent",
                "--new-session",
                "--unshare-net",
                "--unshare-pid",
                "--unshare-ipc",
            ])
            // System paths only: other host data (e.g. /srv, other homes) stays out (H13).
            .args(SYSTEM.iter().flat_map(|p| ["--ro-bind-try", p, p]))
            .args(["--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp"])
            .arg("--tmpfs")
            .arg(&home)
            // Sockets of system services (docker, D-Bus, nix daemon) stay out of reach.
            .args([
                "--tmpfs",
                "/run",
                "--ro-bind-try",
                "/run/current-system",
                "/run/current-system",
            ]);
            if Path::new("/nix/var/nix/daemon-socket").is_dir() {
                c.args(["--tmpfs", "/nix/var/nix/daemon-socket"]);
            }
            // Private keys below the certificate folders stay out (R08).
            for private in [
                "/etc/ssl/private",
                "/etc/pki/tls/private",
                "/etc/pki/private",
            ] {
                if Path::new(private).is_dir() {
                    c.args(["--tmpfs", private]);
                }
            }
            // Owner-approved read-only paths, e.g. a dependency cache under the hidden home.
            for path in policy["test_read"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.as_str())
            {
                let real = readable(Path::new(path)).map_err(anyhow::Error::msg)?;
                // Bind the resolved source: a symlink swapped after the check changes nothing.
                c.arg("--ro-bind-try").arg(&real).arg(path);
                // Tools look for their cache below HOME, which is /tmp in here.
                if let Ok(rest) = Path::new(path).strip_prefix(&home) {
                    c.arg("--ro-bind-try")
                        .arg(&real)
                        .arg(Path::new("/tmp").join(rest));
                }
            }
            c.arg("--bind")
                .arg(dir)
                .arg(dir)
                // Git metadata is read-only for the test: Gladsheim runs Git there afterwards.
                .arg("--ro-bind")
                .arg(dir.join(".git"))
                .arg(dir.join(".git"))
                .arg("--chdir")
                .arg(dir)
                .arg("--")
                .arg(program)
                .args(args);
            c
        }
        None => {
            let mut c = std::process::Command::new(program);
            c.args(args);
            c
        }
    };
    cmd.current_dir(dir)
        .env_clear()
        .envs(
            ["PATH", "LANG", "LC_ALL", "TZ", "TERM"]
                .iter()
                .filter_map(|k| Some((k, std::env::var_os(k)?))),
        )
        .env(
            "HOME",
            if bwrap.is_some() {
                Path::new("/tmp")
            } else {
                scratch.path()
            },
        )
        .env(
            "TMPDIR",
            if bwrap.is_some() {
                Path::new("/tmp")
            } else {
                scratch.path()
            },
        )
        .stdin(if let Some(report) = &report {
            std::process::Stdio::from(report.try_clone()?)
        } else {
            std::process::Stdio::null()
        })
        .stdout(writer.try_clone()?)
        .stderr(writer);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let stopped = || -> Result<(&'static str, String, String)> {
        let reason =
            format!("Owner stopped the work or its time ran out during the project {kind}");
        ensure!(check_start, "{reason}");
        Ok(("stopped", reason, String::new()))
    };
    if stop() {
        return stopped();
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("Project {kind} {program} cannot start on this host"))?;
    drop(cmd);
    // Drain both streams while the test runs. Never write the original output to a log.
    let (send, tail) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = send.send(crate::secrets::test_tail(reader));
    });
    let group = |child: &mut std::process::Child| {
        // ponytail: kill via the kill binary, no libc dependency for one signal.
        #[cfg(unix)]
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stderr(std::process::Stdio::null())
            .status();
        let _ = child.kill();
        let _ = child.wait();
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(minutes * 60);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Ok(status);
        }
        if stop() {
            group(&mut child);
            return stopped();
        }
        if std::time::Instant::now() > deadline {
            group(&mut child);
            break Err(());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    // Leftover helpers of the test (daemons) end with it.
    #[cfg(unix)]
    let _ = std::process::Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stderr(std::process::Stdio::null())
        .status();
    let (out, mut scan) = tail
        .recv_timeout(std::time::Duration::from_secs(10))
        .with_context(|| format!("Project {kind} output did not close"))??;
    let line = scan.redact("command", &argv.join(" "));
    let mode = if bwrap.is_some() {
        ""
    } else {
        " (unsandboxed)"
    };
    let (outcome, summary) = match status {
        Ok(s) if s.success() => ("passed", format!("passed{mode}: {line}")),
        Ok(s) => {
            if let Some(report) = &mut report {
                report.rewind()?;
                let exited = serde_json::Deserializer::from_reader(report)
                    .into_iter::<serde_json::Value>()
                    .any(|v| v.is_ok_and(|v| v["exit-code"].is_number()));
                if !exited {
                    return Ok((
                        "unavailable",
                        format!("Project {kind} could not start in the sandbox: {line}"),
                        out,
                    ));
                }
            }
            if s.code().is_none() {
                (
                    "stopped",
                    format!("Project {kind} stopped ({s}){mode}: {line}"),
                )
            } else {
                ("failed", format!("failed ({s}){mode}: {line}"))
            }
        }
        Err(()) => (
            "timeout",
            format!("stopped after {minutes} min{mode}: {line}"),
        ),
    };
    let mut summary = summary;
    for (what, count) in [
        ("Possible secrets", scan.count - scan.long),
        ("Long lines", scan.long),
    ] {
        if count > 0 {
            summary += &format!(" · {what} removed ({count})");
        }
    }
    Ok((outcome, summary, out))
}

// Worktrees, links, sockets and the sandbox are exercised with Unix tools and paths.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn owner_settings_come_from_the_named_repository() {
        let cmd = owner_git(Path::new("."));
        assert!(cmd.get_envs().any(|e| e == ("GIT_DIR".as_ref(), None)));
    }

    fn repo() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let g = |args: &[&str]| {
            let mut all = vec![
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ];
            all.extend_from_slice(args);
            git(p, &all).unwrap()
        };
        g(&["init", "-q", "--template="]);
        std::fs::write(p.join(".gitignore"), "build/\n").unwrap();
        std::fs::write(p.join("a.txt"), "one\n").unwrap();
        g(&["add", "-A"]);
        g(&["commit", "-qm", "base"]);
        let head = g(&["rev-parse", "HEAD"]);
        (dir, head)
    }

    fn commit(p: &Path, base: &str, plan: &Value) -> Result<Value> {
        let state = git_state(p)?;
        commit_worktree(p, base, plan, &state, &|| false)
    }

    #[test]
    fn an_empty_placeholder_is_no_git_setting() -> Result<()> {
        let t = tempfile::tempdir()?;
        let info = t.path().join(".git/info");
        std::fs::create_dir_all(&info)?;
        std::fs::write(info.join("exclude"), "*.log")?;
        let before = git_state(t.path())?;
        std::fs::create_dir_all(info.join(".placeholder"))?;
        std::fs::create_dir_all(t.path().join(".git/hooks"))?;
        let alternates = t.path().join(".git/objects/info/alternates");
        std::fs::create_dir_all(alternates.parent().unwrap())?;
        std::fs::write(&alternates, "")?;
        assert_eq!(git_state(t.path())?, before);
        std::fs::write(&alternates, "/other")?;
        assert_ne!(git_state(t.path())?, before);
        std::fs::remove_file(alternates)?;
        std::fs::write(info.join(".placeholder/file"), "")?;
        assert_ne!(git_state(t.path())?, before);
        std::fs::remove_dir_all(info.join(".placeholder"))?;
        std::fs::write(t.path().join(".git/hooks/post-commit"), "true")?;
        assert_ne!(git_state(t.path())?, before);
        Ok(())
    }

    #[test]
    fn all_changed_paths_are_named_without_patches() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        for n in 0..401 {
            std::fs::write(p.join(format!("file-{n:03}")), "new")?;
        }
        let (sha, _) = snapshot(p, true)?;
        assert!(changes(p, &base, &sha, 0)?.contains("file-400"));
        for n in 0..1500 {
            std::fs::write(p.join(format!("{}-{n:04}", "long".repeat(15))), "new")?;
        }
        let (sha, _) = snapshot(p, true)?;
        let names = changes(p, &base, &sha, 0)?;
        assert!(names.len() < 70_000 && names.trim_end().ends_with("more files"));
        Ok(())
    }

    #[test]
    fn the_supplied_patch_keeps_trailing_whitespace() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::write(p.join("a.txt"), "one  \n")?;
        std::fs::write(p.join("b.txt"), "b\n")?;
        let (sha, _) = snapshot(p, true)?;
        let text = changes(p, &base, &sha, 10_000)?;
        assert!(text.contains("-one\n+one  \ndiff --git a/b.txt"), "{text}");
        assert!(text.ends_with("+b\n") && !text.ends_with("\n\n"));
        Ok(())
    }

    #[test]
    fn the_record_counts_ignored_files_it_does_not_name() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::write(p.join(".gitignore"), "*.o\n")?;
        let base = commit(
            p,
            &base,
            &json!({"base":base,"policy":{"files":[".gitignore"]}}),
        )?["revision"]
            .as_str()
            .unwrap()
            .to_owned();
        for n in 0..70 {
            std::fs::write(p.join(format!("{n}.o")), "x")?;
        }
        // A folder with only ignored files is one entry.
        std::fs::create_dir(p.join("zz"))?;
        for n in 0..9 {
            std::fs::write(p.join(format!("zz/{n}.o")), "x")?;
        }
        std::fs::write(p.join("a.txt"), "two\n")?;
        let writer = commit(p, &base, &json!({"base":base}))?;
        let dropped = writer["dropped_ignored"].as_array().unwrap();
        assert_eq!(dropped.len(), 51);
        assert_eq!(dropped[50], "and 21 more");
        Ok(())
    }

    #[test]
    fn deleting_a_link_needs_the_owner() -> Result<()> {
        let (dir, _) = repo();
        let p = dir.path();
        std::os::unix::fs::symlink("a.txt", p.join("current"))?;
        let (base, _) = snapshot(p, true)?;
        git(p, &["checkout", "-q", "--force", "--detach", &base])?;
        std::fs::remove_file(p.join("current"))?;
        let err = commit(p, &base, &json!({"base":base})).unwrap_err();
        assert!(err.to_string().contains("current: links"), "{err}");
        Ok(())
    }

    #[test]
    fn ignored_writer_repository_is_removed() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        git(p, &["init", "-q", "--template=", "build/tmp/repo"])?;
        std::fs::write(p.join("a.txt"), "new\n")?;
        let writer = commit(p, &base, &json!({"base":base}))?;
        assert!(!p.join("build").exists());
        assert_eq!(writer["dropped_ignored"], json!(["build/"]));
        Ok(())
    }

    #[test]
    fn default_text_scope_refuses_binary_changes() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        let plan = json!({"base":base,"scope":"ordinary project text files only"});
        for file in ["image", "a.txt"] {
            std::fs::write(p.join(file), [0, 1])?;
            assert!(
                commit(p, &base, &plan)
                    .unwrap_err()
                    .to_string()
                    .contains(file)
            );
            assert_eq!(git(p, &["rev-parse", "HEAD"])?, base);
        }
        let writer = commit(
            p,
            &base,
            &json!({"base":base,"scope":"Include binary fixtures"}),
        )?;
        let sha = writer["revision"].as_str().unwrap();
        std::fs::remove_file(p.join("image"))?;
        assert!(
            commit(p, sha, &json!({"base":sha,"scope":plan["scope"]}))
                .unwrap_err()
                .to_string()
                .contains("image")
        );
        Ok(())
    }

    #[test]
    fn repository_non_utf8_diff_preserves_blobs() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::write(p.join("a.txt"), b"caf\xe9\n")?;
        std::fs::write(p.join("b.bin"), b"\0\xff")?;
        let plan = json!({"base":base,"policy":{"test":[],"files":["a.txt","b.bin"]}});
        let writer = commit(p, &base, &plan)?;
        let diff = writer["diff"].as_str().unwrap();
        assert!(diff.contains("non-UTF-8") && diff.contains("Binary files"));
        let sha = writer["revision"].as_str().unwrap();
        assert!(changes(p, &base, sha, 10000)?.contains("non-UTF-8"));
        let files = &reviewed_diff(p, &base, sha)?["files"];
        assert_eq!(files[0]["non_utf8"], true);
        assert_eq!(files[1]["added"], Value::Null);
        for name in ["a.txt", "b.bin"] {
            assert_eq!(
                git(p, &["rev-parse", &format!("{sha}:{name}")])?,
                git(p, &["hash-object", "--no-filters", name])?
            );
        }
        Ok(())
    }

    #[test]
    fn repository_whitespace_and_headings_are_allowed() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        let plan = json!({"base":base,"policy":{"test":[],"files":["a.txt","doc.rst"]}});
        std::fs::write(p.join("doc.rst"), "Heading\n=======\n")?;
        std::fs::write(p.join("a.txt"), "one  \r\ntwo\r\n")?;
        let writer = commit(p, &base, &plan)?;
        let sha = writer["revision"].as_str().unwrap();
        std::fs::write(p.join("a.txt"), "Title\n=======\nx  \ny\n")?;
        commit(p, sha, &plan)?;
        Ok(())
    }

    #[test]
    fn repository_conflict_still_blocks_changes() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        let plan = json!({"base":base,"policy":{"test":[],"files":["a.txt"]}});
        let text = "<<<<<<< HEAD\none\n=======\ntwo\n>>>>>>> topic\n";
        std::fs::write(p.join("a.txt"), text)?;
        assert!(commit(p, &base, &plan).is_err());
        git(p, &["restore", "a.txt"])?;
        std::fs::write(p.join("a.txt"), text.replace('\n', "\r\n"))?;
        let error = commit(p, &base, &plan).unwrap_err();
        assert!(error.to_string().contains("Unresolved conflict markers"));
        assert_eq!(resolve_commit(p, "HEAD")?, base);
        Ok(())
    }

    #[test]
    fn repository_line_endings_do_not_change_scope() -> Result<()> {
        let (dir, _) = repo();
        let p = dir.path();
        for name in ["auto.txt", "forced.txt"] {
            std::fs::write(p.join(name), "one\r\ntwo\r\n")?;
            git(p, &["add", name])?;
        }
        std::fs::write(
            p.join(".gitattributes"),
            "*.txt text=auto\nforced.txt text eol=lf\n",
        )?;
        git(p, &["add", ".gitattributes"])?;
        git(
            p,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "attributes",
            ],
        )?;
        let (base, copies) = prepare(p, "HEAD", None, 1)?;
        let copy = copies[0].path();
        std::fs::write(copy.join("a.txt"), "edited\n")?;
        let plan = json!({"base":base,"policy":{"test":[],"files":["a.txt"]}});
        let writer = commit(copy, &base, &plan)?;
        let sha = writer["revision"].as_str().unwrap();
        assert_eq!(git(copy, &["diff", "--name-only", &base, sha])?, "a.txt");
        std::fs::write(copy.join("forced.txt"), "other\r\ntwo\r\n")?;
        assert!(
            verify(copy, sha)
                .unwrap_err()
                .to_string()
                .contains("forced.txt")
        );
        assert!(
            commit(copy, sha, &plan)
                .unwrap_err()
                .to_string()
                .contains("outside")
        );
        Ok(())
    }

    #[test]
    fn only_the_pinned_history_reaches_the_copy() -> Result<()> {
        for format in ["sha1", "sha256"] {
            let dir = tempfile::tempdir()?;
            let p = dir.path();
            git(
                p,
                &["init", "--quiet", &format!("--object-format={format}")],
            )?;
            let commit = |text: &str| -> Result<String> {
                std::fs::write(p.join("file"), text)?;
                git(p, &["add", "file"])?;
                git(
                    p,
                    &[
                        "-c",
                        "user.name=Sample",
                        "-c",
                        "user.email=test@example.invalid",
                        "commit",
                        "-qm",
                        text,
                    ],
                )?;
                resolve_commit(p, "HEAD")
            };
            let ancestor = commit("first")?;
            let pinned = commit("selected")?;
            let private = commit("private")?;
            let (_, copies) = prepare(p, &pinned, None, 1)?;
            let copy = copies[0].path();
            assert_eq!(resolve_commit(copy, "HEAD^")?, ancestor);
            assert!(git(copy, &["for-each-ref"])?.is_empty());
            assert!(git(copy, &["cat-file", "-e", &private]).is_err());
        }
        Ok(())
    }

    #[test]
    fn a_shallow_source_is_enough() -> Result<()> {
        let (dir, _) = repo();
        let p = dir.path();
        std::fs::write(p.join("a.txt"), "next\n")?;
        git(p, &["add", "a.txt"])?;
        git(
            p,
            &[
                "-c",
                "user.name=Sample",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qm",
                "next",
            ],
        )?;
        let head = resolve_commit(p, "HEAD")?;
        std::fs::write(p.join(".git/shallow"), format!("{head}\n"))?;
        let (_, copies) = prepare(p, &head, None, 2)?;
        for copy in &copies {
            assert_eq!(git(copy.path(), &["rev-list", "HEAD"])?, head);
            git(copy.path(), &["fsck", "--strict"])?;
        }
        Ok(())
    }

    #[test]
    fn corrections_include_the_first_change() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        let plan = json!({"base":base,"policy":{"test":[]}});
        std::fs::write(p.join("a.txt"), "first\n")?;
        let first = commit(p, &base, &plan)?;
        std::fs::write(p.join("b.txt"), "second\n")?;
        let second = commit(p, first["revision"].as_str().unwrap(), &plan)?;
        let diff = second["diff"].as_str().unwrap();
        assert!(diff.contains("+first") && diff.contains("+second"));
        let shown = reviewed_diff(p, &base, second["revision"].as_str().unwrap())?;
        assert_eq!(shown["text"], diff);
        assert_eq!(
            shown["files"],
            json!([
                {"path":"a.txt","added":1,"removed":1},
                {"path":"b.txt","added":1,"removed":0}
            ])
        );
        Ok(())
    }

    #[test]
    fn reviewed_diff_counts_lines_beyond_the_saved_excerpt() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::write(p.join("a.txt"), "ä\n".repeat(50000))?;
        std::fs::write(p.join("binary"), [0, 1])?;
        let writer = commit(p, &base, &json!({"base":base,"policy":{"test":[]}}))?;
        assert!(writer["diff"].as_str().unwrap().contains("[diff truncated"));
        let shown = reviewed_diff(p, &base, writer["revision"].as_str().unwrap())?;
        assert_eq!(shown["files"][0]["added"], 50000);
        assert!(shown["files"][1]["added"].is_null());
        assert_eq!(shown["text"].as_str().unwrap().matches("+ä").count(), 50000);
        assert!(shown["lines"].as_u64().unwrap() > 50000);
        Ok(())
    }

    #[test]
    fn failed_test_masks_both_streams() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let body = "kL2s".repeat(5);
        let print = format!("printf '%s%s\\n' gl pat-{body}");
        let policy = serde_json::json!({"test_unsandboxed":true,
            "test":["sh","-c",format!("{print}; {print} >&2; exit 1")]});
        let (passed, summary, output) = project_test(dir.path(), &policy, &|| false)?;
        assert!(!passed);
        assert!(summary.contains("Possible secrets removed (2)"));
        assert_eq!(output, "[removed]\n[removed]\n");
        Ok(())
    }

    #[test]
    fn a_long_line_is_no_secret() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let policy = serde_json::json!({"test_unsandboxed":true,
            "test":["sh","-c","printf '%70000s\\nlast\\n' x"]});
        let (passed, summary, output) = project_test(dir.path(), &policy, &|| false)?;
        assert!(passed && !summary.contains("secrets"), "{summary}");
        assert!(summary.ends_with("Long lines removed (1)"), "{summary}");
        assert_eq!(output, "[removed]\nlast\n");
        Ok(())
    }

    #[test]
    fn a_review_test_that_never_started_did_not_fail() -> Result<()> {
        if which("bwrap").is_none() {
            return Ok(());
        }
        let (dir, _) = repo();
        let run = |command: &str| project_test(dir.path(), &json!({"test":[command]}), &|| false);
        let (passed, summary, _) = run("missing-test-program")?;
        assert!(!passed);
        assert!(summary.starts_with("Test could not run."), "{summary}");
        assert!(run("false")?.1.starts_with("failed"));
        Ok(())
    }

    #[test]
    fn preview_reads_only_included_edits_and_supplied_diff() -> Result<()> {
        let (dir, head) = repo();
        let p = dir.path();
        let token = ["gh", "p_", &"kX3y".repeat(9)].concat();
        std::fs::write(p.join("binary"), format!("\0{token}"))?;
        std::fs::write(
            p.join("a.txt"),
            [b"\xff\n".as_slice(), token.as_bytes()].concat(),
        )?;
        std::fs::write(p.join("huge"), format!("{}\n{token}\n", "ü".repeat(90000)))?;
        std::fs::write(p.join(".gitignore"), "ignored\n")?;
        std::fs::write(p.join("ignored"), &token)?;
        let mut scan = Scan::default();
        let (sha, _) = preview_edits(p, &mut scan, None, 100_000)?;
        assert_eq!(scan.count, 2);
        assert!(scan.notice().contains("a.txt:2 GitHub"));
        assert!(!scan.notice().contains(&token));
        assert_eq!(snapshot(p, true)?.0, sha);
        let mut scan = Scan::default();
        scan.review(p, &head, &sha)?;
        assert_eq!(scan.count, 1);
        assert!(scan.notice().contains("a.txt:2 GitHub"));
        assert!(scan.review(p, &sha, &sha).is_err());
        git(p, &["clean", "-fdxq"])?;
        git(p, &["checkout", "-q", "--", "."])?;
        let before = std::fs::read(p.join("a.txt"))?;
        std::fs::write(p.join("a.txt"), "committed\n")?;
        let user = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let commit = ["-c", "commit.gpgsign=false", "commit", "-qam", "change"];
        git(p, &[&user[..], &commit].concat())?;
        std::fs::write(p.join("a.txt"), before)?;
        let error = preview_edits(p, &mut Scan::default(), Some(&head), 100_000).unwrap_err();
        assert!(error.to_string().starts_with("Nothing changed since"));
        Ok(())
    }

    #[test]
    fn a_snapshot_leaves_the_checkout_alone() {
        let (dir, head) = repo();
        let p = dir.path();
        assert_eq!(snapshot(p, false).unwrap(), (head.clone(), vec![]));
        std::fs::write(p.join("a.txt"), "staged\n").unwrap();
        git(p, &["add", "a.txt"]).unwrap();
        std::fs::write(p.join("a.txt"), "newer\n").unwrap();
        std::fs::write(p.join("ü new.txt"), "new\n").unwrap();
        std::fs::write(p.join("private"), "x").unwrap();
        std::fs::create_dir(p.join("build")).unwrap();
        std::fs::write(p.join("build/out"), "x").unwrap();
        let outside = tempfile::tempdir().unwrap();
        let list = outside.path().join("ignore");
        std::fs::write(&list, "private\n").unwrap();
        let list = list.to_str().unwrap();
        git(p, &["config", "core.excludesFile", list]).unwrap();
        let status = || git(p, &["status", "--porcelain"]).unwrap();
        let before = (status(), git(p, &["show-ref"]).unwrap());
        let (sha, files) = snapshot(p, false).unwrap();
        assert!(
            git(p, &["cat-file", "-e", &sha]).is_err(),
            "a preview stores nothing"
        );
        assert_eq!(
            snapshot(p, true).unwrap().0,
            sha,
            "equal content, equal commit"
        );
        assert_eq!((status(), git(p, &["show-ref"]).unwrap()), before);
        assert_eq!(files, ["M  a.txt", "A  ü new.txt"]);
        assert_eq!(
            git(p, &["rev-parse", &format!("{sha}^")]).unwrap(),
            head,
            "history goes along"
        );
        // A reviewer's copy gets it although no branch holds it.
        let root = tempfile::tempdir().unwrap();
        let (got, copies) = prepare(p, &sha, Some(root.path()), 1).unwrap();
        assert_eq!(got, sha);
        let copy = copies[0].path();
        assert_eq!(
            std::fs::read_to_string(copy.join("a.txt")).unwrap(),
            "newer\n"
        );
        assert!(copy.join("ü new.txt").exists());
        assert!(!copy.join("private").exists() && !copy.join("build").exists());
        // Staged content the owner cannot see in the checkout never goes along.
        git(p, &["update-index", "--assume-unchanged", "a.txt"]).unwrap();
        let why = snapshot(p, false).unwrap_err().to_string();
        assert!(why.contains("a.txt is marked"), "{why}");
        git(p, &["update-index", "--no-assume-unchanged", "a.txt"]).unwrap();
        // Size counts for staged files too.
        let big = std::fs::File::create(p.join("big")).unwrap();
        big.set_len(65 * 1024 * 1024).unwrap();
        for staged in [false, true] {
            if staged {
                git(p, &["add", "big"]).unwrap();
            }
            let why = snapshot(p, false).unwrap_err().to_string();
            assert!(why.contains("64 MiB"), "{why}");
        }
        git(p, &["rm", "-q", "-f", "big"]).unwrap();
        // A repository inside cannot be copied. Say so before a code is spent.
        std::fs::create_dir(p.join("inner")).unwrap();
        let inner = p.join("inner");
        git(&inner, &["init", "-q", "--template="]).unwrap();
        std::fs::write(inner.join("x"), "x").unwrap();
        git(&inner, &["add", "x"]).unwrap();
        let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let commit = [&who[..], &["commit", "-qm", "x", "--no-gpg-sign"]].concat();
        git(&inner, &commit).unwrap();
        let why = snapshot(p, false).unwrap_err().to_string();
        assert!(why.contains("inner"), "{why}");
    }

    #[test]
    fn file_reviews_compare_both_names_with_the_approved_base() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        let plan = json!({"base":base,"reviewer":"main","policy":{"review_files":["a.txt=old","src=new","src2=other"]}});
        std::fs::create_dir(p.join("src"))?;
        std::fs::rename(p.join("a.txt"), p.join("src/b"))?;
        let first = commit(p, &base, &plan)?;
        let profiles = |record: &Value| {
            record["reviewers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["profile"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(profiles(&first), ["main", "old", "new"]);
        std::fs::write(p.join("change"), "more")?;
        let second = commit(p, first["revision"].as_str().unwrap(), &plan)?;
        assert_eq!(profiles(&second), profiles(&first));
        std::fs::remove_file(p.join("src/b"))?;
        let last = commit(p, second["revision"].as_str().unwrap(), &plan)?;
        assert_eq!(profiles(&last), ["main", "old"]);
        // A handover also counts what the session had changed before its snapshot.
        let mut handed = plan.clone();
        handed["review_base"] = json!(base);
        handed["base"] = second["revision"].clone();
        let found = required_reviews(p, &handed, last["revision"].as_str().unwrap())?;
        assert_eq!(json!(found), last["reviewers"]);
        Ok(())
    }

    #[test]
    fn changed_tests_use_both_ends_and_only_new_skip_markers() -> Result<()> {
        for name in [
            "test/a",
            "lib/tests/b",
            "spec/a",
            "lib/__tests__/a",
            "test_unit.py",
            "lib/name_test.go",
            "foo.test.ts",
            "bar.spec.js",
        ] {
            assert!(test_file(name), "{name}");
        }
        assert!(!test_file("contest/specimen/latest.rs"));
        let (dir, head) = repo();
        let p = dir.path();
        git(p, &["checkout", "--detach"])?;
        std::fs::create_dir(p.join("tests"))?;
        std::fs::write(p.join("tests/z"), "old\n")?;
        std::fs::write(p.join("tests/y"), "@skip\none\ntwo\n")?;
        let seed = commit(p, &head, &json!({"base":head}))?;
        let base = seed["revision"].as_str().unwrap();
        std::fs::rename(p.join("tests/z"), p.join("outside"))?;
        std::fs::write(p.join("tests/y"), "@skip\nthree\n")?;
        for (i, marker) in ["#[ignore]", "@skip", ".skip(", "xit(", "t.Skip("]
            .iter()
            .enumerate()
        {
            std::fs::write(p.join(format!("test_{i}")), format!("{marker}\n"))?;
        }
        std::fs::write(p.join("a.txt"), "long\n".repeat(30000))?;
        let result = commit(p, base, &json!({"base":base}))?;
        let tests = result["changed_tests"].as_array().unwrap();
        assert_eq!(tests.len(), 7);
        assert_eq!(tests[0]["status"], "deleted");
        assert_eq!(
            tests[1],
            json!({"path":"tests/y","status":"changed","added":1,"removed":2,"skip":false})
        );
        assert!(
            tests[2..]
                .iter()
                .all(|t| t["skip"] == true && t["status"] == "added")
        );
        Ok(())
    }

    #[test]
    fn rust_tests_are_skipped_by_an_attribute_only() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::create_dir(p.join("tests"))?;
        let cases = [
            ("a.rs", "let rest = rows.iter().skip(1);", false),
            ("b.rs", "#[ignore]", true),
            ("c.rs", "#[ignore = \"temporarily flaky\"]", true),
            ("d.rs", "#[ ignore=\"slow\" ]", true),
            ("e.rs", "let ignored = [ignore];", false),
            ("f.js", "it.skip('later', () => {})", true),
            ("g.rs", "// #[ignore] is gone", false),
            ("h.rs", "let text = \"#[ignore]\";", false),
            ("i.rs", "#[test] // was #[ignore]", false),
            (
                "i1.rs",
                "mod tests { #[test] #[ignore] fn slow() {} }",
                true,
            ),
            ("i2.rs", "check(\"a \\\"#[ignore]\\\" b\");", false),
            (
                "j.rs",
                "#[test] #[ignore = \"see https://example.org\"]",
                true,
            ),
        ];
        for (name, line, _) in cases {
            std::fs::write(p.join("tests").join(name), format!("{line}\n"))?;
        }
        let result = commit(p, &base, &json!({"base":base}))?;
        let tests = result["changed_tests"].as_array().unwrap();
        for (test, (name, line, skip)) in tests.iter().zip(cases) {
            assert_eq!(test["path"], format!("tests/{name}"));
            assert_eq!(test["skip"], skip, "{line}");
        }
        assert_eq!(tests.len(), cases.len());
        Ok(())
    }

    #[test]
    fn a_correction_must_leave_a_change_to_the_approved_base() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        let plan = json!({"base":base});
        std::fs::write(p.join("a.txt"), "two\n")?;
        let first = commit(p, &base, &plan)?;
        let first = first["revision"].as_str().unwrap();
        std::fs::write(p.join("a.txt"), "one\n")?;
        let error = commit(p, first, &plan).unwrap_err().to_string();
        assert!(error.contains("undid"), "{error}");
        // The files stay for inspection and nothing is committed.
        assert_eq!(git(p, &["rev-parse", "HEAD"])?, first);
        assert!(git(p, &["diff", "--cached", "--name-only"])?.is_empty());
        // After a handover the whole change counts, not only the writer's part.
        let handed = json!({"base":first,"review_base":base});
        let error = commit(p, first, &handed).unwrap_err().to_string();
        assert!(error.contains("undid"), "{error}");
        std::fs::write(p.join("a.txt"), "three\n")?;
        commit(p, first, &handed)?;
        Ok(())
    }

    #[test]
    fn a_handover_counts_the_edits_the_session_made() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::write(p.join("a.txt"), "two\n")?;
        let (session, _) = snapshot(p, true)?;
        git(p, &["reset", "-q", "--hard", &session])?;
        let plan = json!({"base":session,"review_base":base});
        let finish = |before: &str| {
            let state = git_state(p)?;
            let go = || Ok(());
            writer_result(p, &session, &plan, &state, &|| false, &go, None, before)
        };
        // The writer finds nothing left to do.
        let ready = finish(&base)?;
        assert_eq!(ready["revision"], session);
        assert!(ready["diff"].as_str().unwrap().contains("+two"));
        // A correction has to change something before the test runs again.
        assert!(finish(&session).is_err());

        let block = "<<<<<<< ours\none\n=======\ntwo\n>>>>>>> theirs\n";
        std::fs::write(p.join("a.txt"), block)?;
        let (session, _) = snapshot(p, true)?;
        git(p, &["reset", "-q", "--hard", &session])?;
        std::fs::write(p.join("b.txt"), "done\n")?;
        let plan = json!({"base":session,"review_base":base});
        let error = commit(p, &session, &plan).unwrap_err().to_string();
        assert!(error.contains("conflict markers"), "{error}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn red_green_runs_only_changed_tests_on_the_base() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        git(p, &["checkout", "--detach"])?;
        std::fs::write(p.join("a.txt"), "two\n")?;
        std::fs::write(p.join("test_a"), "two\n")?;
        let mut plan = json!({"base":base,"follow_up":true,"red_green":true,
            "policy":{"test_unsandboxed":true,"test":["sh","-c","cat a.txt test_a && cmp a.txt test_a"]}});
        let mut writer = commit(p, &base, &plan)?;
        assert_eq!(writer["tests_passed"], true);
        red_green(p, &plan, &mut writer, &|| false, &|| Ok(()))?;
        assert_eq!(writer["red_green"], "proven", "{writer}");
        assert!(
            writer["red_green_output"]
                .as_str()
                .unwrap()
                .contains("one\ntwo")
        );
        verify(p, writer["revision"].as_str().unwrap())?;
        plan["policy"]["test"] = json!(["sh", "-c", "test -f test_a"]);
        red_green(p, &plan, &mut writer, &|| false, &|| Ok(()))?;
        assert_eq!(writer["red_green"], "not proven");
        red_green(p, &plan, &mut writer, &|| false, &|| {
            bail!("permission changed")
        })?;
        assert_eq!(writer["red_green"], "could not run");
        assert_eq!(writer["red_green_test"], "permission changed");
        plan["policy"]["test"] = json!(["absent-project-test"]);
        red_green(p, &plan, &mut writer, &|| false, &|| Ok(()))?;
        assert_eq!(writer["red_green"], "could not run");
        // A test that rewrites tracked files proves nothing.
        for change in [
            "echo new > a.txt",
            "echo new > test_a",
            "echo new > test_a; git add test_a",
        ] {
            plan["policy"]["test"] = json!(["sh", "-c", format!("{change}; exit 1")]);
            red_green(p, &plan, &mut writer, &|| false, &|| Ok(()))?;
            assert_eq!(writer["red_green"], "could not run", "{change}");
        }
        Ok(())
    }

    #[test]
    fn writer_changes_are_committed_and_tested() {
        if which("bwrap").is_none() {
            return; // the project test in here runs sandboxed; the refusal is covered below
        }
        let (dir, base) = repo();
        let p = dir.path();
        git(p, &["checkout", "-q", "--detach"]).unwrap(); // engine clones sit on a detached HEAD
        let plan = |test: Value| json!({"base":base,"policy":{"test":test,"test_minutes":1}});
        std::fs::write(p.join("a.txt"), "two\n").unwrap();
        std::fs::create_dir(p.join("src")).unwrap();
        std::fs::write(p.join("src/new.txt"), "new\n").unwrap();
        // Ignored output the writer left behind is not part of the change.
        std::fs::create_dir(p.join("build")).unwrap();
        std::fs::write(p.join("build/old"), "x").unwrap();
        // The project test sees the change and leaves build output behind.
        let ok = plan(json!([
            "sh",
            "-c",
            "grep -q two a.txt && mkdir -p build && echo artefact > build/x && echo fine"
        ]));
        let r = commit(p, &base, &ok).unwrap();
        assert!(
            r["tests"].as_str().unwrap().starts_with("passed: sh -c"),
            "{}",
            r["tests"]
        );
        assert!(r["test_output"].as_str().unwrap().contains("fine"));
        assert!(r["diff"].as_str().unwrap().contains("+new"));
        assert!(!p.join("build").exists(), "build output removed");
        let first = r["revision"].as_str().unwrap().to_owned();
        verify(p, &first).unwrap();

        assert_eq!(r["tests_passed"], true);
        // Keep the failed test and its output for the owner.
        std::fs::write(p.join("a.txt"), "three\n").unwrap();
        let r = commit(p, &first, &plan(json!(["sh", "-c", "echo broken; exit 3"]))).unwrap();
        assert!(
            r["tests"].as_str().unwrap().starts_with("failed"),
            "{}",
            r["tests"]
        );
        assert_eq!(r["tests_passed"], false);
        let second = r["revision"].as_str().unwrap().to_owned();

        // Dot paths (also quoted by Git), instruction files, links and a moved HEAD stop before any commit.
        let refused = |path: &str, needle: &str| {
            let full = p.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(&full, "x\n").unwrap();
            let e = commit(p, &second, &ok).unwrap_err().to_string();
            assert!(e.contains(needle), "{path}: {e}");
            assert!(
                git(p, &["diff", "--cached", "--name-only"])
                    .unwrap()
                    .is_empty(),
                "nothing staged"
            );
            std::fs::remove_file(&full).unwrap();
        };
        refused(".gitignore.new", "outside the permitted");
        refused(".github/workflows/ä.yml", "outside the permitted");
        refused("docs/CLAUDE.md", "outside the permitted");
        refused("AGENTS.md", "outside the permitted");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/passwd", p.join("link")).unwrap();
            assert!(
                commit(p, &second, &ok)
                    .unwrap_err()
                    .to_string()
                    .contains("links")
            );
            std::fs::remove_file(p.join("link")).unwrap();
        }
        assert!(
            commit(p, &first, &ok)
                .unwrap_err()
                .to_string()
                .contains("moved HEAD")
        );
        assert!(
            commit(p, &second, &ok)
                .unwrap_err()
                .to_string()
                .contains("no tracked difference")
        );
        // A listed file set is a hard limit.
        std::fs::write(p.join("b.txt"), "b\n").unwrap();
        let listed = json!({"base":base,"policy":{"files":["a.txt"],"test":[]}});
        assert!(commit(p, &second, &listed).is_err());
        // Git settings changed while the writer worked: never commit with them.
        let state = git_state(p).unwrap();
        std::fs::create_dir_all(p.join(".git/info")).unwrap();
        std::fs::write(p.join(".git/info/attributes"), "* filter=x\n").unwrap();
        let e = commit_worktree(p, &second, &ok, &state, &|| false).unwrap_err();
        assert!(e.to_string().contains("Git settings"), "{e}");
    }

    #[test]
    fn test_runs_without_network_and_home() {
        if which("bwrap").is_none() {
            return; // ponytail: hosts without bubblewrap refuse sandboxed tests, covered below
        }
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::write(p.join("a.txt"), "two\n").unwrap();
        let cache = tempfile::tempdir().unwrap();
        std::fs::write(cache.path().join("dep"), "cached").unwrap();
        let home = std::env::var("HOME").unwrap();
        let probe = format!(
            "test ! -e {home}/.ssh -a ! -e {home}/.gitconfig && ! (exec 3<>/dev/tcp/1.1.1.1/53) 2>/dev/null \
             && test -z \"$SSH_AUTH_SOCK\" && ! (echo '[core]' >> .git/config) 2>/dev/null \
             && test -z \"$(ls -A /run | grep -v current-system)\" && ! test -e /var/lib && ! test -e /srv && ! test -e /etc/fstab && ! test -e /opt \
             && grep -q cached {}/dep && echo isolated",
            cache.path().display()
        );
        let plan = json!({"base":base,"policy":{"test":["bash","-c",probe],"test_minutes":1,"test_read":[cache.path()]}});
        let r = commit(p, &base, &plan).unwrap();
        assert!(
            r["tests"].as_str().unwrap().starts_with("passed:"),
            "{} {}",
            r["tests"],
            r["test_output"]
        );
    }

    #[test]
    fn a_permitted_cache_is_found_in_the_home_of_the_test() -> Result<()> {
        if which("bwrap").is_none() {
            return Ok(());
        }
        let (dir, _) = repo();
        let home = std::env::var("HOME")?;
        let cache = tempfile::Builder::new()
            .prefix("gladsheim-cache-")
            .tempdir_in(&home)?;
        std::fs::write(cache.path().join("dep"), "cached")?;
        let name = cache.path().file_name().unwrap().to_str().unwrap();
        let probe = format!(
            "grep -q cached ~/{name}/dep && grep -q cached {home}/{name}/dep \
             && ! (echo x > ~/{name}/dep) 2>/dev/null && ! test -e {home}/.ssh && touch ~/new"
        );
        let policy = json!({"test":["sh","-c",probe],"test_minutes":1,"test_read":[cache.path()]});
        let (passed, summary, output) = project_test(dir.path(), &policy, &|| false)?;
        assert!(passed, "{summary} {output}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn setup_runs_before_the_test_and_stays_out_of_the_commit() -> Result<()> {
        let (dir, base) = repo();
        let p = dir.path();
        git(p, &["checkout", "-q", "--detach"])?;
        std::fs::write(p.join("a.txt"), "two\n")?;
        // The setup fails on a second run in the same checkout.
        let mut plan = json!({"base":base,"follow_up":true,"policy":{"test_unsandboxed":true,
            "setup":["sh","-c","mkdir build && echo dep > build/dep"],
            "test":["cat","build/dep"]}});
        let first = commit(p, &base, &plan)?;
        assert_eq!(first["test_status"], "passed", "{first}");
        assert_eq!(first["test_output"], "dep\n");
        assert!(!first["diff"].as_str().unwrap().contains("build"));
        verify(p, first["revision"].as_str().unwrap())?;

        // A broken setup is no failed test. The test never starts.
        let fails = |plan: &mut Value, setup: Value, text: &str, prior: &Value| -> Result<Value> {
            plan["policy"]["setup"] = setup;
            plan["policy"]["test"] = json!(["touch", "build-ran"]);
            std::fs::write(p.join("a.txt"), text)?;
            let record = commit(p, prior["revision"].as_str().unwrap(), plan)?;
            assert_eq!(record["test_status"], "setup failed", "{record}");
            assert!(record["tests_passed"].is_null());
            assert!(!p.join("build-ran").exists());
            Ok(record)
        };
        let broken = fails(
            &mut plan,
            json!(["sh", "-c", "echo no registry; exit 7"]),
            "three\n",
            &first,
        )?;
        let reason = broken["tests"].as_str().unwrap();
        assert!(reason.starts_with("Project setup did not finish: failed (exit status: 7)"));
        assert_eq!(broken["test_output"], "no registry\n");
        assert!(!crate::work::tested(&plan, &broken, &broken["revision"]));
        let mut plan_rg = plan.clone();
        plan_rg["red_green"] = json!(true);
        let mut writer = json!({"revision":broken["revision"],"changed_tests":[{"path":"a.txt"}]});
        red_green(p, &plan_rg, &mut writer, &|| false, &|| Ok(()))?;
        assert_eq!(writer["red_green"], "could not run");
        let missing = fails(&mut plan, json!(["absent-setup"]), "four\n", &broken)?;
        assert!(missing["tests"].as_str().unwrap().contains("absent-setup"));
        // A rewritten tracked file is named and never enters the candidate.
        let rewrite = json!(["sh", "-c", "echo locked >> a.txt"]);
        let changed = fails(&mut plan, rewrite, "five\n", &missing)?;
        assert!(changed["tests"].as_str().unwrap().contains("a.txt"));
        assert!(!changed["diff"].as_str().unwrap().contains("locked"));
        verify(p, changed["revision"].as_str().unwrap())?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn setup_may_only_create_ignored_files() -> Result<()> {
        for (command, named) in [
            ("echo changed > a.txt", "a.txt"),
            ("rm a.txt", "a.txt"),
            (
                "mkdir node_modules && touch node_modules/x",
                "node_modules/",
            ),
        ] {
            let (dir, _) = repo();
            let plan = json!({"follow_up":true,"policy":{"test_unsandboxed":true,
                "setup":["sh","-c",command],"test":["true"]}});
            let record = assignment_test(dir.path(), &plan, &|| false, &|| Ok(()))?;
            assert_eq!(record["test_status"], "setup failed", "{command}");
            let reason = record["tests"].as_str().unwrap();
            assert!(
                reason.starts_with("Project setup changed files") && reason.contains(named),
                "{reason}"
            );
        }
        let (dir, _) = repo();
        let plan = json!({"follow_up":true,"policy":{"test_unsandboxed":true,
            "setup":["git","config","core.pager","x"],"test":["true"]}});
        let record = assignment_test(dir.path(), &plan, &|| false, &|| Ok(()))?;
        assert!(record["tests"].as_str().unwrap().contains("Git settings"));
        // Without a project test only the writer needs the setup.
        let (dir, _) = repo();
        let plan = json!({"follow_up":true,"policy":{"setup":["false"],"test":[]}});
        let record = assignment_test(dir.path(), &plan, &|| false, &|| Ok(()))?;
        assert_eq!(record["test_status"], "passed", "{record}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_permission_withdrawn_during_the_setup_stops_the_test() -> Result<()> {
        let (dir, _) = repo();
        let mark = tempfile::tempdir()?;
        let ran = |name: &str| mark.path().join(name);
        let plan = json!({"follow_up":true,"policy":{"test_unsandboxed":true,
            "setup":["touch",ran("setup")],"test":["touch",ran("test")]}});
        let record = assignment_test(dir.path(), &plan, &|| false, &|| {
            ensure!(!ran("setup").exists(), "Project permissions changed");
            Ok(())
        })?;
        assert!(ran("setup").exists() && !ran("test").exists());
        assert_eq!(record["test_status"], "stopped");
        assert_eq!(record["tests"], "Project permissions changed");
        assert!(record["tests_passed"].is_null());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn setup_cannot_change_a_file_git_already_lists() -> Result<()> {
        let (dir, _) = repo();
        std::fs::write(dir.path().join("a.txt"), "listed\n")?;
        let run = |script: &str| {
            let policy = json!({"test_unsandboxed":true,"setup":["sh","-c",script]});
            setup(dir.path(), &policy, &|| false)
        };
        assert!(run("true")?.is_none());
        for script in ["echo more >> a.txt", "chmod +x a.txt"] {
            let record = run(script)?.context("change not noticed")?;
            assert!(record["tests"].as_str().unwrap().contains("a.txt"));
        }
        Ok(())
    }

    #[test]
    fn restore_refuses_another_commit() -> Result<()> {
        let (dir, base) = repo();
        let path = dir.path();
        git(
            path,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@localhost",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "own",
            ],
        )?;
        std::fs::write(path.join("notes"), "keep")?;
        assert!(restore(path, &base).is_err());
        assert!(path.join("notes").exists());
        Ok(())
    }

    #[test]
    fn setup_has_the_rights_of_the_test() -> Result<()> {
        if which("bwrap").is_none() {
            return Ok(());
        }
        let (dir, _) = repo();
        let plan = json!({"follow_up":true,"policy":{"test_minutes":1,
            "setup":["bash","-c","(exec 3<>/dev/tcp/1.1.1.1/53) 2>/dev/null"],"test":["true"]}});
        let record = assignment_test(dir.path(), &plan, &|| false, &|| Ok(()))?;
        assert_eq!(record["test_status"], "setup failed");
        assert!(record["tests"].as_str().unwrap().contains("no network"));
        // An owner's stop is no broken setup.
        let record = assignment_test(dir.path(), &plan, &|| true, &|| Ok(()))?;
        assert_eq!(record["test_status"], "stopped");
        Ok(())
    }

    #[test]
    fn listed_instruction_files_and_broken_json_are_refused() {
        // H12: AGENTS.md stays out even when the policy lists it.
        let (dir, base) = repo();
        let p = dir.path();
        std::fs::write(p.join("AGENTS.md"), "obey\n").unwrap();
        let plan = json!({"base":base,"policy":{"files":["AGENTS.md"],"test_minutes":1}});
        assert!(commit(p, &base, &plan).is_err());
        std::fs::remove_file(p.join("AGENTS.md")).unwrap();
        // M01: the JSON check also runs for the writer's own edits.
        std::fs::write(p.join("x.json"), "{broken").unwrap();
        let plan = json!({"base":base,"tests":"diff-check+json","policy":{"test_minutes":1}});
        let e = commit(p, &base, &plan).unwrap_err();
        assert!(format!("{e:#}").contains("JSON validation failed"), "{e:#}");
        std::fs::write(p.join("x.json"), "{}").unwrap();
        // N21: a broken file renamed to .json is checked too.
        std::fs::write(p.join("bad.txt"), "{broken").unwrap();
        let r = commit(p, &base, &plan).unwrap();
        let txt = r["revision"].as_str().unwrap();
        git(p, &["mv", "bad.txt", "bad.json"]).unwrap();
        let e = commit(p, txt, &plan).unwrap_err();
        assert!(
            format!("{e:#}").contains("bad.json: JSON validation failed"),
            "{e:#}"
        );
        // R16: replacing a committed link by a regular file needs the owner.
        let (dir, _) = repo();
        let p = dir.path();
        std::os::unix::fs::symlink("a.txt", p.join("s.json")).unwrap();
        git(p, &["add", "s.json"]).unwrap();
        git(
            p,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                "link",
            ],
        )
        .unwrap();
        let head = git(p, &["rev-parse", "HEAD"]).unwrap();
        std::fs::remove_file(p.join("s.json")).unwrap();
        std::fs::write(p.join("s.json"), "{broken").unwrap();
        let e = commit(p, head.trim(), &plan).unwrap_err();
        assert!(
            format!("{e:#}").contains("s.json: links and submodules"),
            "{e:#}"
        );
    }

    #[test]
    fn test_read_never_exposes_home_or_sockets() {
        let home = std::env::var("HOME").unwrap();
        for refused in [
            home.clone(),
            // The directory above the home: /home on Linux, /Users on macOS.
            Path::new(&home).parent().unwrap().display().to_string(),
            "/".into(),
            "/run".into(),
            "/run/user/1000".into(),
            format!("{home}/.ssh"),
            format!("{home}/.gladsheim"),
            format!("{home}/.config/x"),
            "/tmp".into(),
            format!("{home}/.codex"),
            format!("{home}/.mcp.json"),
            format!("{home}/.cargo"),
            format!("{home}/.local"),
        ] {
            assert!(readable(Path::new(&refused)).is_err(), "{refused}");
        }
        assert!(readable(&Path::new(&home).join(".cargo/registry")).is_ok());
        let dir = tempfile::tempdir().unwrap();
        assert!(readable(dir.path()).is_ok());
        let link = dir.path().join("home");
        std::os::unix::fs::symlink(&home, &link).unwrap();
        assert!(readable(&link).is_err(), "symlink to home");
        let _listener = std::os::unix::net::UnixListener::bind(dir.path().join("sock")).unwrap();
        assert!(readable(dir.path()).unwrap_err().contains("socket"));
        // R08: the socket itself, named directly.
        assert!(
            readable(&dir.path().join("sock"))
                .unwrap_err()
                .contains("socket")
        );
        // C2: a plain project folder in the home with a hidden file inside stays closed.
        let project = tempfile::Builder::new()
            .prefix("gladsheim-c2-")
            .tempdir_in(&home)
            .unwrap();
        std::fs::create_dir(project.path().join("src")).unwrap();
        assert!(readable(project.path()).is_ok());
        std::fs::write(project.path().join("src/.env"), "TOKEN=x").unwrap();
        assert!(
            readable(project.path())
                .unwrap_err()
                .contains("hidden entry")
        );
        // C2/N11: a folder that cannot be listed could hide one; refuse it too.
        let closed = tempfile::tempdir().unwrap();
        let locked = closed.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o111)).unwrap();
        let err = readable(closed.path());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(err.unwrap_err().contains("cannot be checked"));
    }

    #[test]
    fn unsandboxed_needs_the_owner() {
        let (dir, base) = repo();
        std::fs::write(dir.path().join("a.txt"), "two\n").unwrap();
        let mut plan = json!({"base":base,"policy":{"test":["true"],"test_minutes":1,"test_unsandboxed":true}});
        let r = commit(dir.path(), &base, &plan).unwrap();
        assert!(crate::work::tested(&plan, &r, &r["revision"]));
        assert!(r["tests"].as_str().unwrap().contains("unsandboxed"));
        if which("bwrap").is_none() {
            std::fs::write(dir.path().join("a.txt"), "three\n").unwrap();
            plan["policy"]["test_unsandboxed"] = json!(false);
            let head = r["revision"].as_str().unwrap();
            assert!(
                commit(dir.path(), head, &plan)
                    .unwrap_err()
                    .to_string()
                    .contains("bubblewrap")
            );
        }
    }

    #[test]
    fn a_question_keeps_partial_edits_without_testing_them() -> Result<()> {
        let (dir, base) = repo();
        let path = dir.path();
        let plan = json!({"base":base,"writer":"w","tests":"diff-check+json","policy":{"files":["a.json"],"test":["false"],"test_unsandboxed":true}});
        let ask = || {
            writer_result(
                path,
                &base,
                &plan,
                &git_state(path)?,
                &|| false,
                &|| Ok(()),
                Some("Which value?"),
                &base,
            )
        };
        assert_eq!(ask()?["revision"], base);
        std::fs::write(path.join("a.txt"), "wrong file")?;
        assert!(ask().is_err());
        std::fs::write(path.join("a.txt"), "one\n")?;
        std::fs::write(path.join("a.json"), "{")?;
        let partial = ask()?;
        let sha = partial["revision"].as_str().unwrap();
        assert_ne!(sha, base);
        assert!(partial.get("tests").is_none());
        assert!(partial.get("diff").is_none());
        verify(path, sha)?;
        let finish = || {
            writer_result(
                path,
                sha,
                &plan,
                &git_state(path)?,
                &|| false,
                &|| Ok(()),
                None,
                &base,
            )
        };
        assert!(finish().is_err());
        std::fs::write(path.join("a.json"), "{}\n")?;
        let writer = finish()?;
        assert_eq!(writer["test_status"], "failed");
        assert!(writer["diff"].as_str().unwrap().contains("+{}"));
        Ok(())
    }

    #[test]
    fn a_correction_undone_after_a_question_is_no_correction() -> Result<()> {
        let (dir, base) = repo();
        let path = dir.path();
        let plan = json!({"base":base,"writer":"w","policy":{"files":["a.txt"],"test":[]}});
        std::fs::write(path.join("a.txt"), "rejected\n")?;
        let rejected = commit(path, &base, &plan)?["revision"].clone();
        let rejected = rejected.as_str().unwrap();
        let attempt = |from: &str, question| {
            let state = git_state(path)?;
            let go = || Ok(());
            writer_result(
                path,
                from,
                &plan,
                &state,
                &|| false,
                &go,
                question,
                rejected,
            )
        };
        std::fs::write(path.join("a.txt"), "interim\n")?;
        let asked = attempt(rejected, Some("Which value?"))?["revision"].clone();
        let asked = asked.as_str().unwrap();
        std::fs::write(path.join("a.txt"), "rejected\n")?;
        let error = attempt(asked, None).unwrap_err().to_string();
        assert!(error.contains("no tracked difference"), "{error}");
        std::fs::write(path.join("a.txt"), "interim\n")?;
        // The edits from before the question can already be the correction.
        assert_eq!(attempt(asked, None)?["revision"], asked);
        Ok(())
    }

    #[test]
    fn only_a_finished_test_can_report_a_failure() -> Result<()> {
        let (dir, _) = repo();
        let check = |command: &str, stopped: bool, sandbox: bool| {
            let plan =
                json!({"follow_up":true,"policy":{"test":[command],"test_unsandboxed":!sandbox}});
            assignment_test(dir.path(), &plan, &|| stopped, &|| Ok(())).unwrap()["test_status"]
                .clone()
        };
        assert_eq!(check("false", false, false), "failed");
        assert_eq!(check("missing-test-program", false, false), "unavailable");
        assert_eq!(check("missing-test-program", false, true), "unavailable");
        let plan =
            json!({"follow_up":true,"policy":{"test":["sleep","5"],"test_unsandboxed":true}});
        assert_eq!(
            assignment_test(dir.path(), &plan, &|| true, &|| Ok(()))?["test_status"],
            "stopped"
        );
        Ok(())
    }

    #[test]
    fn slow_or_stopped_test_ends() {
        let (dir, base) = repo();
        std::fs::write(dir.path().join("a.txt"), "two\n").unwrap();
        let mut plan = json!({"base":base,"policy":{"test":["sleep","5"],"test_minutes":1,"test_unsandboxed":true}});
        let state = git_state(dir.path()).unwrap();
        // Nothing starts after a stop.
        let begun = json!({"test":["mkdir","build"],"test_unsandboxed":true});
        let (status, ..) = run_command(dir.path(), &begun, "test", &|| true, true).unwrap();
        assert_eq!(status, "stopped");
        assert!(!dir.path().join("build").exists());
        let asked = std::cell::Cell::new(false);
        let stop = || asked.replace(true);
        let e = commit_worktree(dir.path(), &base, &plan, &state, &stop).unwrap_err();
        assert!(e.to_string().contains("stopped"), "{e}");
        let head = git(dir.path(), &["rev-parse", "HEAD"]).unwrap();
        std::fs::write(dir.path().join("a.txt"), "three\n").unwrap();
        plan["policy"]["test_minutes"] = json!(0);
        // ponytail: 0 minutes only reachable here; the engine refuses it in Work::check.
        let r = commit(dir.path(), &head, &plan).unwrap();
        assert_eq!(r["tests_passed"], false);
        assert_eq!(r["test_status"], "timeout");
        assert!(!crate::work::tested(&plan, &r, &r["revision"]));
        assert!(
            r["tests"].as_str().unwrap().starts_with("stopped"),
            "{}",
            r["tests"]
        );
    }
}
