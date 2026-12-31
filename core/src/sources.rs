//! Git sources the owner manages for conversations: add from a remote,
//! fast-forward, pin, unpin and remove. Git work runs in the owner's
//! process. The engine only stores entries and their history.
//! A local checkout registered by path is only read, never changed or deleted.
use super::*;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

const MARKER: &str = "gladsheim-source";
/// Proof that a leftover temporary folder was made here.
const STAMP: &str = ".gladsheim-temp";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Remote URL for managed sources, None for a registered local checkout.
    pub remote: Option<String>,
    pub branch: Option<String>,
    pub path: PathBuf,
    /// Created by Gladsheim in the configured sources folder and removable by it.
    pub managed: bool,
    /// Latest known commit of the branch, or HEAD of a local checkout.
    pub head: String,
    pub pinned: Option<String>,
    /// Owner's authority for local implementation work on this project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<Box<Work>>,
}

/// Who may write and review, and the project's own test command. Set only by the owner.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Work {
    pub profiles: Vec<String>,
    pub required_reviewer: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub review_files: Vec<String>,
    /// argv run once in each fresh private checkout before the test or the writer.
    /// It shares the test's time limit, sandbox and read paths.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup: Vec<String>,
    /// argv run in the private checkout after each change; empty = diff check only.
    pub test: Vec<String>,
    pub test_minutes: u32,
    /// Owner allows the test to run without sandbox (host without bubblewrap).
    #[serde(default)]
    pub test_unsandboxed: bool,
    /// Absolute paths the sandboxed test may read, e.g. a dependency cache.
    #[serde(default)]
    pub test_read: Vec<String>,
    /// Gjallarhorn configuration whose rules check every command and edit of the writer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gjallarhorn: Option<String>,
}

/// An existing configuration by its absolute path. Gjallarhorn itself checks the content
/// when an assignment starts.
pub fn rules_file(path: &str) -> bool {
    let p = std::path::Path::new(path);
    path.len() <= 1024 && !path.contains(char::is_control) && p.is_absolute() && p.is_file()
}

impl Work {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.profiles.is_empty() && self.profiles.len() <= 16,
            "Name one to 16 permitted profiles"
        );
        crate::work::check_review_files(&self.review_files, &self.profiles)?;
        for p in self.profiles.iter().chain(&self.required_reviewer) {
            crate::defaults::parse_profile(p)?;
        }
        ensure!(
            self.required_reviewer
                .as_ref()
                .is_none_or(|r| self.profiles.contains(r)),
            "The required reviewer must be a permitted profile"
        );
        ensure!(
            [&self.test, &self.setup].iter().all(|argv| argv.len() <= 32
                && argv
                    .iter()
                    .all(|a| !a.is_empty() && a.len() <= 1024 && !a.contains('\0')))
                && (1..=120).contains(&self.test_minutes)
                && self.test_read.len() <= 16
                && self.test_read.iter().all(|p| {
                    let p = std::path::Path::new(p);
                    p.is_absolute()
                        && p.components()
                            .all(|c| !matches!(c, std::path::Component::ParentDir))
                        && p != std::path::Path::new("/")
                }),
            "Give the test and setup as up to 32 arguments each and 1–120 minutes"
        );
        ensure!(
            self.gjallarhorn.as_deref().is_none_or(rules_file),
            "Give --gjallarhorn the absolute path of an existing configuration on the engine host"
        );
        // Refuse home, engine, socket and secret paths when the owner allows the
        // project, not only when the test runs.
        for path in &self.test_read {
            crate::workspace::readable(std::path::Path::new(path)).map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }
    /// The authority as bound into an approved assignment.
    pub fn policy(&self, source: &str) -> Value {
        let mut policy = json!(self);
        policy["source"] = json!(source);
        policy
    }
}

impl Entry {
    pub fn revision(&self) -> &str {
        self.pinned.as_deref().unwrap_or(&self.head)
    }
    pub fn view(&self) -> Value {
        json!({"name":self.name,"remote":self.remote,"branch":self.branch,"path":self.path,
            "managed":self.managed,"head":self.head,"pinned":self.pinned,"revision":self.revision(),
            // A branch can also move to an older commit than the pin.
            "newer":self.pinned.as_ref().is_some_and(|p| *p != self.head
                && workspace::git(&self.path, &["merge-base", "--is-ancestor", p, &self.head]).is_ok()),
            "work":self.work,"github":self.remote.as_deref().and_then(github_alias)})
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Add,
    Update,
    Pin,
    Unpin,
    Allow,
    Revoke,
    Switch,
}

#[derive(clap::Subcommand, Serialize, Deserialize, Clone, Debug)]
pub enum Op {
    /// List sources with branch, effective commit and pin.
    List,
    /// Find GitHub repositories in a text that are not yet sources. Checks only
    /// anonymous public access and previews each one; nothing is downloaded.
    Suggest {
        text: String,
        /// Names used elsewhere (e.g. a channel's own projects).
        #[arg(long = "taken")]
        taken: Vec<String>,
        #[arg(long, default_value_t = 1024)]
        reserve_mib: u64,
    },
    /// Preview a remote source. Repeat with --approve CODE to download it.
    Add {
        name: String,
        url: String,
        /// Defaults to the remote's default branch.
        #[arg(long)]
        branch: Option<String>,
        /// Free space required before the download starts.
        #[arg(long, default_value_t = 1024)]
        reserve_mib: u64,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Register an existing local checkout. Gladsheim only reads it.
    Local {
        name: String,
        path: PathBuf,
    },
    /// Fetch and fast-forward a downloaded source, or reread a local checkout.
    Update {
        name: String,
    },
    /// Keep conversations on one commit while the branch moves on.
    Pin {
        name: String,
        revision: String,
    },
    Unpin {
        name: String,
    },
    /// Permit local implementation work on this project: profiles and the test to run.
    /// Example: allow NAME --profile codex:gpt-6.3-astra:high --profile claude:sonnet:high -- cargo test
    Allow {
        name: String,
        #[arg(long = "profile", required = true)]
        profiles: Vec<String>,
        #[arg(long)]
        reviewer: Option<String>,
        /// Require this permitted profile for changes to a relative file or directory. Repeat up to 8 times.
        #[arg(long, value_name = "PATH=PROFILE")]
        review_files: Vec<String>,
        /// Prepare each fresh checkout before the test and before implementation, e.g. "npm ci".
        /// Separate arguments with spaces, without quotes. Same rights and time limit as the test.
        #[arg(long, value_name = "COMMAND")]
        setup: Option<String>,
        /// Time limit for the test, and again for the setup.
        #[arg(long, default_value_t = 15)]
        test_minutes: u32,
        /// Run the test with network and the owner's home (no bubblewrap). It runs model-written code.
        #[arg(long)]
        unsandboxed_test: bool,
        /// Let the sandboxed test read this absolute path (repeatable), e.g. ~/.cargo/registry.
        #[arg(long = "test-read")]
        test_read: Vec<String>,
        /// Check every command and edit of the writer against the rules of this Gjallarhorn configuration.
        #[arg(long, value_name = "CONFIG")]
        gjallarhorn: Option<String>,
        #[arg(last = true)]
        test: Vec<String>,
    },
    /// Withdraw the implementation permission. Running work stops at its next step.
    Revoke {
        name: String,
    },
    /// Preview removal. Repeat with --approve CODE to remove it.
    Remove {
        name: String,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Preview moving a downloaded source to another branch of its remote. Repeat
    /// with `approve` to switch. Pin, work permission and earlier conversations stay.
    Switch {
        name: String,
        branch: String,
        #[arg(long)]
        approve: Option<String>,
    },
}

/// Engine side: storage and history only.
pub fn list(db: &Connection) -> Result<Vec<Entry>> {
    let mut stmt = db.prepare("SELECT entry FROM sources ORDER BY name")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect()
}

const CHANGED: &str = "Source changed meanwhile. Reload and try again";

// Older entries can omit fields with defaults. Compare their meaning first,
// then use the exact stored text to guard the write.
fn stored(db: &Connection, previous: &Entry) -> Result<String> {
    let raw: String = db
        .query_row(
            "SELECT entry FROM sources WHERE name=?",
            [&previous.name],
            |r| r.get(0),
        )
        .optional()?
        .context(CHANGED)?;
    ensure!(serde_json::from_str::<Entry>(&raw)? == *previous, CHANGED);
    Ok(raw)
}

/// The engine is the trust boundary: it accepts only well-formed entries and
/// only changes the stored entry the client read before.
pub(crate) fn record(
    db: &Connection,
    entry: &Entry,
    kind: Kind,
    previous: Option<&Entry>,
) -> Result<()> {
    check(entry)?;
    if let Some(work) = &entry.work
        && (kind == Kind::Allow
            || previous.is_none_or(|old| old.work != entry.work || old.path != entry.path))
    {
        work.check()?;
    }
    let text = serde_json::to_string(entry)?;
    match previous {
        None => {
            ensure!(kind == Kind::Add, "Missing previous entry");
            db.execute(
                "INSERT INTO sources(name,entry) VALUES(?,?)",
                params![entry.name, text],
            )
            .map_err(|_| anyhow::anyhow!("Source {} exists", entry.name))?;
        }
        Some(old) => {
            ensure!(
                kind != Kind::Add && old.name == entry.name,
                "Invalid change"
            );
            // A switch can neither drop a pin or permission nor move the copy.
            ensure!(
                kind != Kind::Switch
                    || entry.managed
                        && Entry {
                            branch: old.branch.clone(),
                            head: old.head.clone(),
                            ..entry.clone()
                        } == *old,
                "A branch switch changes only branch and commit"
            );
            let n = db.execute(
                "UPDATE sources SET entry=? WHERE name=? AND entry=?",
                params![text, entry.name, stored(db, old)?],
            )?;
            ensure!(n == 1, CHANGED);
        }
    }
    db.execute(
        "INSERT INTO source_events(name,kind,entry) VALUES(?,?,?)",
        params![entry.name, serde_json::to_value(kind)?.as_str(), text],
    )?;
    Ok(())
}

fn check(e: &Entry) -> Result<()> {
    valid_name(&e.name)?;
    let hex = |s: &str| matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_hexdigit());
    ensure!(
        e.path.is_absolute() && hex(&e.head) && e.pinned.as_deref().is_none_or(hex),
        "Invalid source entry"
    );
    if let Some(b) = &e.branch {
        if e.managed {
            valid_branch(b)?;
        } else {
            local_branch(b)?;
        }
    }
    if let Some(r) = &e.remote {
        valid_url(r)?;
    }
    ensure!(
        e.managed || e.remote.is_none(),
        "A local checkout has no remote"
    );
    ensure!(
        !e.managed
            || e.remote.is_some()
                && e.branch.is_some()
                && e.path.is_absolute()
                && e.path.file_name() == Some(std::ffi::OsStr::new(&e.name)),
        "A downloaded source lives in a folder with its name"
    );
    Ok(())
}

pub(crate) fn forget(db: &Connection, previous: &Entry) -> Result<()> {
    let name = &previous.name;
    ensure!(
        db.execute(
            "DELETE FROM sources WHERE name=? AND entry=?",
            params![name, stored(db, previous)?]
        )? == 1,
        CHANGED
    );
    db.execute(
        "INSERT INTO source_events(name,kind) VALUES(?,'remove')",
        [name],
    )?;
    Ok(())
}

/// Owner side: Git work, then one call to `store`, which reaches the engine.
pub fn run(
    dir: &Path,
    op: Op,
    entries: Vec<Entry>,
    mut store: impl FnMut(Action) -> Result<Value>,
) -> Result<Value> {
    ensure!(
        std::env::var_os("GLADSHEIM_JOB").is_none(),
        "requires owner context"
    );
    let find = |name: &str| {
        entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .cloned()
            .with_context(|| format!("Unknown source {name}. See gladsheim source list"))
    };
    let save = |store: &mut dyn FnMut(Action) -> Result<Value>,
                entry: Entry,
                kind: Kind,
                previous: Option<Entry>| {
        store(Action::SourceRecord {
            entry: entry.clone(),
            kind,
            previous,
        })?;
        Ok::<_, anyhow::Error>(json!({"result":kind,"source":entry.view()}))
    };
    match op {
        Op::List => Ok(json!({"sources":entries.iter().map(Entry::view).collect::<Vec<_>>()})),
        Op::Suggest {
            text,
            taken,
            reserve_mib,
        } => {
            let known = |slug: &str| {
                entries
                    .iter()
                    .find(|e| {
                        e.remote.as_deref().is_some_and(|r| {
                            github_slug(r).as_deref() == Some(slug) || r == github_url(slug)
                        })
                    })
                    .map(|e| e.name.clone())
            };
            let mut used: Vec<String> = entries
                .iter()
                .map(|e| e.name.to_lowercase())
                .chain(taken.iter().map(|t| t.to_lowercase()))
                .collect();
            let mut out = Vec::new();
            for slug in github_links(&text).into_iter().take(3) {
                if let Some(name) = known(&slug) {
                    out.push(json!({"slug":slug,"source":name}));
                    continue;
                }
                let url = github_url(&slug);
                let base: String = slug
                    .rsplit('/')
                    .next()
                    .unwrap_or("repo")
                    .trim_start_matches(['.', '-'])
                    .chars()
                    .take(56)
                    .collect();
                let base = if base.is_empty() { "repo".into() } else { base };
                let name = std::iter::once(base.clone())
                    .chain((2..100).map(|k| format!("{base}-{k}")))
                    .find(|n| {
                        !used.contains(&n.to_lowercase()) && dir.join(n).symlink_metadata().is_err()
                    })
                    .context("No free name")?;
                used.push(name.to_lowercase());
                if !public(&url) {
                    out.push(json!({"slug":slug,"name":name,"error":format!(
                        "{slug} is not publicly reachable from this host. For a private repository add it with the host's Git login: !glad repo add {name} git@github.com:{slug}.git")}));
                    continue;
                }
                match plan(dir, &name, &url, None, reserve_mib, anonymous) {
                    Ok(p) => out.push(json!({"slug":slug,"name":name,"preview":p})),
                    Err(e) => out.push(json!({"slug":slug,"name":name,"error":format!("{e:#}")})),
                }
            }
            Ok(json!({"suggestions":out}))
        }
        Op::Add {
            name,
            url,
            branch,
            reserve_mib,
            approve,
        } => {
            ensure!(
                find(&name).is_err(),
                "Source {name} exists. Choose another name or remove it first"
            );
            let plan = plan(dir, &name, &url, branch, reserve_mib, remote)?;
            let Some(code) = approve else {
                return Ok(json!({"preview":plan,"download":true,
                    "next":format!("gladsheim source add {name} '{url}' --branch '{}' --reserve-mib {reserve_mib} --approve {}", plan.branch, plan.approval)}));
            };
            let entry = download(&plan, &code)?;
            // Never leave a marked copy without its entry.
            let name = entry.name.clone();
            save(&mut store, entry, Kind::Add, None).inspect_err(|_| {
                // A lost answer may follow a stored entry (M16): keep the copy then.
                let stored = store(Action::SourceList)
                    .ok()
                    .and_then(|v| serde_json::from_value::<Vec<Entry>>(v).ok())
                    .is_none_or(|list| list.iter().any(|x| x.name == name));
                if !stored {
                    let _ = fs::remove_dir_all(&plan.path);
                }
            })
        }
        Op::Local { name, path } => {
            ensure!(find(&name).is_err(), "Source {name} exists");
            let path = workspace::repository_root(&path)?;
            ensure!(path.is_absolute(), "Use an absolute path to the checkout");
            // Check the pinned commit in isolation. Local edits stay in the owner's tree.
            let root = std::env::var_os("GLADSHEIM_WORK").map(PathBuf::from);
            let (head, _) = workspace::prepare(&path, "HEAD", root.as_deref(), 1)?;
            let entry = Entry {
                name,
                remote: None,
                branch: branch_of(&path),
                path,
                managed: false,
                head,
                pinned: None,
                work: None,
            };
            save(&mut store, entry, Kind::Add, None)
        }
        Op::Update { name } => {
            let old = find(&name)?;
            let mut entry = old.clone();
            entry.head = if entry.managed {
                restore(dir, &entry)?;
                fast_forward(dir, &entry)?
            } else {
                workspace::check_root(&entry.path)?;
                entry.branch = branch_of(&entry.path);
                workspace::resolve_commit(&entry.path, "HEAD")?
            };
            if entry == old {
                return Ok(json!({"result":"unchanged","source":entry.view()}));
            }
            // A lost engine answer leaves the copy ahead of the entry; the next
            // update records it (see current_or_fetched).
            save(&mut store, entry, Kind::Update, Some(old))
        }
        Op::Pin { name, revision } => {
            let old = find(&name)?;
            let mut entry = old.clone();
            workspace::check_root(&entry.path)?;
            let sha = match workspace::resolve_commit(&entry.path, &revision) {
                Err(_) if entry.managed => tagged(&entry, &revision)?,
                sha => sha?,
            };
            if entry.managed {
                ensure!(
                    workspace::git(
                        &entry.path,
                        &["merge-base", "--is-ancestor", &sha, &entry.head]
                    )
                    .is_ok(),
                    "Commit {sha} is not on branch {}",
                    entry.branch.as_deref().unwrap_or("?")
                );
            }
            entry.pinned = Some(sha);
            save(&mut store, entry, Kind::Pin, Some(old))
        }
        Op::Unpin { name } => {
            let old = find(&name)?;
            let mut entry = old.clone();
            ensure!(entry.pinned.is_some(), "Source {name} is not pinned");
            entry.pinned = None;
            save(&mut store, entry, Kind::Unpin, Some(old))
        }
        Op::Allow {
            name,
            profiles,
            reviewer,
            review_files,
            setup,
            test_minutes,
            unsandboxed_test,
            test_read,
            gjallarhorn,
            test,
        } => {
            let setup = setup.unwrap_or_default();
            ensure!(
                !setup.contains(['\'', '"']),
                "--setup takes arguments separated by spaces, without quotes. Put longer steps in a script in the repository"
            );
            let old = find(&name)?;
            let mut entry = old.clone();
            let work = Work {
                profiles,
                required_reviewer: reviewer,
                review_files,
                setup: setup.split_whitespace().map(String::from).collect(),
                test,
                test_minutes,
                test_unsandboxed: unsandboxed_test,
                test_read,
                gjallarhorn,
            };
            work.check()?;
            entry.work = Some(Box::new(work));
            save(&mut store, entry, Kind::Allow, Some(old))
        }
        Op::Revoke { name } => {
            let old = find(&name)?;
            let mut entry = old.clone();
            ensure!(entry.work.take().is_some(), "No work permission for {name}");
            save(&mut store, entry, Kind::Revoke, Some(old))
        }
        Op::Remove { name, approve } => {
            let entry = find(&name)?;
            // A copy that is already gone, or one of another home after a
            // restore, leaves only the entry to forget (N18).
            // A checkout the owner also registered as a local source stays.
            let used = entries.iter().any(|e| {
                e.name != entry.name && e.path.canonicalize().ok() == entry.path.canonicalize().ok()
            });
            let delete = entry.managed
                && !used
                && entry.path.symlink_metadata().is_ok()
                && ours(dir, &entry);
            if delete {
                owned(dir, &entry)?;
                let modules = entry.path.join(".git/modules");
                ensure!(
                    !modules.try_exists()? || fs::read_dir(&modules)?.next().is_none(),
                    "{} contains retained submodules. Save their work before removing this source.",
                    modules.display()
                );
            }
            let code = digest(&json!(["remove", entry, delete]));
            let Some(given) = approve else {
                return Ok(
                    json!({"source":entry.view(),"delete_copy":delete,"approval":code,
                    "next":format!("gladsheim source remove {} --approve {code}", entry.name)}),
                );
            };
            ensure!(given == code, "Source changed. Preview again");
            // Move the copy aside first, so a failed engine call can put it
            // back and a failed deletion never leaves a half-marked source.
            let mut trash = None;
            if delete {
                owned(dir, &entry)?;
                let parent = entry.path.parent().context("Missing parent")?;
                let aside = tempfile::Builder::new()
                    .prefix(".remove-")
                    .tempdir_in(parent)?
                    .keep();
                fs::write(aside.join(STAMP), b"")?;
                fs::rename(&entry.path, aside.join("copy"))?;
                trash = Some(aside);
            }
            if let Err(e) = store(Action::SourceForget {
                previous: entry.clone(),
            }) {
                // Only put the copy back if the entry still exists: the answer may be lost.
                let kept = store(Action::SourceList)
                    .ok()
                    .and_then(|v| serde_json::from_value::<Vec<Entry>>(v).ok())
                    .is_none_or(|list| list.iter().any(|x| x.name == entry.name));
                if kept {
                    if let Some(aside) = &trash {
                        // A failed put-back is named, never silently left (N18).
                        fs::rename(aside.join("copy"), &entry.path).with_context(|| {
                            format!(
                                "{e:#}. The copy is kept at {}; move it back to {}",
                                aside.join("copy").display(),
                                entry.path.display()
                            )
                        })?;
                        let _ = fs::remove_file(aside.join(STAMP));
                        let _ = fs::remove_dir(aside);
                    }
                    return Err(e);
                }
            }
            if let Some(aside) = trash {
                fs::remove_dir_all(aside)?;
            }
            Ok(json!({"result":"remove","source":entry.view(),"deleted_copy":delete}))
        }
        Op::Switch {
            name,
            branch,
            approve,
        } => {
            let old = find(&name)?;
            let name = &old.name;
            ensure!(
                old.managed,
                "{name} is your own checkout and only read. Switch its branch there, then run gladsheim source update {name}"
            );
            let from = old.branch.clone().context("Missing branch")?;
            let url = old.remote.clone().context("Missing remote")?;
            valid_branch(&branch)?;
            ensure!(
                branch != from,
                "Source {name} is already on branch {branch}"
            );
            // Local edits, commits, branches or a stash stop here, untouched.
            leftover(dir, &old)?;
            let target = format!("refs/remotes/origin/{branch}");
            if let Some(name) = conflicting_ref(&old.path, "refs/remotes/origin/", &target)? {
                anyhow::bail!(
                    "Branch {branch} conflicts with {name}. Add it as a separate source."
                );
            }
            let empty = tempfile::tempdir()?;
            remote(empty.path(), &["check-ref-format", "--branch", &branch])
                .context("Invalid branch name")?;
            let refname = format!("refs/heads/{branch}");
            let revision = remote(empty.path(), &["ls-remote", "--", &url, &refname])
                .with_context(|| format!("No access to {url} from this host"))?
                .lines()
                .find_map(|l| l.strip_suffix(&format!("\t{refname}")))
                .with_context(|| format!("Branch {branch} not found on {url}"))?
                .to_owned();
            // Bound to the whole entry and the remote commit: a new remote state,
            // pin or permission makes an earlier preview invalid.
            let code = digest(&json!(["switch", old, branch, revision]));
            let Some(given) = approve else {
                return Ok(
                    json!({"preview":{"name":name,"url":url,"from":from,"branch":branch,
                    "current":old.head,"revision":revision,"pinned":old.pinned,
                    "effective":old.pinned.as_ref().unwrap_or(&revision),"work":old.work,
                    "path":old.path,"summary":switch_summary(&old, &branch, &revision),
                    "approval":code},"switch":true,
                    "next":format!("gladsheim source switch {name} {branch} --approve {code}")}),
                );
            };
            ensure!(given == code, "Source or remote changed. Preview again");
            restore(dir, &old)?;
            switch_to(&old, &branch, &revision)?;
            let on_branch = old.pinned.as_ref().map(|p| {
                workspace::git(&old.path, &["merge-base", "--is-ancestor", p, &revision]).is_ok()
            });
            let mut entry = old.clone();
            entry.branch = Some(branch.clone());
            entry.head = revision;
            let saved = save(&mut store, entry, Kind::Switch, Some(old.clone()));
            let mut done = saved.inspect_err(|_| {
                // A lost answer may follow a stored entry: keep the new branch then.
                let new = |x: &Entry| x.name == old.name && x.branch.as_ref() == Some(&branch);
                let stored = store(Action::SourceList)
                    .ok()
                    .and_then(|v| serde_json::from_value::<Vec<Entry>>(v).ok())
                    .is_none_or(|list| list.iter().any(new));
                if !stored {
                    let _ = restore(dir, &old);
                }
            })?;
            done["previous"] = json!({"branch":from,"head":old.head});
            done["pin_on_branch"] = json!(on_branch);
            Ok(done)
        }
    }
}

/// A reference under `prefix` that Git cannot keep next to `target`: one is a folder of the other.
pub(crate) fn conflicting_ref(dir: &Path, prefix: &str, target: &str) -> Result<Option<String>> {
    let refs = workspace::git_bytes(dir, &["for-each-ref", "--format=%(refname)", prefix])?;
    // Git also allows names that are not UTF-8.
    Ok(String::from_utf8_lossy(&refs)
        .lines()
        .find(|name| {
            target.starts_with(&format!("{name}/")) || name.starts_with(&format!("{target}/"))
        })
        .map(str::to_owned))
}

/// What the owner approves with a branch switch, in the words every surface shows.
fn switch_summary(old: &Entry, branch: &str, revision: &str) -> String {
    let short = |s: &str| s[..12.min(s.len())].to_owned();
    let from = old.branch.as_deref().unwrap_or("?");
    [
        format!(
            "Switch {} from branch {from} to {branch} of {}.",
            old.name,
            old.remote.as_deref().unwrap_or("?")
        ),
        format!("{from} {} → {branch} {}", short(&old.head), short(revision)),
        match &old.pinned {
            Some(p) => format!(
                "Pin {} stays. New conversations keep using it until you unpin.",
                short(p)
            ),
            None => format!("No pin. New conversations use {}.", short(revision)),
        },
        format!(
            "Earlier conversations keep their commits. {} stays in the copy.",
            short(&old.head)
        ),
        if old.work.is_some() {
            "The work permission stays as it is."
        } else {
            "No work permission is set."
        }
        .to_owned(),
        "The copy has no local changes. Nothing is switched before you approve.".to_owned(),
    ]
    .join("\n")
}

#[derive(Serialize, Debug)]
pub struct Plan {
    pub name: String,
    pub url: String,
    pub branch: String,
    pub revision: String,
    pub path: PathBuf,
    pub reserve_mib: u64,
    pub approval: String,
}

pub(crate) fn digest(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string()))[..12].to_owned()
}

pub(crate) fn valid_name(name: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&name.len())
            && !name.starts_with(['.', '-'])
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)),
        "Use 1 to 64 letters, digits, dot, dash or underscore for the name"
    );
    Ok(())
}

pub(crate) fn valid_branch(branch: &str) -> Result<()> {
    ensure!(
        !branch.is_empty()
            && !branch.starts_with(['-', '/'])
            && !branch.contains("..")
            && branch
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-/+".contains(&c)),
        "Use a plain branch name"
    );
    Ok(())
}

/// A branch of the owner's own checkout can have any name Git allows.
pub(crate) fn local_branch(branch: &str) -> Result<()> {
    workspace::git(
        Path::new("."),
        &["check-ref-format", &format!("refs/heads/{branch}")],
    )
    .context("Invalid local branch name")?;
    Ok(())
}

/// Plain characters only, so a URL is safe to show in a shell hint, and no
/// password or token is stored with it.
pub(crate) fn valid_url(url: &str) -> Result<()> {
    ensure!(
        url.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~:/@+%=,".contains(&c)),
        "URL contains characters Gladsheim does not accept"
    );
    if let Some((_, rest)) = url.split_once("://") {
        let authority = rest.split('/').next().unwrap_or_default();
        ensure!(
            authority
                .rsplit_once('@')
                .is_none_or(|(user, _)| !user.contains(':') && !url.starts_with("https://")),
            "Remove the password or token from the URL. Git uses this computer's login"
        );
    }
    let scp = url.split_once(':').is_some_and(|(host, _)| {
        host.contains('@') && !host.contains('/') && !host.starts_with('-')
    });
    ensure!(
        ["https://", "ssh://", "file://"]
            .iter()
            .any(|p| url.starts_with(p))
            || scp,
        "Use an https, ssh or git@host:owner/repo URL"
    );
    Ok(())
}

/// Git with the owner's credentials (SSH keys, credential helper),
/// without prompts, hooks, submodules or LFS downloads.
fn remote(dir: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy().into_owned();
        if key.starts_with("GIT_") && !key.starts_with("GIT_SSH") {
            cmd.env_remove(key);
        }
    }
    let out = cmd
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        .env("LC_ALL", "C")
        .envs(batch_ssh().then_some((
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=20",
        )))
        .args([
            "-c",
            "http.lowSpeedLimit=1024",
            "-c",
            "http.lowSpeedTime=30",
            "-c",
            "transfer.fsckObjects=true",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ssh.allow=always",
            "-c",
            "protocol.file.allow=always",
            "-c",
            "submodule.recurse=false",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "Git failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

/// Never prompt over SSH, but keep the owner's own SSH command if one is set.
fn batch_ssh() -> bool {
    std::env::var_os("GIT_SSH_COMMAND").is_none()
        && std::env::var_os("GIT_SSH").is_none()
        && Command::new("git")
            .args(["config", "--get", "core.sshCommand"])
            .output()
            .map(|o| o.stdout.is_empty())
            .unwrap_or(true)
}

/// owner/repo of a GitHub URL, lower case. Accepts links to issues, pulls or files.
pub fn github_slug(url: &str) -> Option<String> {
    let rest = [
        "https://github.com/",
        "https://github.com:443/",
        "http://github.com/",
        "http://github.com:80/",
        "https://www.github.com/",
        "https://www.github.com:443/",
        "ssh://git@github.com/",
        "ssh://git@github.com:22/",
        "git@github.com:",
    ]
    .iter()
    .find_map(|p| url.strip_prefix(p))?;
    let mut parts = rest.split(['/', '?', '#']);
    let owner = parts.next()?;
    let repo = parts.next()?.trim_end_matches(".git");
    let ok = |s: &str, max: usize| {
        (1..=max).contains(&s.len())
            && !s.starts_with('-')
            && !matches!(s, "." | "..")
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    };
    (ok(owner, 39) && ok(repo, 100) && !owner.contains(['.', '_']))
        .then(|| format!("{owner}/{repo}").to_lowercase())
}

fn issue_url(url: &str) -> Result<(String, bool, u64)> {
    let invalid = "Use https://github.com/OWNER/REPO/issues/N or /pull/N";
    let slug = github_slug(url).context(invalid)?;
    let path = url.strip_prefix("https://github.com/").context(invalid)?;
    let (repo, number) = path.rsplit_once('/').context(invalid)?;
    let (name, kind) = repo.rsplit_once('/').context(invalid)?;
    let n = number.parse::<u64>().ok().context(invalid)?;
    ensure!(
        name.eq_ignore_ascii_case(&slug)
            && matches!(kind, "issues" | "pull")
            && n > 0
            && n.to_string() == number,
        "{invalid}"
    );
    Ok((slug, kind == "pull", n))
}

// Run in the owner's process, outside the engine and its write transaction.
fn github_json(path: &str) -> Result<Value> {
    use std::{io::Read, process::Stdio};
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut cmd = Command::new("curl");
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy().to_ascii_uppercase();
        if key.ends_with("_PROXY")
            || key.starts_with("GITHUB_")
            || key.starts_with("GH_")
            || key == "SSLKEYLOGFILE"
        {
            cmd.env_remove(name);
        }
    }
    let mut child = cmd
        .args([
            "-q",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--max-redirs",
            "0",
            "--proxy",
            "",
            "--no-netrc",
            "--connect-timeout",
            "3",
            "--max-time",
            "8",
            "--max-filesize",
            &LIMIT.to_string(),
            "--user-agent",
            "gladsheim",
            "--url",
            &format!("https://api.github.com/repos/{path}"),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut data = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(LIMIT + 1)
        .read_to_end(&mut data);
    let status = child.wait()?;
    ensure!(
        read? <= LIMIT as usize && status.success(),
        "GitHub request failed"
    );
    Ok(serde_json::from_slice(&data)?)
}

fn issue_text(
    slug: &str,
    pull: bool,
    number: u64,
    limit: usize,
    get: impl Fn(&str) -> Result<Value>,
) -> Result<meeting::Source> {
    let label = format!("{slug}#{number}");
    let item = get(&format!(
        "{slug}/{}/{number}",
        if pull { "pulls" } else { "issues" }
    ))?;
    let field = |key: &str| item[key].as_str().context("Incomplete GitHub response");
    let author = |v: &Value| v["user"]["login"].as_str().unwrap_or("unknown").to_owned();
    // A retry of the same send must quote the same bytes.
    let mut text = item["updated_at"].as_str().map_or_else(
        || String::from("Snapshot\n"),
        |time| format!("Snapshot, last updated {time}\n"),
    );
    if pull {
        text += "Review comments are omitted.\n";
    }
    let mut missing = 0;
    // Pasted logs can hold terminal codes, which a source may not contain.
    let mut add = |text: &mut String, part: String| {
        for c in part.chars() {
            if c.is_control() && !matches!(c, '\n' | '\r' | '\t') {
                missing += 1;
            } else {
                text.push(c);
            }
        }
    };
    let head = format!(
        "{} · {} · {}\n{}\n",
        field("title")?,
        if item["merged"] == true {
            "merged"
        } else {
            field("state")?
        },
        author(&item),
        item["body"].as_str().unwrap_or("")
    );
    add(&mut text, head);
    // Where each file and comment starts, to count those cut off again below.
    let (mut files, mut comments) = (vec![], vec![]);
    let mut files_left = 0;
    let mut comments_left = item["comments"].as_u64().context("Missing comment count")?;
    if pull {
        files_left = item["changed_files"]
            .as_u64()
            .context("Missing file count")?;
        text += "Changed files\n";
        // Bound both the number of pages and the bytes read per page.
        for page in 1..=3 {
            if files_left == 0 || text.len() >= limit {
                break;
            }
            let list = get(&format!(
                "{slug}/pulls/{number}/files?per_page=100&page={page}"
            ))?;
            let list = list.as_array().context("Missing files")?;
            for file in list {
                files.push(text.len());
                let line = format!(
                    "{} +{} -{}\n",
                    file["filename"].as_str().context("Missing file name")?,
                    file["additions"].as_u64().context("Missing line count")?,
                    file["deletions"].as_u64().context("Missing line count")?
                );
                add(&mut text, line);
                files_left = files_left.saturating_sub(1);
            }
            if list.len() < 100 {
                break;
            }
        }
    }
    for page in 1..=3 {
        if comments_left == 0 || text.len() >= limit {
            break;
        }
        let list = get(&format!(
            "{slug}/issues/{number}/comments?per_page=100&page={page}"
        ))?;
        let list = list.as_array().context("Missing comments")?;
        for c in list {
            if text.len() >= limit {
                break;
            }
            text.push('\n');
            comments.push(text.len());
            let comment = format!(
                "{} · {}\n{}\n",
                author(c),
                c["created_at"].as_str().context("Missing date")?,
                c["body"].as_str().context("Missing comment")?
            );
            add(&mut text, comment);
            comments_left = comments_left.saturating_sub(1);
        }
        if list.len() < 100 {
            break;
        }
    }
    while text.len() > limit || files_left > 0 || comments_left > 0 || missing > 0 {
        let note = format!(
            "[Omitted: {missing} characters, {comments_left} comments, {files_left} files]\n"
        );
        if text.len() + note.len() <= limit {
            text += &note;
            break;
        }
        let end = text
            .strip_suffix('\n')
            .and_then(|s| s.rfind('\n'))
            .context("No space for snapshot")?
            + 1;
        missing += text[end..].chars().count() as u64;
        text.truncate(end);
        for (starts, left) in [
            (&mut files, &mut files_left),
            (&mut comments, &mut comments_left),
        ] {
            let kept = starts.partition_point(|start| *start < end);
            *left += (starts.len() - kept) as u64;
            starts.truncate(kept);
        }
    }
    Ok(meeting::Source { label, text })
}

pub fn attach_issues(setup: &mut meeting::Setup, urls: &[String]) -> Result<()> {
    ensure!(
        std::env::var_os("GLADSHEIM_JOB").is_none(),
        "Requires owner context"
    );
    ensure!(
        setup.sources.len() + urls.len() <= 8,
        "Use up to eight sources"
    );
    let items = urls
        .iter()
        .map(|u| issue_url(u))
        .collect::<Result<Vec<_>>>()?;
    for (i, (slug, pull, n)) in items.into_iter().enumerate() {
        let left = 65536usize.saturating_sub(setup.sources.iter().map(|s| s.text.len()).sum());
        let limit = left / (urls.len() - i);
        ensure!(limit >= 128, "Not enough space for another source");
        let source = issue_text(&slug, pull, n, limit, github_json).context(
            "Cannot read this public GitHub item. It may be private or missing. Paste the text instead."
        )?;
        setup.sources.push(source);
        setup.validate()?;
    }
    Ok(())
}

/// Distinct repositories linked in a text, in order of appearance.
pub(crate) fn github_links(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "<>()[]\"'`,".contains(c)) {
        let word = word.trim_end_matches(['.', '!', ':', ';']);
        if let Some(slug) = github_slug(word)
            && !found.contains(&slug)
        {
            found.push(slug);
        }
    }
    found
}

/// Anonymous reachability without the host's credentials, config or SSH key.
fn public(url: &str) -> bool {
    head(url).is_some()
}

/// Commit at a public repository's HEAD, asked without the host's credentials.
pub fn public_head(slug: &str) -> Result<String> {
    let known = github_slug(&format!("https://github.com/{slug}"));
    ensure!(
        known.is_some_and(|s| s.eq_ignore_ascii_case(slug)),
        "Invalid public GitHub name"
    );
    head(&github_url(slug)).context("Cannot resolve public HEAD")
}

fn head(url: &str) -> Option<String> {
    let empty = tempfile::tempdir().ok()?;
    let listing = anonymous(
        empty.path(),
        &["ls-remote", "--exit-code", "--", url, "HEAD"],
    )
    .ok()?;
    // The pattern also matches refs such as refs/remotes/origin/HEAD.
    let sha = listing.lines().find_map(|l| l.strip_suffix("\tHEAD"))?;
    (sha.len() == 40 && sha.bytes().all(|c| c.is_ascii_hexdigit())).then(|| sha.to_owned())
}

/// Git for public repositories, without the host's credentials, config or SSH key.
/// The empty folder is also its home: Git reads a login from ~/.netrc.
fn anonymous(empty: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    let file = if args.iter().any(|a| a.starts_with("file://")) {
        "always"
    } else {
        "never"
    };
    cmd.current_dir(empty)
        .env("HOME", empty)
        .env("USERPROFILE", empty)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ASKPASS", "/bin/false")
        .args([
            "-c",
            "credential.helper=",
            "-c",
            "http.followRedirects=false",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            &format!("protocol.file.allow={file}"),
            "-c",
            "http.lowSpeedLimit=1024",
            "-c",
            "http.lowSpeedTime=20",
        ])
        .args(args)
        .stdin(std::process::Stdio::null());
    let out = cmd.output()?;
    ensure!(
        out.status.success(),
        "Git failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

/// https URL of a GitHub repository. Tests redirect to local bare repositories.
/// The GitHub repository a source was added from, also for test redirects.
fn github_alias(remote: &str) -> Option<String> {
    github_slug(remote).or_else(|| {
        let dir = test_github()?;
        let rest = remote.strip_prefix(&format!("file://{dir}/"))?;
        github_slug(&format!("https://github.com/{rest}"))
    })
}

#[cfg(test)]
thread_local! {
    static TEST_GITHUB: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
fn github_url(slug: &str) -> String {
    #[cfg(test)]
    if let Some(dir) = TEST_GITHUB.with(|d| d.borrow().clone()) {
        return format!("file://{}/{slug}.git", dir.display());
    }
    match test_github() {
        Some(dir) => format!("file://{dir}/{slug}.git"),
        None => format!("https://github.com/{slug}.git"),
    }
}

/// Test redirect of GitHub to local repositories. Debug builds only: a release
/// never sends links elsewhere because of a stray environment variable.
fn test_github() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("GLADSHEIM_TEST_GITHUB")
        .ok()
        .filter(|d| !d.is_empty())
}

pub(crate) fn branch_of(path: &Path) -> Option<String> {
    // The short form of Git reads heads/NAME if a tag has the same name.
    let full = workspace::git(path, &["symbolic-ref", "--quiet", "HEAD"]).ok()?;
    full.strip_prefix("refs/heads/").map(str::to_owned)
}

/// `ask` runs the Git lookups, with or without the owner's settings.
fn plan(
    dir: &Path,
    name: &str,
    url: &str,
    branch: Option<String>,
    reserve_mib: u64,
    ask: fn(&Path, &[&str]) -> Result<String>,
) -> Result<Plan> {
    valid_name(name)?;
    valid_url(url)?;
    let empty = tempfile::tempdir()?;
    let cwd = empty.path();
    let access = |e: anyhow::Error| e.context(format!("No access to {url} from this host"));
    let branch = match branch {
        Some(b) => b,
        None => ask(cwd, &["ls-remote", "--symref", "--", url, "HEAD"])
            .map_err(access)?
            .lines()
            .find_map(|l| l.strip_prefix("ref: refs/heads/")?.strip_suffix("\tHEAD"))
            .context("Remote has no default branch. Name one with --branch")?
            .to_owned(),
    };
    valid_branch(&branch)?;
    remote(cwd, &["check-ref-format", "--branch", &branch]).context("Invalid branch name")?;
    let refname = format!("refs/heads/{branch}");
    let listing = ask(cwd, &["ls-remote", "--", url, &refname]).map_err(access)?;
    let revision = listing
        .lines()
        .find_map(|l| l.strip_suffix(&format!("\t{refname}")))
        .with_context(|| format!("Branch {branch} not found on {url}"))?
        .to_owned();
    let path = dir.join(name);
    ensure!(
        path.symlink_metadata().is_err(),
        "{} is in use. Choose another name",
        path.display()
    );
    let approval = digest(&json!([name, url, branch, revision, path, reserve_mib]));
    Ok(Plan {
        name: name.into(),
        url: url.into(),
        branch,
        revision,
        path,
        reserve_mib,
        approval,
    })
}

fn download(plan: &Plan, code: &str) -> Result<Entry> {
    ensure!(
        plan.approval == code,
        "This code does not match. It was mistyped or the remote changed. Preview again"
    );
    let parent = plan.path.parent().context("Missing parent")?;
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.recursive(true).create(parent)?;
    // A linked sources folder would write somewhere else than configured (R14).
    ensure!(
        parent.symlink_metadata()?.is_dir(),
        "{} is a link. Name the real sources folder in config.toml",
        parent.display()
    );
    sweep(parent);
    let needed = plan.reserve_mib.saturating_mul(1 << 20);
    let available = capacity::probe(parent, 1)?;
    if available < needed {
        return Err(capacity::Problem {
            host: capacity::hostname(),
            directory: parent.display().to_string(),
            kind: "space".into(),
            file: None,
            copies: 1,
            copy: None,
            estimate: Some(needed),
            available: Some(available),
        }
        .into());
    }
    let stage = tempfile::Builder::new()
        .prefix(".fetch-")
        .tempdir_in(parent)?;
    fs::write(stage.path().join(STAMP), b"")?;
    let dir = &stage.path().join("copy");
    fs::create_dir(dir)?;
    remote(
        dir,
        &[
            "clone",
            "--origin=origin",
            "--quiet",
            "--no-checkout",
            "--template=",
            "--single-branch",
            "--no-tags",
            "--branch",
            &plan.branch,
            "--",
            &plan.url,
            ".",
        ],
    )?;
    let head = workspace::resolve_commit(dir, "HEAD")?;
    ensure!(
        head == plan.revision,
        "Remote changed during download. Preview again"
    );
    capacity::check(dir, &head, parent, 1)?;
    workspace::git(dir, &["checkout", "--quiet", &plan.branch])?;
    workspace::verify(dir, &head).map_err(|e| capacity::failure(parent, 1, &e))?;
    fs::write(dir.join(".git").join(MARKER), &plan.url)?;
    github::publish(dir, &plan.path).context("Destination in use")?;
    drop(stage);
    Ok(Entry {
        name: plan.name.clone(),
        remote: Some(plan.url.clone()),
        branch: Some(plan.branch.clone()),
        path: plan.path.clone(),
        managed: true,
        head,
        pinned: None,
        work: None,
    })
}

/// A managed copy of this instance: in the sources folder its home is configured
/// with (H11), so a restored database elsewhere never manages this copy.
fn ours(sources: &Path, entry: &Entry) -> bool {
    // Literally this folder, with no link on the way to the copy (N18).
    !entry.managed
        || entry.path == sources.join(&entry.name)
            && sources.symlink_metadata().is_ok_and(|m| m.is_dir())
            && entry
                .path
                .symlink_metadata()
                .is_ok_and(|m| !m.file_type().is_symlink())
}

/// A managed copy is only changed or deleted with its marker and no local edits.
fn owned(sources: &Path, entry: &Entry) -> Result<()> {
    let dir = &entry.path;
    let shown = dir.display();
    ensure!(
        dir.symlink_metadata().is_ok(),
        "The copy {shown} is missing. Run gladsheim source remove {}, then add the source again",
        entry.name
    );
    ensure!(
        ours(sources, entry),
        "{shown} is outside this home's sources folder {}. Left untouched; add the source again here",
        sources.display()
    );
    ensure!(
        fs::read_to_string(dir.join(".git").join(MARKER)).ok() == entry.remote,
        "{shown} was not created by Gladsheim for this source. Left untouched"
    );
    let git = |args: &[&str]| workspace::git(dir, args);
    let branch = entry.branch.as_deref().context("Missing branch")?;
    let local = format!("refs/heads/{branch}");
    ensure!(
        git(&["symbolic-ref", "--quiet", "HEAD"])? == local && current_or_fetched(entry)?,
        "{shown} has local commits or a different branch. Left untouched"
    );
    let refs = git(&[
        "for-each-ref",
        "--format=%(objectname) %(refname)%(if)%(symref)%(then) %(symref)%(end)",
    ])?;
    let remote = entry.remote.as_deref().context("Missing remote")?;
    let kept: std::collections::HashSet<_> = refs
        .lines()
        .filter_map(|line| line.split_once(" refs/gladsheim/kept/"))
        .filter_map(|(sha, key)| (sha == key).then_some(sha))
        .collect();
    for line in refs.lines() {
        let (sha, name) = line.split_once(' ').context("Invalid Git reference")?;
        if let Some((name, target)) = name.split_once(' ') {
            ensure!(
                name == "refs/remotes/origin/HEAD" && target.starts_with("refs/remotes/origin/"),
                "{shown} has a local reference {name}. Left untouched"
            );
            continue;
        }
        if name == local || name.strip_prefix("refs/gladsheim/kept/") == Some(sha) {
            continue;
        }
        // A failed switch can leave a fetched branch without a saved entry.
        // A local reference under origin alone does not prove a fetch.
        ensure!(
            name.starts_with("refs/remotes/origin/")
                && (sha == entry.head
                    || kept.contains(sha)
                    || git(&["reflog", "show", "-1", "--format=%H %gs", name])?.starts_with(
                        &format!("{sha} fetch --quiet --no-tags -- {} ", without_user(remote))
                    )),
            "{shown} has a local reference {name}. Left untouched"
        );
    }
    workspace::check_status(dir, false)
        .with_context(|| format!("{shown} has local changes or ignored files. Left untouched"))?;
    // Hidden index states and further worktrees would lose work with the copy (H08).
    ensure!(
        git(&["ls-files", "-v"])?
            .lines()
            .all(|l| l.starts_with(|c: char| c.is_ascii_uppercase() && c != 'S')),
        "{shown} has files marked skip-worktree or assume-unchanged. Left untouched"
    );
    ensure!(
        git(&["worktree", "list", "--porcelain"])?
            .lines()
            .filter(|l| l.starts_with("worktree "))
            .count()
            == 1,
        "{shown} has further worktrees. Remove them first. Left untouched"
    );
    // The configured origin is the approved one, before any contact (H09); no
    // local URL rewrite or include changes the effective remote (N10).
    ensure!(
        git(&["config", "--get", "remote.origin.url"]).ok() == entry.remote
            && git(&["config", "--local", "--name-only", "--list"])?
                .lines()
                .all(|k| !k.starts_with("url.") && !k.starts_with("include")),
        "{shown} points to another remote. Left untouched"
    );
    // Every file on disk is a tracked file. Walked here, so local Git settings
    // (core.ignoreCase, excludes, caches) cannot hide own files from the check (R06).
    let listing = workspace::git_bytes(dir, &["ls-files", "-z"])?;
    let tracked: std::collections::HashSet<&[u8]> = listing.split(|b| *b == 0).collect();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(folder) = stack.pop() {
        for item in fs::read_dir(&folder)? {
            let item = item?;
            let path = item.path();
            if path == dir.join(".git") {
                continue;
            }
            if item.file_type()?.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path.strip_prefix(dir)?;
            let mut name = rel.as_os_str().as_encoded_bytes().to_vec();
            if cfg!(windows) {
                name.iter_mut()
                    .filter(|b| **b == b'\\')
                    .for_each(|b| *b = b'/');
            }
            ensure!(
                tracked.contains(&name[..]),
                "{shown} has an own file {} that Git does not track. Left untouched",
                rel.display()
            );
        }
    }
    // Git works on this very folder, not a tree elsewhere (N09).
    // Both sides canonical: Git may print C:/x where Rust gives \\?\C:\x (R15).
    let real = dir.canonicalize()?;
    let canonical = |p: String| PathBuf::from(p).canonicalize().ok();
    ensure!(
        canonical(git(&["rev-parse", "--show-toplevel"])?) == Some(real.clone())
            && canonical(git(&["rev-parse", "--absolute-git-dir"])?) == Some(real.join(".git")),
        "{shown} uses a work tree or Git folder elsewhere. Left untouched"
    );
    Ok(())
}

/// The URL as Git writes it into the fetch record: without the user name.
fn without_user(url: &str) -> String {
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), url),
    };
    match rest.split_once('@') {
        Some((user, host)) if !user.contains('/') => scheme + host,
        _ => url.into(),
    }
}

/// HEAD is the recorded commit, or a fast-forward of it to the fetched branch
/// whose result was not stored, e.g. after a crash. Update then records it.
fn current_or_fetched(entry: &Entry) -> Result<bool> {
    let dir = &entry.path;
    let head = workspace::resolve_commit(dir, "HEAD")?;
    if head == entry.head {
        return Ok(true);
    }
    let branch = entry.branch.as_deref().unwrap_or_default();
    let tracking = workspace::resolve_commit(dir, &format!("refs/remotes/origin/{branch}")).ok();
    Ok(tracking.as_deref() == Some(head.as_str())
        && workspace::git(dir, &["merge-base", "--is-ancestor", &entry.head, &head]).is_ok())
}

/// Leftovers of downloads or removals killed before they finished.
fn sweep(parent: &Path) {
    let Ok(dir) = fs::read_dir(parent) else {
        return;
    };
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86400);
    for item in dir.flatten() {
        let name = item.file_name();
        let name = name.to_string_lossy();
        // Only unregistered downloads this code made, with a plain stamp file (H08).
        // A `.remove-` folder may still hold a registered copy: the owner decides (N18).
        if name.starts_with(".fetch-")
            && item
                .path()
                .join(STAMP)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            && item
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t < old)
        {
            let _ = fs::remove_dir_all(item.path());
        }
    }
}

/// The commit of a tag at the remote. A copy holds no tags of its own.
fn tagged(entry: &Entry, tag: &str) -> Result<String> {
    let url = entry.remote.as_deref().context("Missing remote")?;
    let name = format!("refs/tags/{tag}");
    let peeled = format!("{name}^{{}}");
    let empty = tempfile::tempdir()?;
    let listing = remote(empty.path(), &["ls-remote", "--", url, &name, &peeled])
        .with_context(|| format!("No access to {url} from this host"))?;
    let at = |wanted: &str| {
        let mut lines = listing.lines().filter_map(|l| l.split_once('\t'));
        lines.find(|(_, name)| *name == wanted).map(|(sha, _)| sha)
    };
    let sha = at(&peeled).or_else(|| at(&name)).with_context(|| {
        format!(
            "{} has no commit, branch or tag {tag}. Update the source first if it is new",
            entry.name
        )
    })?;
    workspace::resolve_commit(&entry.path, sha)
        .with_context(|| format!("Tag {tag} is not in the copy. Update the source first"))
}

/// Fetch one branch of the approved remote into the copy and return its commit.
fn fetch(entry: &Entry, branch: &str) -> Result<String> {
    let dir = &entry.path;
    let url = entry.remote.as_deref().context("Missing remote")?;
    // The fetch goes where the owner's own Git setup sends this URL, never to a
    // target a rule inside the copy chose (R09). Same configuration as the fetch.
    let empty = tempfile::tempdir()?;
    ensure!(
        remote(dir, &["ls-remote", "--get-url", "--", url])?
            == remote(empty.path(), &["ls-remote", "--get-url", "--", url])?,
        "{} redirects {url} with a local Git rule. Left untouched",
        dir.display()
    );
    remote(
        dir,
        &[
            "fetch",
            "--quiet",
            "--no-tags",
            "--",
            url,
            &format!("+refs/heads/{branch}:refs/remotes/origin/{branch}"),
        ],
    )
    .with_context(|| format!("No access to {url} from this host"))?;
    workspace::resolve_commit(dir, "FETCH_HEAD")
}

/// Move the clean copy to another branch at its fetched commit. The only branch
/// is renamed, then moved: after every step the copy holds one clean branch,
/// which `leftover` recognizes if the process dies before the entry is stored.
fn switch_to(entry: &Entry, branch: &str, revision: &str) -> Result<()> {
    let dir = &entry.path;
    let from = entry.branch.as_deref().context("Missing branch")?;
    ensure!(
        fetch(entry, branch)? == revision,
        "Remote changed during download. Preview again"
    );
    // Earlier conversations and the pin keep their commits without the old branch.
    for sha in std::iter::once(&entry.head).chain(&entry.pinned) {
        workspace::git(
            dir,
            &["update-ref", &format!("refs/gladsheim/kept/{sha}"), sha],
        )?;
    }
    workspace::git(dir, &["branch", "-m", from, branch])?;
    // --keep never discards a local change; `owned` found none before.
    // ponytail: the upstream setting still names the old branch; nothing here reads it.
    workspace::git(dir, &["reset", "--quiet", "--keep", revision])?;
    Ok(())
}

/// The branch an interrupted switch left the copy on, checked as strictly as
/// `owned`. None when the copy sits clean on its recorded branch.
fn leftover(sources: &Path, entry: &Entry) -> Result<Option<String>> {
    let Err(refused) = owned(sources, entry) else {
        return Ok(None);
    };
    let dir = &entry.path;
    // No Git command in a folder that is not this home's marked copy.
    let marked = ours(sources, entry)
        && fs::read_to_string(dir.join(".git").join(MARKER)).ok() == entry.remote;
    let on = marked
        .then(|| branch_of(dir))
        .flatten()
        .filter(|on| Some(on) != entry.branch.as_ref());
    let (Some(on), Ok(head)) = (on, workspace::resolve_commit(dir, "HEAD")) else {
        return Err(refused);
    };
    // Only what `switch_to` leaves: the recorded commit or the fetched tip of that
    // branch. It fetches first, so a branch without a fetched tip is the owner's own.
    let fetched = workspace::resolve_commit(dir, &format!("refs/remotes/origin/{on}")).ok();
    if fetched.is_none_or(|tip| head != entry.head && head != tip) {
        return Err(refused);
    }
    owned(
        sources,
        &Entry {
            branch: Some(on.clone()),
            head,
            ..entry.clone()
        },
    )?;
    Ok(Some(on))
}

/// Put a copy an interrupted switch left behind back on its recorded branch.
fn restore(sources: &Path, entry: &Entry) -> Result<()> {
    if let Some(on) = leftover(sources, entry)? {
        let branch = entry.branch.as_deref().context("Missing branch")?;
        workspace::git(&entry.path, &["reset", "--quiet", "--keep", &entry.head])?;
        workspace::git(&entry.path, &["branch", "-m", &on, branch])?;
    }
    Ok(())
}

fn fast_forward(sources: &Path, entry: &Entry) -> Result<String> {
    owned(sources, entry)?;
    let branch = entry.branch.as_deref().context("Missing branch")?;
    let dir = &entry.path;
    let new = fetch(entry, branch)?;
    let current = workspace::resolve_commit(dir, "HEAD")?;
    if new == current {
        return Ok(new);
    }
    ensure!(
        workspace::git(dir, &["merge-base", "--is-ancestor", &current, &new]).is_ok(),
        "Remote branch {branch} was rewritten. No fast-forward possible. Remove and add the source again"
    );
    workspace::git(dir, &["merge", "--quiet", "--ff-only", &new])?;
    Ok(new)
}

/// Bind a test to the exact commit and permission.
pub fn test_preview(sources: &Path, db: &Connection, revision: &str) -> Result<Value> {
    ensure!(
        matches!(revision.len(), 40 | 64) && revision.bytes().all(|c| c.is_ascii_hexdigit()),
        "Expected a full commit"
    );
    test_policy(work_policy(sources, db, revision)?, revision)
}

fn work_source(sources: &Path, e: &Entry) -> bool {
    e.work.is_some()
        && ours(sources, e)
        && (!e.managed || fs::read_to_string(e.path.join(".git").join(MARKER)).ok() == e.remote)
        && workspace::check_root(&e.path).is_ok()
}

/// An edited snapshot belongs to the registered checkout that produced it.
/// The engine checks the same stamp against the retained commit before running it.
pub fn edited_test(
    entries: &[Entry],
    sources: &Path,
    repo: &Path,
    revision: &str,
) -> Result<Value> {
    let mut matches = entries
        .iter()
        .filter(|e| e.path == repo && work_source(sources, e))
        .filter_map(|e| e.work.as_ref().map(|w| w.policy(&e.name)));
    let policy = matches.next();
    ensure!(
        matches.next().is_none(),
        "Several permitted projects use this checkout"
    );
    test_policy(policy, revision)
}

fn test_policy(policy: Option<Value>, revision: &str) -> Result<Value> {
    let mut policy=policy
        .filter(|p|p["test"].as_array().is_some_and(|t|!t.is_empty()))
        .context("Grant a project test with gladsheim source allow NAME --profile PROFILE --profile REVIEWER -- COMMAND")?;
    policy["stamp"] = json!(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(revision, &policy))?)
    ));
    let mut scan = crate::secrets::Scan::default();
    let mut shown = |mut command: Value| {
        for arg in command.as_array_mut().into_iter().flatten() {
            scan.field("command", arg);
        }
        command
    };
    policy["command"] = shown(policy["test"].clone());
    let mut first = String::new();
    if policy["setup"].is_array() {
        policy["setup_command"] = shown(policy["setup"].clone());
        first = format!(
            "\nProject setup {} · runs first with the same rights and time limit",
            policy["setup_command"]
        );
    }
    policy["preview"] = json!(format!(
        "Project test at {revision} · {} · up to {} min · {}{first}",
        policy["command"],
        policy["test_minutes"],
        if policy["test_unsandboxed"] == true {
            "unsandboxed, with network and owner access"
        } else {
            "sandboxed"
        }
    ));
    Ok(policy)
}

/// The one project permitted for work that contains this commit.
pub fn work_policy(sources: &Path, db: &Connection, base: &str) -> Result<Option<Value>> {
    let found: Vec<_> = list(db)?
        .into_iter()
        .filter(|e| {
            work_source(sources, e)
                && crate::workspace::git(
                    &e.path,
                    &["cat-file", "-e", &format!("{base}^{{commit}}")],
                )
                .is_ok()
        })
        .collect();
    ensure!(
        found.len() <= 1,
        "Several permitted projects contain {base}. Revoke work on all but one"
    );
    Ok(found
        .first()
        .and_then(|e| e.work.as_ref().map(|w| w.policy(&e.name))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_public_issue_and_pull_urls() {
        let base = "https://github.com/Org/Tool";
        assert_eq!(
            issue_url(&format!("{base}/pull/3")).unwrap(),
            ("org/tool".into(), true, 3)
        );
        assert_eq!(
            issue_url(&format!("{base}/issues/12")).unwrap(),
            ("org/tool".into(), false, 12)
        );
        assert_eq!(
            issue_url("https://github.com/Org/.github/issues/3").unwrap(),
            ("org/.github".into(), false, 3)
        );
        assert_eq!(
            github_slug("git@github.com:acme/.github.git").as_deref(),
            Some("acme/.github")
        );
        for url in [
            "http://github.com/a/b/issues/1",
            "https://github.com@other/a/b/issues/1",
            "https://github.com/a/../issues/1",
            "https://github.com/a/./issues/1",
            "https://github.com/.a/b/issues/1",
            "https://github.com/a/b/issues/1?x",
            "https://github.com/a/b/pull/0",
            "https://github.com/a/b/pull/1#note",
            "https://github.com/a/b/tree/pull/1",
            "https://github.com/a/b/pull/1/",
            "https://github.com/a/b/issues/1 --config",
        ] {
            assert!(issue_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn issue_snapshot_has_stable_time() -> Result<()> {
        let issue = issue_text("org/tool", false, 1, 65536, |_| {
            Ok(json!({
                "title":"Crash","state":"open","comments":0,"updated_at":"2026-01-02T03:04:05Z"
            }))
        })?;
        assert!(
            issue
                .text
                .starts_with("Snapshot, last updated 2026-01-02T03:04:05Z\n")
        );
        Ok(())
    }

    #[test]
    fn pull_snapshot_quotes_comments_in_order_and_never_takes_a_patch() -> Result<()> {
        let get = |path: &str| {
            Ok(match path {
                "org/tool/pulls/3" => {
                    json!({"title":"Crash","state":"closed","merged":true,"body":"Details","user":{"login":"writer"},"comments":2,"changed_files":1})
                }
                "org/tool/pulls/3/files?per_page=100&page=1" => {
                    json!([{"filename":"tools/a.rs","additions":4,"deletions":1,"patch":"PRIVATE"}])
                }
                "org/tool/issues/3/comments?per_page=100&page=1" => json!([
                {"user":{"login":"reader"},"created_at":"2026-01-01","body":"First"},
                {"user":{"login":"writer"},"created_at":"2026-01-02","body":"Second"}]),
                _ => panic!("{path}"),
            })
        };
        let s = issue_text("org/tool", true, 3, 65536, get)?;
        assert_eq!(s.label, "org/tool#3");
        assert!(s.text.contains("Review comments are omitted"));
        assert!(s.text.contains("Crash · merged · writer\nDetails"));
        assert!(s.text.contains("tools/a.rs +4 -1"));
        assert!(!s.text.contains("PRIVATE"));
        assert!(
            s.text
                .contains("reader · 2026-01-01\nFirst\n\nwriter · 2026-01-02\nSecond")
        );
        let cut = issue_text("org/tool", false, 4, 150, |_| {
            Ok(json!({"title":"Title","state":"closed","comments":7,
            "body":format!("Keep this line\n{}","ä".repeat(300))}))
        })?;
        assert!(
            cut.text.len() <= 150
                && cut
                    .text
                    .contains("Keep this line\n[Omitted: 301 characters, 7 comments")
        );
        Ok(())
    }

    #[test]
    fn snapshot_drops_control_characters_and_says_so() -> Result<()> {
        let issue = issue_text("org/tool", false, 1, 65536, |_| {
            Ok(json!({"title":"Crash","state":"open","comments":0,
                "body":"\u{1b}[31merror\u{1b}[0m\r\n\tat main"}))
        })?;
        assert!(
            issue.text.contains("[31merror[0m\r\n\tat main\n"),
            "{:?}",
            issue.text
        );
        assert!(
            issue
                .text
                .ends_with("[Omitted: 2 characters, 0 comments, 0 files]\n")
        );
        meeting::Setup {
            sources: vec![issue],
            ..Default::default()
        }
        .validate()
    }

    #[test]
    fn snapshot_counts_files_and_comments_cut_at_the_limit() -> Result<()> {
        let get = |path: &str| {
            Ok(match path {
                "org/tool/pulls/3" => {
                    json!({"title":"Crash","state":"open","body":"","comments":9,"changed_files":9})
                }
                "org/tool/pulls/3/files?per_page=100&page=1" => (0..9)
                    .map(|n| json!({"filename":format!("src/{n}.rs"),"additions":1,"deletions":0}))
                    .collect(),
                _ => (0..9)
                    .map(|n| json!({"created_at":format!("day {n}"),"body":"First\nSecond"}))
                    .collect(),
            })
        };
        for limit in [180, 200, 260, 300, 340, 400] {
            let text = issue_text("org/tool", true, 3, limit, get)?.text;
            assert!(text.len() <= limit);
            let files = 9 - text.matches("src/").count();
            let comments = 9 - text.matches("unknown · day").count();
            assert!(
                text.contains(&format!("{comments} comments, {files} files]")),
                "{limit}: {text}"
            );
        }
        Ok(())
    }

    fn sh(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out);
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
    fn commit(dir: &Path, text: &str) -> String {
        fs::write(dir.join("f"), text).unwrap();
        sh(dir, &["add", "f"]);
        sh(dir, &["commit", "-qm", text]);
        sh(dir, &["rev-parse", "HEAD"])
    }
    struct World {
        _t: tempfile::TempDir,
        home: PathBuf,
        work: PathBuf,
        url: String,
        db: Connection,
    }
    fn world() -> World {
        let t = tempfile::tempdir().unwrap();
        let bare = t.path().join("origin.git");
        let work = t.path().join("work");
        let home = t.path().join("home");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&work).unwrap();
        sh(
            t.path(),
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "trunk",
                bare.to_str().unwrap(),
            ],
        );
        sh(&work, &["init", "-q", "-b", "trunk"]);
        commit(&work, "one");
        sh(&work, &["push", "-q", bare.to_str().unwrap(), "trunk"]);
        let db = crate::open(&home.join("state.sqlite3")).unwrap();
        World {
            url: format!("file://{}", bare.display()),
            _t: t,
            home,
            work,
            db,
        }
    }
    impl World {
        fn run(&self, op: Op) -> Result<Value> {
            run(
                &self.home.join("sources"),
                op,
                list(&self.db)?,
                |a| match a {
                    Action::SourceRecord {
                        entry,
                        kind,
                        previous,
                    } => record(&self.db, &entry, kind, previous.as_ref()).map(|_| Value::Null),
                    Action::SourceForget { previous } => {
                        forget(&self.db, &previous).map(|_| Value::Null)
                    }
                    _ => unreachable!(),
                },
            )
        }
        fn push(&self, text: &str) -> String {
            let c = commit(&self.work, text);
            sh(
                &self.work,
                &[
                    "push",
                    "-q",
                    "-f",
                    self.url.trim_start_matches("file://"),
                    "trunk",
                ],
            );
            c
        }
        fn add(&self) -> Result<Value> {
            let p = self.run(Op::Add {
                name: "g".into(),
                url: self.url.clone(),
                branch: None,
                reserve_mib: 1,
                approve: None,
            })?;
            let code = p["preview"]["approval"].as_str().unwrap().to_owned();
            self.run(Op::Add {
                name: "g".into(),
                url: self.url.clone(),
                branch: None,
                reserve_mib: 1,
                approve: Some(code),
            })
        }
        fn one(&self) -> Entry {
            list(&self.db).unwrap().remove(0)
        }
    }

    #[cfg(unix)]
    #[test]
    fn repository_registration_reports_checkout_changes() -> Result<()> {
        let w = world();
        commit(&w.work, "$Id: old $\n");
        fs::write(w.work.join(".gitattributes"), "f ident\n")?;
        sh(&w.work, &["add", ".gitattributes"]);
        sh(&w.work, &["commit", "-qm", "enable ident"]);
        sh(&w.work, &["push", "-q", &w.url, "trunk"]);
        let local = w.run(Op::Local {
            name: "mine".into(),
            path: w.work.clone(),
        });
        let remote = w.add();
        for result in [local, remote] {
            let message = result.unwrap_err().to_string();
            assert!(
                message.contains("checkout")
                    && message.contains("\"f\"")
                    && message.contains("attributes"),
                "{message}"
            );
        }
        assert!(list(&w.db)?.is_empty());
        assert!(!w.home.join("sources/g").exists());
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn add_update_pin_unpin_remove() -> Result<()> {
        let w = world();
        let first = sh(&w.work, &["rev-parse", "HEAD"]);
        let p = w.run(Op::Add {
            name: "g".into(),
            url: w.url.clone(),
            branch: None,
            reserve_mib: 1,
            approve: None,
        })?;
        assert_eq!(p["preview"]["branch"], "trunk");
        assert!(p["next"].as_str().unwrap().contains("--reserve-mib 1 "));
        assert_eq!(p["preview"]["revision"], first.as_str());
        assert!(list(&w.db)?.is_empty(), "preview must not record");
        assert!(!w.home.join("sources/g").exists(), "preview must not clone");
        assert!(
            w.run(Op::Add {
                name: "g".into(),
                url: w.url.clone(),
                branch: None,
                reserve_mib: 1,
                approve: Some("wrong".into())
            })
            .is_err()
        );
        w.add()?;
        let e = w.one();
        assert!(e.managed && e.head == first && e.path.join(".git").join(MARKER).is_file());
        assert!(w.add().is_err(), "duplicate name");

        assert_eq!(
            w.run(Op::Update { name: "G".into() })?["result"],
            "unchanged"
        );
        let second = w.push("two");
        w.run(Op::Pin {
            name: "g".into(),
            revision: first.clone(),
        })?;
        w.run(Op::Update { name: "g".into() })?;
        let e = w.one();
        assert_eq!(
            (e.head.as_str(), e.revision()),
            (second.as_str(), first.as_str())
        );
        assert_eq!(e.view()["newer"], true);
        w.run(Op::Unpin { name: "g".into() })?;
        assert_eq!(w.one().revision(), second);

        // A pin ahead of the branch: there is nothing newer.
        let mut ahead = w.one();
        ahead.pinned = Some(second.clone());
        ahead.head = first.clone();
        assert_eq!(ahead.view()["newer"], false);

        // Rewritten remote branch: no fast-forward, entry unchanged.
        sh(&w.work, &["reset", "-q", "--hard", &first]);
        w.push("other");
        assert!(
            w.run(Op::Update { name: "g".into() })
                .unwrap_err()
                .to_string()
                .contains("rewritten")
        );
        assert_eq!(w.one().head, second);

        // Local edits block update and removal.
        fs::write(w.one().path.join("f"), "edit")?;
        assert!(w.run(Op::Update { name: "g".into() }).is_err());
        assert!(
            w.run(Op::Remove {
                name: "g".into(),
                approve: None
            })
            .is_err()
        );
        sh(&w.one().path, &["checkout", "-q", "--", "f"]);

        let r = w.run(Op::Remove {
            name: "g".into(),
            approve: None,
        })?;
        assert_eq!(r["delete_copy"], true);
        let code = r["approval"].as_str().unwrap().to_owned();
        w.run(Op::Remove {
            name: "g".into(),
            approve: Some(code),
        })?;
        assert!(list(&w.db)?.is_empty() && !w.home.join("sources/g").exists());
        let kinds: Vec<String> =
            w.db.prepare("SELECT kind FROM source_events ORDER BY seq")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        assert_eq!(kinds, ["add", "pin", "update", "unpin", "remove"]);
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn remote_change_between_preview_and_approval_stops() -> Result<()> {
        let w = world();
        let p = w.run(Op::Add {
            name: "g".into(),
            url: w.url.clone(),
            branch: None,
            reserve_mib: 1,
            approve: None,
        })?;
        let code = p["preview"]["approval"].as_str().unwrap().to_owned();
        w.push("two");
        let err = w
            .run(Op::Add {
                name: "g".into(),
                url: w.url.clone(),
                branch: None,
                reserve_mib: 1,
                approve: Some(code),
            })
            .unwrap_err();
        assert!(err.to_string().contains("the remote changed"));
        assert!(list(&w.db)?.is_empty() && !w.home.join("sources/g").exists());
        Ok(())
    }

    /// Runs one test again in a process of its own with these settings. True in that process.
    #[cfg(unix)]
    fn alone(test: &str, env: &[(&str, &str)]) -> bool {
        const CHILD: &str = "GLADSHEIM_TEST_ALONE";
        if std::env::var_os(CHILD).is_some() {
            return true;
        }
        let out = Command::new(std::env::current_exe().unwrap())
            .args([&format!("sources::tests::{test}"), "--exact"])
            .env(CHILD, "1")
            .envs(env.iter().copied())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && text.contains("1 passed"),
            "{text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        false
    }

    #[test]
    #[cfg(unix)]
    fn local_edits_follow_the_owners_ignore_list() -> Result<()> {
        let home = tempfile::tempdir()?;
        let (config, list) = (home.path().join("config"), home.path().join("ignore"));
        fs::write(&list, ".idea/\n")?;
        fs::write(
            &config,
            format!("[core]\nexcludesFile = {}\n", list.display()),
        )?;
        if !alone(
            "local_edits_follow_the_owners_ignore_list",
            &[("GIT_CONFIG_GLOBAL", config.to_str().unwrap())],
        ) {
            return Ok(());
        }
        let repo = home.path().join("repo");
        fs::create_dir_all(repo.join(".idea"))?;
        workspace::git(&repo, &["init", "-q"])?;
        fs::write(repo.join(".idea/x"), "x")?;
        assert_eq!(workspace::local_edits(&repo)?, 0);
        fs::write(repo.join("new"), "x")?;
        assert_eq!(workspace::local_edits(&repo)?, 1);
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn push_urls_use_the_checkout_and_the_owners_settings() -> Result<()> {
        let home = tempfile::tempdir()?;
        let other = home.path().join(".git");
        workspace::git(home.path(), &["init", "-q"])?;
        workspace::git(home.path(), &["remote", "add", "origin", "other"])?;
        fs::write(
            home.path().join(".gitconfig"),
            "[url \"git@github.com:ana/\"]\n\tpushInsteadOf = https://github.com/acme/\n",
        )?;
        if !alone(
            "push_urls_use_the_checkout_and_the_owners_settings",
            &[
                ("HOME", home.path().to_str().unwrap()),
                ("GIT_DIR", other.to_str().unwrap()),
            ],
        ) {
            return Ok(());
        }
        let repo = tempfile::tempdir()?;
        workspace::git(repo.path(), &["init", "-q"])?;
        workspace::git(
            repo.path(),
            &["remote", "add", "origin", "https://github.com/acme/app"],
        )?;
        assert_eq!(
            workspace::push_urls(repo.path(), "origin")?,
            ["git@github.com:ana/app"]
        );
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn suggestions_ignore_the_owners_git_settings() -> Result<()> {
        // The owner's own setup sends every address to a place that does not answer.
        let home = tempfile::tempdir()?;
        fs::write(
            home.path().join(".gitconfig"),
            "[url \"file:///nowhere/\"]\n\tinsteadOf = file://\n",
        )?;
        let dir = home.path().to_str().unwrap();
        if !alone(
            "suggestions_ignore_the_owners_git_settings",
            &[("HOME", dir)],
        ) {
            return Ok(());
        }
        let w = world();
        let head = sh(&w.work, &["rev-parse", "HEAD"]);
        let gh = w._t.path().join("gh/org");
        fs::create_dir_all(&gh)?;
        std::os::unix::fs::symlink(w.url.trim_start_matches("file://"), gh.join("tool.git"))?;
        TEST_GITHUB.with(|d| *d.borrow_mut() = Some(w._t.path().join("gh")));
        let found = w.run(Op::Suggest {
            text: "https://github.com/org/tool".into(),
            taken: vec![],
            reserve_mib: 1,
        })?;
        let preview = &found["suggestions"][0]["preview"];
        assert_eq!(preview["branch"], "trunk", "{found}");
        assert_eq!(preview["revision"], head);
        // Adding it is the owner's decision and uses the owner's settings.
        let add = w.run(Op::Add {
            name: "tool".into(),
            url: preview["url"].as_str().unwrap().into(),
            branch: None,
            reserve_mib: 1,
            approve: None,
        });
        assert!(format!("{:#}", add.unwrap_err()).contains("No access"));
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn a_rewritten_branch_over_ssh_leaves_the_copy_removable() -> Result<()> {
        // Runs the remote command here instead of on another host.
        if !alone(
            "a_rewritten_branch_over_ssh_leaves_the_copy_removable",
            &[
                (
                    "GIT_SSH_COMMAND",
                    "f() { for a; do :; done; eval \"$a\"; }; f",
                ),
                ("GIT_SSH_VARIANT", "simple"),
            ],
        ) {
            return Ok(());
        }
        let mut w = world();
        let bare = w.url.trim_start_matches("file://").to_owned();
        w.url = format!("git@localhost:{bare}");
        w.add()?;
        sh(
            &w.work,
            &["commit", "-q", "--amend", "-m", "another history"],
        );
        w.push("two");
        let refused = w.run(Op::Update { name: "g".into() }).unwrap_err();
        assert!(format!("{refused:#}").contains("was rewritten"));
        let again = w.run(Op::Update { name: "g".into() }).unwrap_err();
        assert!(format!("{again:#}").contains("was rewritten"), "{again:#}");
        let shown = w.run(Op::Remove {
            name: "g".into(),
            approve: None,
        })?;
        w.run(Op::Remove {
            name: "g".into(),
            approve: Some(shown["approval"].as_str().unwrap().into()),
        })?;
        w.add()?;
        Ok(())
    }

    #[test]
    fn fetch_records_name_an_address_without_its_user() {
        for (url, shown) in [
            ("git@github.com:o/r.git", "github.com:o/r.git"),
            ("ssh://git@host:22/o/r", "ssh://host:22/o/r"),
            ("https://ana@host/o/r", "https://host/o/r"),
            ("https://host/o/r@2", "https://host/o/r@2"),
            ("file:///srv/a@b.git", "file:///srv/a@b.git"),
        ] {
            assert_eq!(without_user(url), shown);
        }
    }

    #[test]
    fn a_vanished_nested_checkout_passes_nothing_to_its_parent() -> Result<()> {
        let w = world();
        let parent = w._t.path();
        sh(parent, &["init", "-q", "-b", "outer"]);
        let outer = commit(parent, "outer");
        w.run(Op::Local {
            name: "lib".into(),
            path: w.work.clone(),
        })?;
        w.run(Op::Allow {
            name: "lib".into(),
            profiles: vec!["claude:sonnet:high".into()],
            reviewer: None,
            review_files: vec![],
            setup: None,
            test_minutes: 1,
            unsandboxed_test: true,
            test_read: vec![],
            gjallarhorn: None,
            test: vec!["true".into()],
        })?;
        let before = w.one();
        let policy = |sha: &str| work_policy(&w.home.join("sources"), &w.db, sha);
        assert!(policy(&before.head)?.is_some() && policy(&outer)?.is_none());
        fs::remove_dir_all(w.work.join(".git"))?;
        assert!(policy(&outer)?.is_none());
        for op in [
            Op::Update { name: "lib".into() },
            Op::Pin {
                name: "lib".into(),
                revision: "HEAD".into(),
            },
        ] {
            let refused = format!("{:#}", w.run(op).unwrap_err());
            assert!(refused.contains("no longer the root"), "{refused}");
        }
        assert_eq!(w.one(), before);
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn removal_keeps_a_copy_registered_under_another_name() -> Result<()> {
        let w = added();
        let path = w.one().path;
        w.run(Op::Local {
            name: "stable".into(),
            path: path.clone(),
        })?;
        let remove = |approve| {
            w.run(Op::Remove {
                name: "g".into(),
                approve,
            })
        };
        let preview = remove(None)?;
        assert_eq!(preview["delete_copy"], false);
        remove(Some(preview["approval"].as_str().unwrap().to_owned()))?;
        assert!(path.join(".git").is_dir());
        assert_eq!(w.one().name, "stable");
        Ok(())
    }

    #[test]
    fn local_checkout_is_only_read() -> Result<()> {
        let w = world();
        w.run(Op::Local {
            name: "mine".into(),
            path: w.work.clone(),
        })?;
        let e = w.one();
        assert!(!e.managed && e.remote.is_none());
        sh(&w.work, &["checkout", "-qb", "same"]);
        w.run(Op::Update {
            name: "mine".into(),
        })?;
        assert_eq!(w.one().branch.as_deref(), Some("same"));
        assert_eq!(w.one().head, e.head);
        sh(&w.work, &["checkout", "-qb", "feature/prüfung"]);
        let changed = commit(&w.work, "new branch");
        w.run(Op::Update {
            name: "mine".into(),
        })?;
        assert_eq!(w.one().branch.as_deref(), Some("feature/prüfung"));
        assert_eq!(w.one().head, changed);
        sh(&w.work, &["checkout", "--detach"]);
        w.run(Op::Update {
            name: "mine".into(),
        })?;
        assert!(w.one().branch.is_none());
        let next = commit(&w.work, "local");
        fs::write(w.work.join("scratch"), "x")?;
        assert_eq!(
            w.run(Op::Update {
                name: "mine".into()
            })?["source"]["head"],
            next.as_str()
        );
        let r = w.run(Op::Remove {
            name: "mine".into(),
            approve: None,
        })?;
        assert_eq!(r["delete_copy"], false);
        let code = r["approval"].as_str().unwrap().to_owned();
        w.run(Op::Remove {
            name: "mine".into(),
            approve: Some(code),
        })?;
        assert!(w.work.join("scratch").is_file() && w.work.join(".git").is_dir());
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn missing_access_and_bad_input_are_named() {
        let w = world();
        let gone = format!("{}-missing", w.url);
        let err = w
            .run(Op::Add {
                name: "g".into(),
                url: gone.clone(),
                branch: None,
                reserve_mib: 1,
                approve: None,
            })
            .unwrap_err();
        assert!(format!("{err:#}").contains("No access to"), "{err:#}");
        for (name, url) in [
            ("../x", w.url.as_str()),
            ("g", "--upload-pack=evil"),
            ("g", "ext::sh -c x"),
        ] {
            assert!(
                w.run(Op::Add {
                    name: name.into(),
                    url: url.into(),
                    branch: None,
                    reserve_mib: 1,
                    approve: None
                })
                .is_err()
            );
        }
        assert!(
            w.run(Op::Add {
                name: "g".into(),
                url: w.url.clone(),
                branch: Some("-x".into()),
                reserve_mib: 1,
                approve: None
            })
            .is_err()
        );
    }

    #[test]
    fn agent_scope_cannot_record() {
        let e = Entry {
            name: "g".into(),
            remote: None,
            branch: None,
            path: "/x".into(),
            managed: false,
            head: "a".repeat(40),
            pinned: None,
            work: None,
        };
        assert!(
            crate::check_actor(
                Some("job"),
                &Action::SourceRecord {
                    entry: e,
                    kind: Kind::Add,
                    previous: None
                }
            )
            .is_err()
        );
    }

    #[test]
    #[cfg(unix)]
    fn pin_keeps_the_existing_test_permission() -> Result<()> {
        let w = added();
        let cache = w.home.join("cache");
        fs::create_dir(&cache)?;
        let allow = || Op::Allow {
            name: "g".into(),
            profiles: vec!["codex:fixture:low".into()],
            reviewer: None,
            review_files: vec![],
            setup: None,
            test_minutes: 1,
            unsandboxed_test: false,
            test_read: vec![cache.display().to_string()],
            gjallarhorn: None,
            test: vec![],
        };
        w.run(allow())?;
        let _socket = std::os::unix::net::UnixListener::bind(cache.join("socket"))?;
        assert!(w.run(allow()).is_err());
        w.run(Op::Pin {
            name: "g".into(),
            revision: w.one().head,
        })?;
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn managed_clone_uses_origin() -> Result<()> {
        let home = tempfile::tempdir()?;
        fs::write(
            home.path().join(".gitconfig"),
            "[clone]\n defaultRemoteName = upstream\n",
        )?;
        if alone(
            "managed_clone_uses_origin",
            &[("HOME", home.path().to_str().unwrap())],
        ) {
            let w = added();
            w.run(Op::Update { name: "g".into() })?;
        }
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn removal_keeps_retained_submodules() -> Result<()> {
        let w = added();
        let remove = |approve| Op::Remove {
            name: "g".into(),
            approve,
        };
        let code = w.run(remove(None))?["approval"]
            .as_str()
            .unwrap()
            .to_owned();
        let module = w.one().path.join(".git/modules/local");
        sh(
            &w.work,
            &["clone", "-q", "--bare", ".", module.to_str().unwrap()],
        );
        sh(&module, &["branch", "unpublished"]);
        assert!(w.run(remove(Some(code))).is_err());
        assert!(w.run(remove(None)).is_err());
        assert_eq!(sh(&module, &["rev-parse", "unpublished"]), w.one().head);
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn switch_names_a_conflicting_tracking_ref() -> Result<()> {
        let w = added();
        let remote = Path::new(w.url.trim_start_matches("file://"));
        sh(remote, &["branch", "-m", "trunk", "trunk/next"]);
        let error = w.switch("trunk/next", None).unwrap_err();
        assert!(
            error.to_string().contains("refs/remotes/origin/trunk"),
            "{error}"
        );
        Ok(())
    }

    fn added() -> World {
        let w = world();
        w.add().unwrap();
        w
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn symbolic_refs_block_switch_and_removal() -> Result<()> {
        let w = added();
        w.side("next", "two");
        let dir = w.one().path;
        for alias in ["refs/heads/alias", "refs/remotes/origin/alias"] {
            sh(&dir, &["symbolic-ref", alias, "refs/heads/trunk"]);
            let remove = w.run(Op::Remove {
                name: "g".into(),
                approve: None,
            });
            for result in [w.switch("next", None), remove] {
                let error = result.unwrap_err().to_string();
                assert!(error.contains(alias), "{error}");
            }
            sh(&dir, &["symbolic-ref", "--delete", alias]);
        }
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn local_commits_branches_stash_and_ignored_files_block_changes() -> Result<()> {
        for case in [
            "commit",
            "branch",
            "stash",
            "tag",
            "custom",
            "tracking",
            "ignored",
            "detached",
            "worktree",
            "skip",
            "origin",
            "elsewhere",
            "rewrite",
            "case",
        ] {
            let w = added();
            let dir = w.one().path;
            match case {
                "commit" => {
                    commit(&dir, "local");
                }
                "branch" => {
                    sh(&dir, &["branch", "side"]);
                }
                "tag" | "custom" | "tracking" => {
                    let original = branch_of(&dir).unwrap();
                    sh(&dir, &["checkout", "-qb", "side"]);
                    let sha = commit(&dir, "local");
                    let name = match case {
                        "tag" => "refs/tags/saved",
                        "tracking" => "refs/remotes/origin/saved",
                        _ => "refs/archive/saved",
                    };
                    sh(&dir, &["update-ref", name, &sha]);
                    sh(&dir, &["checkout", "-q", &original]);
                    sh(&dir, &["branch", "-D", "side"]);
                }
                "stash" => {
                    fs::write(dir.join("f"), "x")?;
                    sh(&dir, &["stash", "-q"]);
                }
                "ignored" => {
                    fs::create_dir_all(dir.join(".git/info"))?;
                    fs::write(dir.join(".git/info/exclude"), ".env\n")?;
                    fs::write(dir.join(".env"), "secret")?;
                }
                // H08: a further worktree or a hidden index change; H09: another origin.
                "worktree" => {
                    let other = w.home.join("elsewhere");
                    sh(
                        &dir,
                        &["worktree", "add", "-q", "--detach", other.to_str().unwrap()],
                    );
                }
                "skip" => {
                    sh(&dir, &["update-index", "--skip-worktree", "f"]);
                    fs::write(dir.join("f"), "my edit")?;
                }
                "origin" => {
                    sh(
                        &dir,
                        &["remote", "set-url", "origin", "file:///elsewhere.git"],
                    );
                }
                // N09: an own edit hidden behind a clean work tree elsewhere.
                "elsewhere" => {
                    fs::write(dir.join("f"), "my edit")?;
                    let clean = w.home.join("clean");
                    fs::create_dir(&clean)?;
                    let tree = format!("--work-tree={}", clean.display());
                    sh(&dir, &[&tree, "checkout", "-f", "--", "."]);
                    sh(&dir, &["config", "core.worktree", clean.to_str().unwrap()]);
                }
                // N10: a local rewrite of the approved URL.
                "rewrite" => {
                    sh(
                        &dir,
                        &["config", "url.file:///elsewhere.git.insteadOf", &w.url],
                    );
                }
                // R06: a case rule hides an own file from git status.
                "case" => {
                    sh(&dir, &["config", "core.ignoreCase", "true"]);
                    fs::write(dir.join("F"), "my own file")?;
                }
                _ => {
                    sh(&dir, &["checkout", "-q", "--detach"]);
                }
            }
            w.push("two");
            assert!(w.run(Op::Update { name: "g".into() }).is_err(), "{case}");
            assert!(
                w.run(Op::Remove {
                    name: "g".into(),
                    approve: None
                })
                .is_err(),
                "{case}"
            );
            assert!(dir.is_dir(), "{case}");
        }
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn worktree_rule_cannot_redirect_the_fetch() -> Result<()> {
        // R09: a per-worktree insteadOf, invisible to `config --local`, sends the
        // fetch to another remote that holds a descendant.
        let w = added();
        let dir = w.one().path;
        let other = w.home.join("other.git");
        sh(
            &w.home.join("sources"),
            &[
                "clone",
                "-q",
                "--bare",
                w.url.trim_start_matches("file://"),
                other.to_str().unwrap(),
            ],
        );
        let c = commit(&w.work, "only elsewhere");
        sh(&w.work, &["push", "-q", other.to_str().unwrap(), "trunk"]);
        sh(&dir, &["config", "extensions.worktreeConfig", "true"]);
        let rule = format!("url.file://{}.insteadOf", other.display());
        sh(&dir, &["config", "--worktree", &rule, &w.url]);
        assert!(w.run(Op::Update { name: "g".into() }).is_err());
        assert_ne!(sh(&dir, &["rev-parse", "HEAD"]), c);
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn a_linked_sources_folder_gets_no_download() -> Result<()> {
        // R14: home B's sources folder links to home A's; nothing is written there.
        let w = world();
        let a = w.home.join("other-home-sources");
        fs::create_dir(&a)?;
        std::os::unix::fs::symlink(&a, w.home.join("sources"))?;
        assert!(w.add().is_err());
        assert_eq!(fs::read_dir(&a)?.count(), 0);
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn lost_answer_after_add_keeps_the_registered_copy() -> Result<()> {
        // M16: the engine stored the entry but the answer was lost.
        let w = world();
        let preview = w.run(Op::Add {
            name: "g".into(),
            url: w.url.clone(),
            branch: None,
            reserve_mib: 1,
            approve: None,
        })?;
        let code = preview["preview"]["approval"].as_str().unwrap().to_owned();
        let op = Op::Add {
            name: "g".into(),
            url: w.url.clone(),
            branch: None,
            reserve_mib: 1,
            approve: Some(code),
        };
        let result = run(&w.home.join("sources"), op, list(&w.db)?, |a| match a {
            Action::SourceRecord {
                entry,
                kind,
                previous,
            } => {
                record(&w.db, &entry, kind, previous.as_ref())?;
                anyhow::bail!("connection lost")
            }
            Action::SourceList => Ok(serde_json::to_value(list(&w.db)?)?),
            _ => unreachable!(),
        });
        assert!(result.is_err());
        assert!(w.one().path.is_dir(), "registered copy must stay");
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn another_home_and_unstamped_leftovers_are_left_alone() -> Result<()> {
        // H11: a restored database in another home never manages this copy.
        let w = added();
        let dir = w.one().path;
        let other = tempfile::tempdir()?;
        let remove = |approve| {
            run(
                other.path(),
                Op::Remove {
                    name: "g".into(),
                    approve,
                },
                list(&w.db)?,
                |_| Ok(Value::Null),
            )
        };
        // N18: the restored home may forget the entry, the copy stays.
        assert_eq!(remove(None)?["delete_copy"], false);
        assert!(work_policy(other.path(), &w.db, &w.one().head)?.is_none());
        assert!(dir.is_dir());
        // N18: a home whose sources folder links to this one is another home.
        let linked = tempfile::tempdir()?;
        std::os::unix::fs::symlink(dir.parent().unwrap(), linked.path().join("sources"))?;
        let mut moved = w.one();
        moved.path = linked.path().join("sources").join("g");
        assert!(!ours(&linked.path().join("sources"), &moved));
        // H08: an old leftover without the stamp is not swept.
        let parent = dir.parent().unwrap();
        let foreign = parent.join(".fetch-foreign");
        fs::create_dir(&foreign)?;
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86400);
        fs::File::open(&foreign)?.set_modified(old)?;
        sweep(parent);
        assert!(foreign.is_dir());
        fs::write(foreign.join(STAMP), b"")?;
        fs::File::open(&foreign)?.set_modified(old)?;
        sweep(parent);
        assert!(!foreign.exists());
        // N18: a stamp that is a link, or a removal that may hold a registered copy, stays.
        for (name, link) in [(".fetch-linked", true), (".remove-kept", false)] {
            let left = parent.join(name);
            fs::create_dir(&left)?;
            if link {
                std::os::unix::fs::symlink(dir.join("f"), left.join(STAMP))?;
            } else {
                fs::write(left.join(STAMP), b"")?;
            }
            fs::File::open(&left)?.set_modified(old)?;
            sweep(parent);
            assert!(left.is_dir(), "{name}");
        }
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn foreign_marker_and_vanished_copy() -> Result<()> {
        let w = added();
        let dir = w.one().path;
        fs::write(dir.join(".git").join(MARKER), "https://other.invalid/x")?;
        assert!(
            w.run(Op::Remove {
                name: "g".into(),
                approve: None
            })
            .is_err()
        );
        fs::remove_dir_all(&dir)?;
        let error = w.run(Op::Update { name: "g".into() }).unwrap_err();
        assert!(
            error.to_string().contains("gladsheim source remove g"),
            "{error}"
        );
        let r = w.run(Op::Remove {
            name: "g".into(),
            approve: None,
        })?;
        assert_eq!(r["delete_copy"], false);
        let code = r["approval"].as_str().unwrap().to_owned();
        w.run(Op::Remove {
            name: "g".into(),
            approve: Some(code),
        })?;
        assert!(list(&w.db)?.is_empty());
        w.add()?;
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn stale_entry_is_rejected_by_the_engine() -> Result<()> {
        let w = added();
        let stale = list(&w.db)?;
        let first = w.one().head;
        w.run(Op::Pin {
            name: "g".into(),
            revision: first,
        })?;
        w.push("two");
        let err = run(
            &w.home.join("sources"),
            Op::Update { name: "g".into() },
            stale,
            |a| match a {
                Action::SourceRecord {
                    entry,
                    kind,
                    previous,
                } => record(&w.db, &entry, kind, previous.as_ref()).map(|_| Value::Null),
                _ => unreachable!(),
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("changed meanwhile"), "{err:#}");
        assert!(w.one().pinned.is_some(), "pin survives");
        Ok(())
    }

    #[test]
    fn old_permissions_can_be_revoked_and_removed() -> Result<()> {
        let w = world();
        w.run(Op::Local {
            name: "mine".into(),
            path: w.work.clone(),
        })?;
        let mut old = serde_json::to_value(w.one())?;
        old["work"] = json!({"profiles":["codex:fixture:low"],"test":[],"test_minutes":1});
        let grant = || {
            w.db.execute("UPDATE sources SET entry=?", [old.to_string()])
        };
        grant()?;
        w.run(Op::Revoke {
            name: "mine".into(),
        })?;
        assert!(w.one().work.is_none());
        grant()?;
        forget(&w.db, &w.one())?;
        assert!(list(&w.db)?.is_empty());
        Ok(())
    }

    #[test]
    fn engine_rejects_malformed_entries() {
        let w = world();
        let good = Entry {
            name: "g".into(),
            remote: Some("https://example.invalid/x.git".into()),
            branch: Some("main".into()),
            path: w.home.join("sources/g"),
            managed: true,
            head: "a".repeat(40),
            pinned: None,
            work: None,
        };
        assert!(record(&w.db, &good, Kind::Add, None).is_ok());
        for bad in [
            Entry {
                name: "h".into(),
                path: w.work.clone(),
                ..good.clone()
            },
            Entry {
                name: "h".into(),
                path: w.home.join("sources/h"),
                branch: Some("a:b".into()),
                ..good.clone()
            },
            Entry {
                name: "h".into(),
                path: w.home.join("sources/h"),
                head: "zz".into(),
                ..good.clone()
            },
            Entry {
                name: "h".into(),
                path: w.home.join("sources/h"),
                remote: Some("https://u:t@h/x".into()),
                ..good.clone()
            },
        ] {
            assert!(record(&w.db, &bad, Kind::Add, None).is_err(), "{bad:?}");
        }
        assert!(record(&w.db, &good, Kind::Update, None).is_err());
    }

    #[test]
    fn urls_with_tokens_or_shell_characters_are_refused() {
        for url in [
            "https://user:token@github.com/o/r.git",
            "https://ghp_token@github.com/o/r.git",
            "https://github.com/o/r$(id)",
            "https://github.com/o/r`id`",
            "ssh://git@host/o/'r",
        ] {
            assert!(valid_url(url).is_err(), "{url}");
        }
        for url in [
            "https://github.com/o/r.git",
            "git@github.com:o/r.git",
            "ssh://git@host:22/o/r",
        ] {
            assert!(valid_url(url).is_ok(), "{url}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn unusual_file_names_leave_a_copy_usable() -> Result<()> {
        let w = world();
        for name in [" README.md", "system-systemd\\x2dcryptsetup.slice"] {
            fs::write(w.work.join(name), "x")?;
        }
        // Not UTF-8. macOS refuses such a name.
        #[cfg(target_os = "linux")]
        fs::write(
            w.work.join(
                <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"caf\xe9.txt"),
            ),
            "x",
        )?;
        sh(&w.work, &["add", "."]);
        w.push("names");
        w.add()?;
        assert_eq!(
            w.run(Op::Update { name: "g".into() })?["result"],
            "unchanged"
        );
        fs::write(w.one().path.join("README.md"), "own")?;
        assert!(w.run(Op::Update { name: "g".into() }).is_err());
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn a_pin_can_name_a_tag_of_the_remote() -> Result<()> {
        let w = world();
        let first = sh(&w.work, &["rev-parse", "HEAD"]);
        sh(&w.work, &["tag", "light"]);
        sh(&w.work, &["tag", "-a", "v1.0", "-m", "one"]);
        sh(&w.work, &["push", "-q", "--tags", &w.url]);
        w.push("two");
        w.add()?;
        let pin = |revision: &str| {
            w.run(Op::Pin {
                name: "g".into(),
                revision: revision.into(),
            })
        };
        for tag in ["light", "v1.0"] {
            pin(tag)?;
            assert_eq!(w.one().revision(), first);
            w.run(Op::Unpin { name: "g".into() })?;
        }
        let missing = pin("v9").unwrap_err().to_string();
        assert!(missing.contains("branch or tag v9"), "{missing}");
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn a_public_repository_is_asked_without_the_owners_home() -> Result<()> {
        let w = world();
        let head_ref = sh(&w.work, &["rev-parse", "HEAD"]);
        let bare = Path::new(w.url.trim_start_matches("file://"));
        sh(bare, &["update-ref", "refs/remotes/origin/HEAD", &head_ref]);
        assert_eq!(head(&w.url), Some(head_ref));
        let empty = tempfile::tempdir()?;
        let show = ["-c", "alias.home=!printf %s \"$HOME\"", "home"];
        assert_eq!(Path::new(&anonymous(empty.path(), &show)?), empty.path());
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn pin_outside_the_branch_and_missing_space() -> Result<()> {
        let w = added();
        let dir = w.one().path;
        sh(
            &dir,
            &["fetch", "-q", w.url.trim_start_matches("file://"), "trunk"],
        );
        let first = w.one().head;
        sh(&w.work, &["checkout", "-q", "-b", "side"]);
        let side = commit(&w.work, "side");
        sh(
            &w.work,
            &["push", "-q", w.url.trim_start_matches("file://"), "side"],
        );
        sh(
            &dir,
            &["fetch", "-q", w.url.trim_start_matches("file://"), "side"],
        );
        assert!(
            w.run(Op::Pin {
                name: "g".into(),
                revision: side
            })
            .is_err()
        );
        assert!(
            w.run(Op::Pin {
                name: "g".into(),
                revision: first
            })
            .is_ok()
        );
        let p = w.run(Op::Add {
            name: "big".into(),
            url: w.url.clone(),
            branch: None,
            reserve_mib: u64::MAX >> 21,
            approve: None,
        })?;
        let code = p["preview"]["approval"].as_str().unwrap().to_owned();
        let err = w
            .run(Op::Add {
                name: "big".into(),
                url: w.url.clone(),
                branch: None,
                reserve_mib: u64::MAX >> 21,
                approve: Some(code),
            })
            .unwrap_err();
        assert!(err.is::<capacity::Problem>(), "{err:#}");
        assert!(!w.home.join("sources/big").exists());
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn links_become_suggestions() -> Result<()> {
        assert_eq!(
            github_slug("https://github.com/Org/Tool/pull/5").as_deref(),
            Some("org/tool")
        );
        assert_eq!(
            github_slug("git@github.com:org/tool.git").as_deref(),
            Some("org/tool")
        );
        assert_eq!(github_slug("https://gitlab.com/org/tool"), None);
        assert_eq!(
            github_links(
                "see <https://github.com/org/tool/blob/main/x.rs>, https://github.com/org/tool and https://github.com/o/r."
            ),
            ["org/tool", "o/r"]
        );
        let w = world();
        let gh = w._t.path().join("gh/org");
        fs::create_dir_all(&gh)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(w.url.trim_start_matches("file://"), gh.join("tool.git"))?;
        TEST_GITHUB.with(|d| *d.borrow_mut() = Some(w._t.path().join("gh")));
        let text = "Prüft https://github.com/org/tool/pull/3 und https://github.com/org/missing";
        let suggest = |entries| {
            run(
                &w.home.join("sources"),
                Op::Suggest {
                    text: text.into(),
                    taken: vec!["tool".into()],
                    reserve_mib: 1,
                },
                entries,
                |_| anyhow::bail!("suggest stores nothing"),
            )
        };
        let r = suggest(list(&w.db)?)?;
        let s = r["suggestions"].as_array().unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0]["name"], "tool-2", "taken names are avoided");
        assert!(s[0]["preview"]["approval"].is_string());
        assert!(
            s[1]["error"]
                .as_str()
                .unwrap()
                .contains("not publicly reachable")
        );
        // The previewed code downloads exactly the previewed commit.
        let p = &s[0]["preview"];
        let added = w.run(Op::Add {
            name: "tool-2".into(),
            url: p["url"].as_str().unwrap().into(),
            branch: Some(p["branch"].as_str().unwrap().into()),
            reserve_mib: 1,
            approve: Some(p["approval"].as_str().unwrap().into()),
        })?;
        assert_eq!(added["result"], "add");
        // Known repositories are named, not offered again.
        let again = suggest(list(&w.db)?)?;
        assert_eq!(again["suggestions"][0]["source"], "tool-2");
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn lost_answer_after_forget_deletes_the_copy() -> Result<()> {
        let w = added();
        let path = w.one().path;
        let code = w.run(Op::Remove {
            name: "g".into(),
            approve: None,
        })?["approval"]
            .as_str()
            .unwrap()
            .to_owned();
        let db = &w.db;
        let r = run(
            &w.home.join("sources"),
            Op::Remove {
                name: "g".into(),
                approve: Some(code),
            },
            list(db)?,
            |a| match a {
                Action::SourceForget { previous } => {
                    forget(db, &previous)?;
                    anyhow::bail!("answer lost")
                }
                Action::SourceList => Ok(json!(list(db)?)),
                _ => anyhow::bail!("unexpected"),
            },
        )?;
        assert_eq!(r["deleted_copy"], true);
        assert!(!path.exists() && list(db)?.is_empty());
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn update_lost_after_merge_recovers() -> Result<()> {
        let w = added();
        let second = w.push("two");
        let crash = run(
            &w.home.join("sources"),
            Op::Update { name: "g".into() },
            list(&w.db)?,
            |_| anyhow::bail!("engine gone"),
        );
        assert!(crash.is_err());
        assert_ne!(w.one().head, second);
        // Simulate a kill between merge and store: the copy moved on, the entry did not.
        workspace::git(
            &w.one().path,
            &["merge", "--quiet", "--ff-only", "origin/trunk"],
        )?;
        assert_eq!(w.run(Op::Update { name: "g".into() })?["result"], "update");
        assert_eq!(w.one().head, second);
        let r = w.run(Op::Remove {
            name: "g".into(),
            approve: None,
        })?;
        let code = r["approval"].as_str().unwrap().to_owned();
        let failed = run(
            &w.home.join("sources"),
            Op::Remove {
                name: "g".into(),
                approve: Some(code),
            },
            list(&w.db)?,
            |_| anyhow::bail!("engine gone"),
        );
        assert!(
            failed.is_err() && w.one().path.join(".git").is_dir(),
            "copy restored"
        );
        Ok(())
    }

    impl World {
        /// A second remote branch with one commit of its own on top of trunk.
        fn side(&self, branch: &str, text: &str) -> String {
            let known = sh(&self.work, &["branch", "--list", branch]);
            let create = if known.is_empty() { "-b" } else { "-q" };
            sh(&self.work, &["checkout", "-q", create, branch]);
            let c = commit(&self.work, text);
            sh(
                &self.work,
                &[
                    "push",
                    "-q",
                    "-f",
                    self.url.trim_start_matches("file://"),
                    branch,
                ],
            );
            sh(&self.work, &["checkout", "-q", "trunk"]);
            c
        }
        fn switch(&self, branch: &str, approve: Option<String>) -> Result<Value> {
            self.run(Op::Switch {
                name: "g".into(),
                branch: branch.into(),
                approve,
            })
        }
        fn at(&self) -> (String, String) {
            let dir = self.one().path;
            (
                sh(&dir, &["symbolic-ref", "--short", "HEAD"]),
                sh(&dir, &["rev-parse", "HEAD"]),
            )
        }
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn setup_is_part_of_the_approved_test() -> Result<()> {
        let w = added();
        let allow = |setup: Option<&str>| {
            w.run(Op::Allow {
                name: "g".into(),
                profiles: vec!["codex:gpt-6.3-astra:high".into()],
                reviewer: None,
                review_files: vec![],
                setup: setup.map(String::from),
                test_minutes: 5,
                unsandboxed_test: false,
                test_read: vec![],
                gjallarhorn: None,
                test: vec!["npm".into(), "test".into()],
            })
        };
        let head = w.one().head;
        let preview = || test_preview(&w.home.join("sources"), &w.db, &head);
        allow(None)?;
        let plain = preview()?;
        assert!(plain.get("setup").is_none());
        assert!(!plain["preview"].as_str().unwrap().contains("setup"));
        allow(Some("npm  ci --offline"))?;
        let first = preview()?;
        assert_eq!(first["setup"], json!(["npm", "ci", "--offline"]));
        let text = first["preview"].as_str().unwrap();
        assert!(text.contains(r#"Project setup ["npm","ci","--offline"]"#));
        allow(Some("npm ci"))?;
        let second = preview()?;
        assert!(first["stamp"] != plain["stamp"] && first["stamp"] != second["stamp"]);
        let refused = allow(Some("sh -c 'npm ci'")).unwrap_err().to_string();
        assert!(refused.contains("without quotes"));
        assert!(allow(Some(&"a ".repeat(33))).is_err());
        assert_eq!(preview()?["stamp"], second["stamp"]);
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn switch_keeps_pin_permission_and_earlier_conversations() -> Result<()> {
        let mut w = added();
        let first = w.one().head;
        let second = w.push("two");
        w.run(Op::Update { name: "g".into() })?;
        w.run(Op::Pin {
            name: "g".into(),
            revision: first.clone(),
        })?;
        w.run(Op::Allow {
            name: "g".into(),
            profiles: vec!["codex:gpt-6.3-astra:high".into()],
            reviewer: None,
            review_files: vec!["core=codex:gpt-6.3-astra:high".into()],
            setup: None,
            test_minutes: 15,
            unsandboxed_test: false,
            test_read: vec![],
            gjallarhorn: None,
            test: vec![],
        })?;
        let rules = json!(["core=codex:gpt-6.3-astra:high"]);
        assert_eq!(
            w.run(Op::List)?["sources"][0]["work"]["review_files"],
            rules
        );
        assert_eq!(
            work_policy(&w.home.join("sources"), &w.db, &first)?.unwrap()["review_files"],
            rules
        );
        // An earlier conversation about the old branch tip.
        let copy = w.one().path;
        let rooms = w.home.join("rooms");
        fs::create_dir_all(&rooms)?;
        let room = crate::apply(
            &mut w.db,
            Action::ProjectChat {
                test: None,
                test_sources: None,
                setup: None,
                question: "discuss".into(),
                repo: copy.clone(),
                revision: second.clone(),
                base: None,
                root: Some(rooms.clone()),
                budget: 7,
                seconds: 3600,
                order: crate::Order::RoundRobin,
            },
        )?["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let third = w.side("next", "three");
        let before = w.one();

        let p = w.switch("next", None)?;
        let preview = &p["preview"];
        assert_eq!(
            (&preview["from"], &preview["branch"], &preview["revision"]),
            (&json!("trunk"), &json!("next"), &json!(third))
        );
        assert_eq!(preview["pinned"], first.as_str());
        assert_eq!(preview["effective"], first.as_str());
        let text = preview["summary"].as_str().unwrap();
        assert!(text.contains("Pin") && text.contains("work permission stays"));
        assert_eq!(w.one(), before, "preview must not record");
        assert_eq!(
            w.at(),
            ("trunk".into(), second.clone()),
            "preview must not switch"
        );
        assert!(
            w.switch("next", Some("wrong".into())).is_err() && w.one() == before,
            "a wrong code switches nothing"
        );

        let code = preview["approval"].as_str().unwrap().to_owned();
        let done = w.switch("next", Some(code.clone()))?;
        assert_eq!(done["result"], "switch");
        assert_eq!(done["pin_on_branch"], true);
        let e = w.one();
        assert_eq!(
            e,
            Entry {
                branch: Some("next".into()),
                head: third.clone(),
                ..before.clone()
            },
            "only branch and commit change"
        );
        assert_eq!(e.revision(), first, "the pin still decides");
        assert!(e.work.is_some());
        assert_eq!(w.at(), ("next".into(), third.clone()));
        assert_eq!(fs::read_to_string(copy.join("f"))?, "three");
        assert!(w.switch("next", Some(code)).is_err(), "a code is spent");

        // The earlier conversation still finds its source and its commit, even
        // after Git dropped everything unreachable.
        sh(&copy, &["update-ref", "-d", "refs/remotes/origin/trunk"]);
        sh(&copy, &["reflog", "expire", "--expire=now", "--all"]);
        sh(&copy, &["gc", "-q", "--prune=now"]);
        let pins = std::collections::BTreeMap::from([(
            "g".to_owned(),
            crate::project::Pin {
                path: copy.clone(),
                revision: second.clone(),
            },
        )]);
        assert!(matches!(
            crate::project::resolve(&w.db, &room, &pins)?,
            crate::project::Match::Found { .. }
        ));
        let (sha, _copies) = workspace::prepare(&copy, &second, Some(&rooms), 1)?;
        assert_eq!(sha, second);
        workspace::resolve_commit(&copy, &first)?;

        // The switched source updates, pins and switches back like any other.
        let fourth = w.side("next", "four");
        assert_eq!(w.run(Op::Update { name: "g".into() })?["result"], "update");
        assert_eq!(w.one().head, fourth);
        let back = w.switch("trunk", None)?["preview"]["approval"]
            .as_str()
            .unwrap()
            .to_owned();
        w.switch("trunk", Some(back))?;
        assert_eq!(w.at(), ("trunk".into(), second));
        w.run(Op::Unpin { name: "g".into() })?;
        w.run(Op::Remove {
            name: "g".into(),
            approve: None,
        })?;
        let kinds: Vec<String> =
            w.db.prepare("SELECT kind FROM source_events WHERE kind='switch'")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        assert_eq!(kinds.len(), 2);
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn switch_preview_expires_with_the_remote_and_never_touches_local_work() -> Result<()> {
        let w = added();
        let first = w.one().head;
        w.side("next", "three");
        let before = w.one();
        let code = w.switch("next", None)?["preview"]["approval"]
            .as_str()
            .unwrap()
            .to_owned();
        // The remote branch moves after the preview.
        let newer = w.side("next", "four");
        let err = w.switch("next", Some(code)).unwrap_err().to_string();
        assert!(err.contains("Preview again"), "{err}");
        assert_eq!((w.one(), w.at()), (before.clone(), ("trunk".into(), first)));

        // A pin set after the preview makes it invalid too.
        let code = w.switch("next", None)?["preview"]["approval"]
            .as_str()
            .unwrap()
            .to_owned();
        w.run(Op::Pin {
            name: "g".into(),
            revision: before.head.clone(),
        })?;
        assert!(w.switch("next", Some(code)).is_err());
        w.run(Op::Unpin { name: "g".into() })?;

        // Local work in the copy: named, left alone, in preview and approval.
        let copy = before.path.clone();
        for case in ["edit", "untracked", "commit", "stash"] {
            let code = w.switch("next", None)?["preview"]["approval"]
                .as_str()
                .unwrap()
                .to_owned();
            match case {
                "edit" => fs::write(copy.join("f"), "mine")?,
                "untracked" => fs::write(copy.join("notes"), "mine")?,
                "commit" => {
                    commit(&copy, "mine");
                }
                _ => {
                    fs::write(copy.join("f"), "mine")?;
                    sh(&copy, &["stash", "-q"]);
                }
            }
            let state = (
                w.at(),
                sh(&copy, &["status", "--porcelain"]),
                sh(&copy, &["stash", "list"]),
            );
            for approve in [None, Some(code)] {
                let err = w.switch("next", approve).unwrap_err().to_string();
                assert!(err.contains("Left untouched"), "{case}: {err}");
            }
            assert_eq!(
                state,
                (
                    w.at(),
                    sh(&copy, &["status", "--porcelain"]),
                    sh(&copy, &["stash", "list"])
                ),
                "{case}"
            );
            assert_eq!(w.one(), before, "{case}");
            match case {
                "edit" => {
                    sh(&copy, &["checkout", "-q", "--", "f"]);
                }
                "untracked" => fs::remove_file(copy.join("notes"))?,
                "commit" => {
                    sh(&copy, &["reset", "-q", "--hard", &before.head]);
                }
                _ => {
                    sh(&copy, &["stash", "drop", "-q"]);
                }
            }
        }

        // Named refusals.
        let err = |r: Result<Value>| format!("{:#}", r.unwrap_err());
        assert!(err(w.switch("missing", None)).contains("not found"));
        assert!(err(w.switch("trunk", None)).contains("already on branch"));
        assert!(w.switch("-x", None).is_err());
        w.run(Op::Local {
            name: "mine".into(),
            path: w.work.clone(),
        })?;
        assert!(
            err(w.run(Op::Switch {
                name: "mine".into(),
                branch: "next".into(),
                approve: None
            }))
            .contains("only read")
        );
        assert_eq!(sh(&w.work, &["symbolic-ref", "--short", "HEAD"]), "trunk");
        // The engine refuses a switch that would drop the pin.
        let mut forged = before.clone();
        forged.branch = Some("next".into());
        forged.pinned = Some(newer);
        assert!(record(&w.db, &forged, Kind::Switch, Some(&before)).is_err());
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn a_branch_the_owner_renamed_is_no_interrupted_switch() -> Result<()> {
        let w = added();
        let head = w.one().head;
        sh(&w.one().path, &["branch", "-m", "trunk", "mine"]);
        let error = w.run(Op::Update { name: "g".into() }).unwrap_err();
        assert!(error.to_string().contains("different branch"), "{error}");
        assert_eq!(w.at(), ("mine".into(), head));
        Ok(())
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn failed_or_interrupted_switch_returns_to_the_recorded_branch() -> Result<()> {
        let w = added();
        let first = w.one().head;
        let third = w.side("next", "three");
        let before = w.one();
        let code = w.switch("next", None)?["preview"]["approval"]
            .as_str()
            .unwrap()
            .to_owned();
        let op = || Op::Switch {
            name: "g".into(),
            branch: "next".into(),
            approve: Some(code.clone()),
        };
        // The engine refuses the entry and says so: the copy goes back.
        let refused = run(&w.home.join("sources"), op(), list(&w.db)?, |a| match a {
            Action::SourceList => Ok(json!(list(&w.db)?)),
            _ => anyhow::bail!("engine refused"),
        });
        assert!(refused.is_err());
        assert_eq!(w.at(), ("trunk".into(), first.clone()));
        assert_eq!(w.one(), before);
        assert_eq!(
            w.run(Op::Update { name: "g".into() })?["result"],
            "unchanged"
        );

        // The engine is gone before it answers: the copy stays on the new branch,
        // the entry on the old one. The next update or switch puts it back.
        for heal in ["update", "switch"] {
            let lost = run(&w.home.join("sources"), op(), list(&w.db)?, |_| {
                anyhow::bail!("engine gone")
            });
            assert!(lost.is_err());
            assert_eq!(w.at(), ("next".into(), third.clone()));
            assert_eq!(w.one(), before);
            if heal == "update" {
                assert_eq!(
                    w.run(Op::Update { name: "g".into() })?["result"],
                    "unchanged"
                );
                assert_eq!(w.at(), ("trunk".into(), first.clone()));
            } else {
                // Own work on the leftover branch is never rolled back.
                let copy = before.path.clone();
                fs::write(copy.join("f"), "mine")?;
                assert!(w.run(Op::Update { name: "g".into() }).is_err());
                assert_eq!(fs::read_to_string(copy.join("f"))?, "mine");
                sh(&copy, &["checkout", "-q", "--", "f"]);
                w.run(op())?;
                assert_eq!(w.at(), ("next".into(), third.clone()));
                assert_eq!(w.one().branch.as_deref(), Some("next"));
            }
        }
        Ok(())
    }
}
