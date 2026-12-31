//! Take accepted work into a local project. After the owner's `work accept`,
//! exactly the content of that commit can become a new, named branch of a
//! registered local checkout, as one commit with the owner's author and message:
//! previewed first, then approved on its own. Nothing is checked out, merged,
//! pushed or overwritten, and no existing branch moves.
//! Git work runs in the owner's process. The engine names the accepted commit
//! and keeps the record. Contract for the surfaces: docs/development/git-handover.md.
use super::*;
use sources::Entry;
use workspace::check_root;

/// The accepted assignment of a room, as the engine holds it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Accepted {
    pub room: String,
    pub ticket: String,
    pub stamp: String,
    pub base: String,
    /// The commit the owner accepted. Nothing else is ever adopted.
    pub revision: String,
    /// Retained private checkout at that commit, empty after quarantine or expiry.
    pub checkout: PathBuf,
    pub task: String,
    #[serde(default)]
    pub evidence: Vec<(String, String)>,
    pub acceptance_reason: Option<String>,
    pub adopted: Vec<Record>,
}

/// One adoption, kept with the assignment.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Record {
    pub ticket: String,
    pub stamp: String,
    /// The reviewed commit the owner accepted.
    pub revision: String,
    /// The commit on the branch: the same content with the owner's author and
    /// message. None if an earlier version put the reviewed commit itself there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub source: String,
    pub branch: String,
    /// Branch the work is meant for, None for a detached checkout.
    pub onto: Option<String>,
    pub state: State,
}

impl Record {
    /// What the adopted branch has to name.
    fn commit(&self) -> &str {
        self.commit.as_deref().unwrap_or(&self.revision)
    }
}

/// How the accepted commit relates to the branch it is meant for.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// The target has nothing the accepted commit lacks.
    Current,
    /// The target moved on; a merge shows no textual conflict.
    Advanced,
    /// The target moved on and a merge conflicts.
    Conflict,
}

#[derive(clap::Subcommand, Serialize, Deserialize, Clone, Debug)]
pub enum Op {
    /// Preview taking the accepted work into a new branch of a registered local
    /// checkout, as one commit with your author and message and exactly the reviewed
    /// content. Repeat with --approve CODE to create the branch. Nothing is checked
    /// out, merged or pushed.
    Branch {
        /// Room of the accepted assignment.
        id: String,
        /// The accepted commit in full. Defaults to it; the preview shows it.
        #[arg(long)]
        revision: Option<String>,
        /// A checkout registered with `source local`. Defaults to the only one
        /// that contains the commit the work started from.
        #[arg(long)]
        source: Option<String>,
        /// Name of the new branch. Defaults to accepted-COMMIT.
        #[arg(long)]
        branch: Option<String>,
        /// Branch the work is meant for. Defaults to the one checked out there.
        #[arg(long)]
        onto: Option<String>,
        /// Author and committer of the commit as "Name <address>". Defaults to
        /// user.name and user.email of that checkout.
        #[arg(long)]
        author: Option<String>,
        /// Commit message. Defaults to the first line of the assignment.
        #[arg(long)]
        message: Option<String>,
        /// An earlier accepted assignment of this room instead of the latest.
        #[arg(long)]
        ticket: Option<String>,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Prepare the push and pull request for an adopted branch as commands for a
    /// person. The pull request includes the accepted tests, reviews and owner answers.
    /// Gladsheim runs none of them and contacts no remote.
    Handover {
        id: String,
        /// Defaults to the latest adoption of this work.
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long, default_value = "origin")]
        remote: String,
        #[arg(long)]
        ticket: Option<String>,
    },
    /// What a surface can offer for the accepted work of a room: its commit, the
    /// checkouts that fit, a branch name and earlier adoptions. Changes nothing.
    Offer {
        id: String,
        #[arg(long)]
        ticket: Option<String>,
    },
}

/// Engine side: the accepted assignment of a room, the latest or the named one.
pub(crate) fn accepted(db: &Connection, room: &str, ticket: Option<&str>) -> Result<Accepted> {
    use rusqlite::OptionalExtension;
    let row: Option<(String, String, String, String)> = db
        .query_row(
            "SELECT ticket,plan,stamp,result FROM work_orders
             WHERE review=?1 AND state='accepted' AND (?2 IS NULL OR ticket=?2)
             ORDER BY rowid DESC LIMIT 1",
            params![room, ticket],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (ticket, plan, stamp, result) = row.context(
        "No accepted work here. Accept a reviewed revision first: gladsheim work ROOM accept REVISION STAMP",
    )?;
    let plan: Value = serde_json::from_str(&plan)?;
    let result: Value = serde_json::from_str(&result)?;
    let field = |v: &Value| {
        v.as_str()
            .map(str::to_owned)
            .context("invalid assignment data")
    };
    Ok(Accepted {
        room: room.into(),
        ticket,
        stamp,
        base: field(crate::work::review_base(&plan))?,
        revision: field(&result["accepted"])?,
        acceptance_reason: result["acceptance_reason"].as_str().map(String::from),
        checkout: result["checkout"].as_str().unwrap_or_default().into(),
        evidence: evidence(&plan, &result),
        task: plan["task"].as_str().unwrap_or_default().into(),
        adopted: match &result["adopted"] {
            Value::Null => vec![],
            list => serde_json::from_value(list.clone())?,
        },
    })
}

/// Engine side: keep an adoption with its assignment. Only the accepted commit
/// of an unchanged mandate is recorded; a repeated call after a lost answer is fine.
pub(crate) fn record(db: &Connection, room: &str, rec: &Record) -> Result<()> {
    let work = accepted(db, room, Some(&rec.ticket))?;
    ensure!(
        work.stamp == rec.stamp && work.revision == rec.revision,
        "Acceptance covers only {}. Submit any other revision for a new review",
        work.revision
    );
    sources::valid_name(&rec.source)?;
    sources::valid_branch(&rec.branch)?;
    if let Some(onto) = &rec.onto {
        sources::local_branch(onto)?;
    }
    ensure!(
        rec.commit().len() == rec.revision.len()
            && rec.commit().bytes().all(|c| c.is_ascii_hexdigit()),
        "expected one commit"
    );
    let mut list = work.adopted;
    if list.last() == Some(rec) {
        return Ok(());
    }
    // The same branch made again after its deletion is now the latest adoption.
    list.retain(|r| r != rec);
    list.push(rec.clone());
    db.execute(
        "UPDATE work_orders SET result=json_set(result,'$.adopted',json(?)),changed=unixepoch() WHERE ticket=?",
        params![serde_json::to_string(&list)?, rec.ticket],
    )?;
    event(db, room, "assignment adopted", None, "owner")
}

/// Owner side: Git work, with `store` reaching the engine for the accepted
/// commit and for the record.
pub fn run(
    op: Op,
    entries: Vec<Entry>,
    mut store: impl FnMut(Action) -> Result<Value>,
) -> Result<Value> {
    ensure!(
        std::env::var_os("GLADSHEIM_JOB").is_none(),
        "requires owner context"
    );
    type Store<'a> = &'a mut dyn FnMut(Action) -> Result<Value>;
    fn load(store: Store, id: &str, ticket: Option<String>) -> Result<Accepted> {
        Ok(serde_json::from_value(store(Action::Adopt {
            id: id.into(),
            ticket,
            record: None,
        })?)?)
    }
    match op {
        Op::Branch {
            id,
            revision,
            source,
            branch,
            onto,
            author,
            message,
            ticket,
            approve,
        } => {
            let work = load(&mut store, &id, ticket.clone())?;
            // What is already known is offered; the preview shows every choice.
            let revision = revision.unwrap_or_else(|| work.revision.clone());
            let branch = branch.unwrap_or_else(|| suggested(&work));
            let target = match &source {
                Some(name) => local(&entries, name)?,
                None => match fitting(&work, &entries)[..] {
                    [one] => one,
                    [] => anyhow::bail!(
                        "No registered checkout contains {}, the commit this work started from. Register yours with gladsheim source local NAME PATH",
                        work.base
                    ),
                    ref many => anyhow::bail!(
                        "Several checkouts fit: {}. Name one with --source",
                        many.iter()
                            .map(|e| e.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                },
            };
            let plan = plan(
                &work,
                target,
                &revision,
                &branch,
                onto.as_deref(),
                author.as_deref(),
                message.as_deref(),
            )?;
            let Some(code) = approve else {
                let options = [
                    ("onto", onto),
                    ("author", author),
                    ("message", message),
                    ("ticket", Some(plan.ticket.clone())),
                ];
                let given: String = options
                    .into_iter()
                    .filter_map(|(flag, value)| Some(format!(" --{flag}={}", quote(&value?))))
                    .collect();
                let next = format!(
                    "gladsheim adopt branch {id} --source {} --branch {branch}{given} --approve {}",
                    target.name, plan.approval
                );
                return Ok(json!({"preview":plan,"adopt":true,"next":next}));
            };
            ensure!(
                code == plan.approval,
                "Work or target changed since the preview. Preview again"
            );
            if !plan.exists {
                create(&work, target, &plan)?;
            }
            let rec = Record {
                ticket: work.ticket.clone(),
                stamp: work.stamp.clone(),
                revision: work.revision.clone(),
                commit: Some(plan.commit.clone()),
                source: target.name.clone(),
                branch: branch.clone(),
                onto: plan.onto.clone(),
                state: plan.state,
            };
            if let Err(e) = store(Action::Adopt {
                id: id.clone(),
                ticket: Some(rec.ticket.clone()),
                record: Some(rec.clone()),
            }) {
                // Without an answer the record may or may not be stored. The branch
                // stays: it holds the accepted work either way, and the next
                // preview offers to add the missing record.
                let known = load(&mut store, &id, Some(rec.ticket.clone())).map_err(|_| {
                    anyhow::anyhow!(
                        "{e:#}. Branch {branch} is in place. Preview and approve once more, with the same author and message, to complete the record"
                    )
                })?;
                if !known.adopted.contains(&rec) {
                    // The engine answered and refused: take back only the branch made here.
                    if !plan.exists {
                        let full = format!("refs/heads/{branch}");
                        let _ = workspace::git(
                            &target.path,
                            &["update-ref", "-d", &full, &plan.commit],
                        );
                    }
                    return Err(e);
                }
            }
            Ok(
                json!({"result":"adopted","source":target.name,"path":target.path,
                "branch":branch,"revision":work.revision,"commit":plan.commit,"tree":plan.tree,
                "onto":plan.onto,"state":plan.state,"steps":plan.steps,
                "message":format!(
                    "Branch {branch} in {} now names commit {} by {}. Its content is exactly that of the reviewed commit {}: same tree {}, parent {}. No file, no other branch and no remote changed.",
                    target.name, plan.commit, plan.author, work.revision, plan.tree, plan.base)}),
            )
        }
        Op::Handover {
            id,
            source,
            branch,
            remote,
            ticket,
        } => {
            let work = load(&mut store, &id, ticket)?;
            let rec = work
                .adopted
                .iter()
                .rev()
                .find(|r| {
                    source
                        .as_ref()
                        .is_none_or(|s| r.source.eq_ignore_ascii_case(s))
                        && branch.as_ref().is_none_or(|b| r.branch == *b)
                })
                .context("No such branch was adopted from this work. Adopt it first")?;
            handover(&work, local(&entries, &rec.source)?, rec, &remote)
        }
        Op::Offer { id, ticket } => {
            let work = load(&mut store, &id, ticket)?;
            let sources: Vec<_> = fitting(&work, &entries)
                .iter()
                .map(|e| json!({"name":e.name,"path":e.path,"branch":e.branch,"author":identity(&e.path).ok()}))
                .collect();
            Ok(
                json!({"room":work.room,"ticket":work.ticket,"revision":work.revision,
                "base":work.base,"task":work.task,"sources":sources,
                "branch":suggested(&work),"message":suggested_message(&work),"adopted":work.adopted}),
            )
        }
    }
}

/// Branch name offered when the owner names none.
fn suggested(work: &Accepted) -> String {
    format!("accepted-{}", &work.revision[..8.min(work.revision.len())])
}

/// Commit message offered when the owner names none: the first line of the
/// assignment, at most 72 characters, without what belongs to this host.
fn suggested_message(work: &Accepted) -> String {
    let task = crate::secrets::Scan::default().redact("commit message", &work.task);
    let words = |line: &str| -> Vec<String> {
        line.split_whitespace()
            .filter(|w| !w.chars().all(|c| c == '#'))
            .map(|w| match private(w, &work.room) {
                true => "[private]".into(),
                false => w.replace(char::is_control, ""),
            })
            .collect()
    };
    let line = task
        .lines()
        .map(|l| words(l).join(" "))
        .find(|l| !l.is_empty())
        .unwrap_or_else(|| "Accepted work".into());
    if line.chars().count() <= 72 {
        return line;
    }
    let short: String = line.chars().take(71).collect();
    format!("{}…", &short[..short.rfind(' ').unwrap_or(short.len())])
}

/// Name and address from "Name <address>".
fn author(text: &str) -> Result<(String, String)> {
    let parts = text
        .trim()
        .strip_suffix('>')
        .and_then(|t| t.split_once('<'));
    parts
        .map(|(name, mail)| (name.trim().to_owned(), mail.trim().to_owned()))
        .filter(|(name, mail)| {
            let plain = |s: &str| {
                s.contains(char::is_alphanumeric)
                    && !s.contains(|c: char| c.is_control() || "<>".contains(c))
            };
            plain(name) && plain(mail) && !mail.contains(char::is_whitespace)
        })
        .context("Name the author as \"Name <address>\"")
}

/// The identity Git uses in that checkout, as "Name <address>".
fn identity(dir: &Path) -> Result<String> {
    let read = |key| workspace::owner_config(dir, "--no-type", key);
    let text = format!("{} <{}>", read("user.name")?, read("user.email")?);
    author(&text).map(|_| text).with_context(|| {
        format!(
            "Git knows no author in {}. Set it there with git config user.name NAME and git config user.email ADDRESS, or name one with --author \"NAME <ADDRESS>\"",
            dir.display()
        )
    })
}

/// Tree and parents of a commit, one per line. Equal trees are equal content.
fn content(dir: &Path, commit: &str) -> Result<String> {
    workspace::git(
        dir,
        &[
            "rev-parse",
            &format!("{commit}^{{tree}}"),
            &format!("{commit}^@"),
        ],
    )
}

/// The owner's registered checkouts that contain the commit the work started from.
fn fitting<'a>(work: &Accepted, entries: &'a [Entry]) -> Vec<&'a Entry> {
    let base = format!("{}^{{commit}}", work.base);
    entries
        .iter()
        .filter(|e| !e.managed && check_root(&e.path).is_ok())
        .filter(|e| workspace::git(&e.path, &["cat-file", "-e", &base]).is_ok())
        .collect()
}

/// A checkout the owner registered. Gladsheim's own copies only mirror a remote.
fn local<'a>(entries: &'a [Entry], name: &str) -> Result<&'a Entry> {
    let entry = entries
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(name))
        .with_context(|| format!("Unknown source {name}. See gladsheim source list"))?;
    ensure!(
        !entry.managed,
        "{} is Gladsheim's copy of a remote and only mirrors it. Register your own checkout with gladsheim source local and choose that",
        entry.name
    );
    check_root(&entry.path)?;
    Ok(entry)
}

/// What the owner approves: every fact the decision rests on, and the code that binds them.
#[derive(Serialize, Debug)]
pub struct Plan {
    pub room: String,
    pub ticket: String,
    /// The reviewed commit the owner accepted.
    pub revision: String,
    /// The commit the branch will name: tree of `revision`, parent `base`.
    pub commit: String,
    pub tree: String,
    /// Author and committer of `commit`, as Git stores them.
    pub author: String,
    pub message: String,
    pub base: String,
    pub source: String,
    pub path: PathBuf,
    pub branch: String,
    pub onto: Option<String>,
    /// Commit of `onto` in the target right now.
    pub tip: String,
    pub state: State,
    /// Commits of the target the accepted commit does not contain.
    pub behind: u64,
    /// Reviewed commits since the base. They become the one `commit`.
    pub commits: u64,
    /// Up to 50 changed paths; `files_total` counts all of them.
    pub files: Vec<String>,
    pub files_total: usize,
    pub conflicts: Vec<String>,
    pub conflicts_total: usize,
    /// The branch already names `commit` and only its record is
    /// missing, after an engine answer was lost. Approval then adds the record.
    pub exists: bool,
    /// Free branch name for resolving a conflict in a worktree of its own.
    pub resolve: Option<String>,
    pub steps: Vec<String>,
    pub summary: String,
    pub approval: String,
    /// Holds `commit` until approval copies it into the project.
    #[serde(skip)]
    scratch: tempfile::TempDir,
}

/// Up to 50 paths of a NUL-separated Git listing after `skip` leading fields,
/// and how many there are in all.
fn listed(out: &str, skip: usize) -> (Vec<String>, usize) {
    let all = || out.split('\0').skip(skip).filter(|f| !f.is_empty());
    (all().take(50).map(str::to_owned).collect(), all().count())
}

/// "a, b" or "a, b and 3 more".
fn named(shown: &[String], total: usize) -> String {
    let more = total.saturating_sub(shown.len());
    let tail = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    shown.join(", ") + &tail
}

/// Folder name next to the checkout for a branch, which may contain slashes.
fn folder(branch: &str) -> String {
    branch.replace('/', "-")
}

fn plan(
    work: &Accepted,
    target: &Entry,
    revision: &str,
    branch: &str,
    onto: Option<&str>,
    named_author: Option<&str>,
    message: Option<&str>,
) -> Result<Plan> {
    let (name, dir) = (&target.name, &target.path);
    ensure!(
        revision == work.revision,
        "Revision {revision} is not the accepted one. Acceptance covers only {}. Submit any other revision for a new review",
        work.revision
    );
    // The retained checkout still holds exactly the accepted commit, unchanged.
    ensure!(
        !work.checkout.as_os_str().is_empty(),
        "The writer checkout was quarantined or removed"
    );
    workspace::verify(&work.checkout, revision).context(
        "The retained checkout no longer holds the accepted commit unchanged. Inspect it and submit its revision for a new review",
    )?;
    let git = |args: &[&str]| workspace::git(dir, args);
    sources::valid_branch(branch)?;
    git(&["check-ref-format", "--branch", branch]).context("Use a plain branch name")?;
    ensure!(
        git(&["cat-file", "-e", &format!("{}^{{commit}}", work.base)]).is_ok(),
        "{name} does not contain {}, the commit this work started from. Fetch or pull in that checkout, or choose the project the work belongs to",
        work.base
    );
    let (onto, tip) = match onto {
        Some(b) => {
            sources::local_branch(b)?;
            let tip = workspace::resolve_commit(dir, &format!("refs/heads/{b}"))
                .with_context(|| format!("Branch {b} not found in {name}"))?;
            (Some(b.to_owned()), tip)
        }
        None => (
            sources::branch_of(dir),
            workspace::resolve_commit(dir, "HEAD")
                .with_context(|| format!("{name} has no commit checked out. Name --onto"))?,
        ),
    };

    // Compared where neither repository is written: see `scratch`.
    let scratch = scratch(dir, &work.checkout, revision.len())?;
    let trial = |args: &[&str]| workspace::git(scratch.path(), args);
    let count = |range: String| -> Result<u64> {
        let n = trial(&["rev-list", "--count", "--end-of-options", &range])?;
        Ok(n.parse()?)
    };
    let commits = count(format!("{}..{revision}", work.base))?;
    ensure!(
        commits > 0 && count(format!("{revision}..{}", work.base))? == 0,
        "The accepted commit does not build on its recorded base. Inspect the retained checkout"
    );
    // The reviewed content as one commit of the owner. Date and all else are fixed,
    // so the same request names the same commit in the preview and at approval.
    let (person, mail) = match named_author {
        Some(text) => author(text)?,
        None => author(&identity(dir)?)?,
    };
    let message = match message {
        Some(text) => text.replace("\r\n", "\n").trim().to_owned(),
        None => suggested_message(work),
    };
    ensure!(
        !message.is_empty() && !message.contains(|c: char| c.is_control() && !"\n\t".contains(c)),
        "Use a commit message without control characters"
    );
    let tree = trial(&["rev-parse", &format!("{revision}^{{tree}}")])?;
    let date = trial(&["show", "-s", "--format=%cd", "--date=raw", revision])?;
    let commit = workspace::commit_tree(
        scratch.path(),
        &tree,
        &work.base,
        (&person, &mail),
        &date,
        &message,
    )?;
    ensure!(
        content(scratch.path(), &commit)? == format!("{tree}\n{}", work.base),
        "The new commit differs from the reviewed one. Nothing was changed"
    );
    trial(&["update-ref", "HEAD", &commit])?;
    // As stored: Git drops some characters at the ends of a name.
    let author = trial(&["show", "-s", "--format=%an <%ae>", &commit])?;

    let full = format!("refs/heads/{branch}");
    let existing = git(&["rev-parse", "--verify", "--quiet", &full]).ok();
    ensure!(
        !work.adopted.iter().any(|r| r.source == *name
            && r.branch == branch
            && existing.as_deref() == Some(r.commit())),
        "Branch {branch} of {name} already holds this accepted work and is recorded. Nothing to do. For another author or message choose a new branch name"
    );
    // A branch that already names this commit without a record is what an
    // adoption leaves when the engine's answer was lost: only the record is missing.
    let exists = existing.as_deref() == Some(commit.as_str());
    // Also refused: an unborn HEAD on that name, which would change what the checkout shows.
    ensure!(
        exists
            || existing.is_none()
                && git(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(full.as_str()),
        "Branch {branch} exists in {name}. Choose a new name; an existing branch is never moved"
    );
    ensure!(
        !exists || onto.as_deref() != Some(branch),
        "Branch {branch} already holds this accepted work. Name the branch it is meant for with --onto"
    );
    if let Some(other) = sources::conflicting_ref(dir, "refs/heads/", &full)? {
        anyhow::bail!("Git cannot keep branch {branch} next to {other}. Choose another name");
    }
    let behind = count(format!("{commit}..{tip}"))?;
    let (state, (conflicts, conflicts_total)) = if behind == 0 {
        (State::Current, (vec![], 0))
    } else {
        let (code, out) = workspace::git_code(
            scratch.path(),
            &[
                "merge-tree",
                "--write-tree",
                "--name-only",
                "--no-messages",
                "-z",
                &tip,
                &commit,
            ],
        )?;
        match code {
            Some(0) => (State::Advanced, (vec![], 0)),
            // First field is the tree, the rest are the conflicted paths.
            Some(1) => (State::Conflict, listed(&out, 1)),
            _ => anyhow::bail!(
                "Could not try the merge of the accepted commit with {}. This needs Git 2.38 or newer and a branch that shares history with the work; name that branch with --onto",
                onto.as_deref().unwrap_or(&tip)
            ),
        }
    };
    // Untrimmed: the first name can start with a space.
    let changed = workspace::raw_git(
        scratch.path(),
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            &work.base,
            &commit,
            "--",
        ],
    )?;
    let (files, files_total) = listed(&changed, 0);
    // A name for the resolution that is free as a branch and as a folder next to the checkout.
    let free = |c: &String| {
        let full = format!("refs/heads/{c}");
        git(&["rev-parse", "--verify", "--quiet", &full]).is_err()
            && matches!(
                sources::conflicting_ref(dir, "refs/heads/", &full),
                Ok(None)
            )
            && dir
                .parent()
                .is_some_and(|p| p.join(folder(c)).symlink_metadata().is_err())
    };
    let resolve = if state == State::Conflict {
        std::iter::once(format!("{branch}-resolved"))
            .chain((2..100).map(|n| format!("{branch}-resolved-{n}")))
            .find(free)
    } else {
        None
    };
    // Bound to the mandate, the commit and the target as shown: any change of
    // one of them makes this preview invalid. The commit ID covers author,
    // message, date, content and parent.
    let approval = sources::digest(&json!([
        "adopt",
        work.room,
        work.ticket,
        work.stamp,
        revision,
        commit,
        work.base,
        dir,
        branch,
        onto,
        tip,
        state,
        conflicts,
        conflicts_total,
        exists
    ]));
    let mut plan = Plan {
        room: work.room.clone(),
        ticket: work.ticket.clone(),
        revision: revision.into(),
        commit,
        tree,
        author,
        message,
        base: work.base.clone(),
        source: name.clone(),
        path: dir.clone(),
        branch: branch.into(),
        onto,
        tip,
        state,
        behind,
        commits,
        files,
        files_total,
        conflicts,
        conflicts_total,
        exists,
        resolve,
        steps: vec![],
        summary: String::new(),
        approval,
        scratch,
    };
    plan.steps = steps(&plan);
    // The steps name references that can change on their own.
    plan.approval = sources::digest(&json!([plan.approval, plan.steps]));
    plan.summary = [
        format!("Adopt accepted work into {name} ({}).", dir.display()),
        format!("commit    {}", plan.commit),
        format!(
            "author    {}, also committer, dated like the reviewed commit",
            plan.author
        ),
        format!("message   {}", plan.message.replace('\n', "\n          ")),
        format!(
            "content   same tree {} as the reviewed commit {revision}",
            plan.tree
        ),
        format!(
            "parent    {}, where the reviewed work started{}",
            work.base,
            if commits > 1 {
                format!(". Its {commits} commits become one")
            } else {
                String::new()
            }
        ),
        format!(
            "adds      {files_total} file(s): {}",
            named(&plan.files, files_total)
        ),
        format!(
            "branch    {branch} ({})",
            if exists {
                "exists at this commit"
            } else {
                "new"
            }
        ),
        format!(
            "meant for {} at {}",
            plan.onto.as_deref().unwrap_or("a detached checkout"),
            plan.tip
        ),
        plan.steps.join("\n"),
    ]
    .join("\n");
    if let Some(reason) = &work.acceptance_reason {
        let mut scan = crate::secrets::Scan::default();
        let reason = scan.redact("Acceptance reason", reason);
        plan.summary
            .push_str(&format!("\nAcceptance reason · {reason}"));
        if scan.count > 0 {
            plan.summary.push_str(&format!("\n{}", scan.notice()));
        }
    }
    Ok(plan)
}

/// What approval does and, when the target moved on, the safe way to a
/// resolved and newly reviewed revision.
fn steps(p: &Plan) -> Vec<String> {
    let (name, branch, commit, behind) = (&p.source, &p.branch, &p.commit, p.behind);
    let onto = p.onto.as_deref().unwrap_or(&p.tip);
    let untouched = format!(
        "No file in the checkout changes, {onto} stays where it is, nothing is merged or pushed."
    );
    let mut steps = vec![if p.exists {
        format!(
            "Branch {branch} in {name} already names {commit}, left by an adoption whose record was not confirmed. Approval only adds the record. {untouched}"
        )
    } else {
        format!("Approval creates branch {branch} at {commit} in {name}. {untouched}")
    }];
    let again = format!(
        "Acceptance covers only the content reviewed as {}. A merged or rebased result is a new revision without approval.",
        p.revision
    );
    match p.state {
        State::Current => steps.push(format!(
            "{onto} has nothing this commit lacks: it can take {branch} as a fast-forward."
        )),
        State::Advanced => steps.extend([
            format!(
                "{onto} moved {behind} commit(s) past this work. A merge shows no textual conflict."
            ),
            again,
            "Run the project test on the merged result before you rely on it.".into(),
        ]),
        State::Conflict => steps.extend([
            format!(
                "{onto} moved {behind} commit(s) past this work and conflicts in {} file(s): {}.",
                p.conflicts_total,
                named(&p.conflicts, p.conflicts_total)
            ),
            match &p.resolve {
                Some(resolve) => format!(
                    "Resolve in a worktree of its own, so {branch} keeps the accepted work and your checkout with its local changes stays as it is: in {name} run `git worktree add ../{} -b {resolve} {}`, then in that new folder `git merge {}`, fix the listed files and commit.",
                    folder(resolve),
                    quote(&full_if_ambiguous(&p.path, branch)),
                    quote(&full_if_ambiguous(&p.path, onto))
                ),
                None => format!(
                    "Resolve in a worktree and branch of its own, so {branch} keeps the accepted work and your checkout stays as it is. Choose the names yourself: the usual ones are taken."
                ),
            },
            again,
            format!(
                "Have the resolved commit checked again: `gladsheim source update {name}`, then start a review of it (`gladsheim new QUESTION --repo PATH --revision COMMIT`). Or start a new review on {onto} and assign the change again, so writer and reviewer work on the current base."
            ),
        ]),
    }
    steps
}

/// A branch as `git merge` and `git worktree add` need it: `@` or the name of a tag would mean something else.
fn full_if_ambiguous(dir: &Path, branch: &str) -> String {
    let tag = format!("refs/tags/{branch}");
    if branch == "@" || workspace::git(dir, &["rev-parse", "--verify", "--quiet", &tag]).is_ok() {
        format!("refs/heads/{branch}")
    } else {
        branch.into()
    }
}

/// A throwaway repository that reads the objects of both checkouts. Trial
/// merges write their trees here, never into the project or the retained copy.
fn scratch(target: &Path, checkout: &Path, hex: usize) -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let format = if hex == 64 { "sha256" } else { "sha1" };
    workspace::git(
        dir.path(),
        &[
            "init",
            "--quiet",
            "--bare",
            "--template=",
            &format!("--object-format={format}"),
        ],
    )?;
    let mut alternates = String::new();
    let mut shallow = String::new();
    for repo in [target, checkout] {
        let objects = workspace::git(
            repo,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "objects",
            ],
        )?;
        // One path per line; Git would read a quote or a line break differently.
        ensure!(
            !objects.contains('\n') && !objects.starts_with(['"', '#']),
            "{} has a path Git cannot list as an object store",
            repo.display()
        );
        let boundary = workspace::git(
            repo,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "shallow",
            ],
        )?;
        if Path::new(&boundary).try_exists()? {
            shallow += &std::fs::read_to_string(boundary)?;
        }
        alternates += &objects;
        alternates.push('\n');
    }
    if !shallow.is_empty() {
        std::fs::write(dir.path().join("shallow"), shallow)?;
    }
    let info = dir.path().join("objects").join("info");
    std::fs::create_dir_all(&info)?;
    std::fs::write(info.join("alternates"), alternates)?;
    Ok(dir)
}

/// Copy the previewed commit into the project and name it. The branch is created
/// only if it does not exist; HEAD, index and files of the checkout are not touched.
fn create(work: &Accepted, target: &Entry, plan: &Plan) -> Result<()> {
    let dir = &target.path;
    check_root(dir)?;
    let from = workspace::git_source(plan.scratch.path())?;
    let refused = || {
        format!(
            "Could not write to {}. Check access to its Git folder. Nothing was changed",
            dir.display()
        )
    };
    workspace::git(
        dir,
        &[
            "-c",
            "gc.auto=0",
            "-c",
            "fetch.fsckObjects=true",
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            "--",
            from,
            "HEAD",
        ],
    )
    .with_context(refused)?;
    // Named by the previewed commit itself, and compared once more where it arrived.
    ensure!(
        content(dir, &plan.commit).context("The commit did not arrive. Nothing was changed")?
            == format!("{}\n{}", plan.tree, plan.base),
        "The new commit differs from the reviewed one. Nothing was changed"
    );
    let full = format!("refs/heads/{}", plan.branch);
    workspace::git(
        dir,
        &[
            "-c",
            "core.hooksPath=/dev/null",
            "update-ref",
            "-m",
            &format!("gladsheim: accepted work {}", work.ticket),
            &full,
            &plan.commit,
            // All zeros: create only, never move an existing branch.
            &"0".repeat(plan.commit.len()),
        ],
    )
    .with_context(|| {
        format!(
            "Branch {} could not be created. It may exist by now. {}",
            plan.branch,
            refused()
        )
    })?;
    ensure!(
        workspace::resolve_commit(dir, &full)? == plan.commit,
        "Branch {} does not name the previewed commit. Inspect {}",
        plan.branch,
        dir.display()
    );
    Ok(())
}

/// Only the last writer and the reviews of that commit speak for the result.
fn evidence(plan: &Value, result: &Value) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    let mut add = |label: &str, value: Option<&str>| {
        if let Some(s) = value.filter(|s| !s.trim().is_empty()) {
            lines.push((label.to_owned(), s.to_owned()));
        }
    };
    add("Criteria", plan["criteria"].as_str());
    let history = result["history"].as_array().map_or(&[][..], Vec::as_slice);
    if let Some(i) = history.iter().rposition(|h| h["role"] == "writer")
        && history[i]["revision"] == result["accepted"]
    {
        let writer = &history[i];
        if let Some(test) = plan["policy"]["test"].as_array().filter(|t| !t.is_empty()) {
            let command = test
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(setup) = plan["policy"]["setup"].as_array() {
                let command: Vec<_> = setup.iter().filter_map(Value::as_str).collect();
                add("Project setup", Some(&command.join(" ")));
            }
            let status = writer["test_status"]
                .as_str()
                .or_else(|| writer["tests"].as_str().and_then(|s| s.split(':').next()));
            if let Some(status) = status {
                add("Project test", Some(&format!("{status} · {command}")));
            }
        }
        if writer["red_green"].is_string() {
            add(
                "Red-green",
                Some(work::red_green_text(writer).trim_start_matches("Red-green · ")),
            );
        }
        for review in history[i + 1..].iter().filter(|h| {
            h["role"] == "reviewer" && h["revision"] == result["accepted"] && h["verdict"] == "pass"
        }) {
            if let Some(profile) = review["profile"]
                .as_str()
                .or_else(|| plan["reviewer"].as_str())
            {
                add("Review", Some(&format!("pass · {profile}")));
            }
            add("CHECKED", review["coverage"]["checked"].as_str());
            add("NOT CHECKED", review["coverage"]["not_checked"].as_str());
        }
        add(
            "Corrections",
            Some(&work::corrections(plan, history).to_string()),
        );
    }
    for q in history
        .iter()
        .filter(|h| h["verdict"] == "question" && h["answer"].is_string())
    {
        add("Question", q["finding"].as_str());
        add("Owner answer", q["answer"].as_str());
    }
    add("Acceptance reason", result["acceptance_reason"].as_str());
    lines
}

/// A path or address of this host, or the room.
fn private(word: &str, room: &str) -> bool {
    let bare = word.trim_matches(|c: char| !c.is_alphanumeric() && !"/~\\".contains(c));
    let prefixes = [
        "file://",
        "/home/",
        "/Users/",
        "/root/",
        "/tmp/",
        "/srv/",
        "/opt/",
        "/mnt/",
        "/var/",
        "/private/",
        "~/",
    ];
    // Anywhere in the word, unless the text before it makes it part of a longer path or URL.
    let local = prefixes.iter().any(|p| {
        bare.match_indices(p).any(|(i, _)| {
            !bare[..i].ends_with(|c: char| c.is_alphanumeric() || "/._-~+*)]}".contains(c))
        }) || ["-I", "-L", "-F", "-isystem"]
            .iter()
            .any(|flag| word.contains(&format!("{flag}{p}")))
    }) || bare.split(['=', '(', '"', '\'', '`']).any(|part| {
        part.starts_with(|c: char| c.is_ascii_alphabetic())
            && matches!(part.get(1..3), Some(":\\" | ":/"))
    }) || bare.starts_with("\\\\");
    let address = bare
        .split(['/', ':', '=', '@'])
        .any(|p| p == "localhost")
        || bare
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
            .any(|p| p.trim_matches('.').parse::<std::net::Ipv4Addr>().is_ok())
        // `::` alone is a path separator in code, so a digit or a single colon has to be there too.
        || word
            .split(|c: char| !c.is_alphanumeric() && !":._".contains(c))
            .map(|p| p.strip_suffix('.').unwrap_or(p))
            .any(|p| {
                (p.contains(|c: char| c.is_ascii_digit()) || p.replace("::", "").contains(':'))
                    && p.parse::<std::net::Ipv6Addr>().is_ok()
            });
    local || address || word.contains(room)
}

/// One line for a public pull request. Paths in the project stay readable. Paths of this
/// host, addresses and the room do not. Markup from a model cannot shape the page.
fn public_text(s: &str, room: &str, limit: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut size = 0;
    for word in s.split_whitespace() {
        let word = if private(word, room) {
            "[private]".to_owned()
        } else if word.chars().all(|c| c == '#') {
            continue;
        } else {
            word.replace('<', "&lt;")
                .replace("![", "! [")
                .replace('@', "@\u{200b}")
                .replace(char::is_control, "")
        };
        size += word.len() + 1;
        out.push(word);
        if size > limit * 4 {
            break;
        }
    }
    let out = out.join(" ");
    if out.chars().count() <= limit {
        return out;
    }
    out.chars().take(limit - 1).chain(['…']).collect()
}

/// Commands a person can check and run to publish an adopted branch.
fn handover(work: &Accepted, target: &Entry, rec: &Record, remote: &str) -> Result<Value> {
    let (name, dir, branch) = (&target.name, &target.path, rec.branch.as_str());
    // What was reviewed, and the commit that carries it on the branch.
    let (revision, commit) = (&work.revision, rec.commit());
    let at = workspace::resolve_commit(dir, &format!("refs/heads/{branch}"))
        .with_context(|| format!("Branch {branch} is gone from {name}. Adopt it again"))?;
    ensure!(
        at == commit,
        "Branch {branch} moved to {at} since adoption. Acceptance covers only {commit}. Submit the new revision for a review before handing it over"
    );
    let same = if commit == revision {
        String::new()
    } else {
        let tree = workspace::git(dir, &["rev-parse", &format!("{commit}^{{tree}}")])?;
        format!(
            "Its content is exactly that of the reviewed commit {revision}: same tree {tree}.\n"
        )
    };
    sources::valid_name(remote)?;
    // Read from the checkout's settings only. No remote is contacted.
    // Git fetches from the first address. Further ones only receive pushes.
    let mut url = workspace::git(
        dir,
        &["config", "--get-all", &format!("remote.{remote}.url")],
    )
    .ok()
    .and_then(|all| all.lines().next().map(str::to_owned))
    .filter(|u| !u.is_empty());
    let mut scan = crate::secrets::Scan::default();
    let mut pushed = workspace::push_urls(dir, remote)?;
    // Hide the whole address before deriving a repository or fork owner from it.
    let mut checked = |address: &str| {
        let masked = scan.redact("URL", address);
        if masked == address {
            masked
        } else {
            String::new()
        }
    };
    if let Some(fetch) = &mut url {
        let safe = checked(fetch);
        for address in &mut pushed {
            *address = if address == fetch {
                safe.clone()
            } else {
                checked(address)
            };
        }
        *fetch = safe;
    }
    let slug = url.as_deref().and_then(sources::github_slug);
    // The branch as the pull request's repository finds it: its own or that of a fork.
    let head = slug.as_deref().and_then(|slug| {
        let targets: Vec<_> = pushed.iter().map(|u| sources::github_slug(u)).collect();
        if targets.iter().flatten().any(|t| t == slug) {
            return Some(branch.to_owned());
        }
        let [Some(fork)] = &targets[..] else {
            return None;
        };
        let (owner, repo) = fork.split_once('/')?;
        (slug.split_once('/')?.1 == repo).then(|| format!("{owner}:{branch}"))
    });
    let argv = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let command = |purpose: &str, words: Vec<String>| json!({"purpose":purpose,"text":words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "),"argv":words});
    let full = format!("refs/heads/{branch}");
    // The push also publishes what the target lacks before the reviewed base.
    // Compared with the remote's branch as last fetched, else with the local one.
    let mut range = format!("{}..{commit}", work.base);
    let mut read = "Read what would be published".to_owned();
    let target = rec.onto.as_ref().and_then(|onto| {
        [
            format!("refs/remotes/{remote}/{onto}"),
            format!("refs/heads/{onto}"),
        ]
        .into_iter()
        .find_map(|name| Some((workspace::resolve_commit(dir, &name).ok()?, name)))
    });
    if let Some((tip, target)) = target {
        let earlier = format!("{tip}..{}", work.base);
        let earlier = workspace::git(dir, &["rev-list", "--count", &earlier])?;
        if earlier != "0" {
            range = format!("{tip}..{commit}");
            read += &format!(
                ". This includes {earlier} earlier commit(s) outside this review that {target} lacks"
            );
        }
    }
    let mut commands = vec![
        command(
            &format!("Check: prints {commit}"),
            argv(&["git", "rev-parse", &full]),
        ),
        command(&read, argv(&["git", "log", "--stat", &range])),
    ];
    let task = scan.redact("pull request", &work.task);
    let title = task
        .lines()
        .map(|line| public_text(line, &work.room, 72))
        .find(|line| !line.is_empty())
        .unwrap_or_else(|| "Accepted work".into());
    let task: Vec<_> = task
        .lines()
        .take(60)
        .map(|line| public_text(line, &work.room, 600))
        .collect();
    let mut body = format!(
        "{}\n\nCommit {commit} on base {}.\n{same}Written and independently reviewed locally, accepted by the owner.\n",
        task.join("\n"),
        work.base
    );
    for (label, value) in &work.evidence {
        let masked = scan.redact("pull request", value);
        let limit = match label.as_str() {
            "Question" | "Owner answer" => 200,
            _ => 400,
        };
        let field = public_text(&masked, &work.room, limit).replace('`', "'");
        body.push_str(&format!("\n- {label}: {field}"));
    }
    let mut missing = vec![];
    match &url {
        Some(url) => {
            let to = if pushed.is_empty() || pushed == [url.as_str()] {
                String::new()
            } else {
                let shown: Vec<_> = pushed
                    .iter()
                    .map(|u| match sources::valid_url(u) {
                        Ok(()) => u.as_str(),
                        Err(_) => "an address not shown here",
                    })
                    .collect();
                format!(" to {}", shown.join(" and "))
            };
            // An empty expected value: the remote must not have this branch at all,
            // so not even a fast-forward of someone else's branch happens.
            commands.push(command(
                &format!(
                    "Publish the branch{to}. Refused if the remote already has a branch of this name"
                ),
                argv(&[
                    "git",
                    "push",
                    "--no-follow-tags",
                    &format!("--force-with-lease={full}:"),
                    remote,
                    &format!("{commit}:{full}"),
                ]),
            ));
            match (&slug, &rec.onto) {
                (Some(slug), Some(_)) if head.is_none() => missing.push(format!(
                    "{remote} reads from {slug} but pushes elsewhere. Check where the branch arrives, then open the pull request yourself."
                )),
                (Some(slug), Some(onto)) => commands.push(command(
                    "Open the pull request",
                    argv(&[
                        "gh", "pr", "create", "--repo", slug, "--base", onto, "--head",
                        head.as_deref().unwrap_or(branch), "--title", &title, "--body", &body,
                    ]),
                )),
                (None, _) => missing.push(format!(
                    "{remote} is not on GitHub: open the merge request for {branch} in your forge after the push."
                )),
                (_, None) => missing.push(
                    "The checkout was detached at adoption: choose the target branch when you open the pull request."
                        .into(),
                ),
            }
        }
        None => missing.push(format!(
            "{name} has no remote named {remote}. Add one or name another with --remote."
        )),
    }
    let note = format!(
        "Prepared for a person. Run the commands in {} after reading them. Gladsheim ran none of them and contacted no remote.",
        dir.display()
    );
    // One text for every surface, so each shows the same commands.
    let mut summary = format!("{note}\nBranch {branch} in {name} at {commit}\n{same}");
    for c in &commands {
        summary.push_str(&format!(
            "\n# {}\n{}\n",
            c["purpose"].as_str().unwrap_or_default(),
            c["text"].as_str().unwrap_or_default()
        ));
    }
    for m in &missing {
        summary.push_str(&format!("\n{m}"));
    }
    Ok(json!({"handover":{
        "source":name,"cwd":dir,"branch":branch,"revision":revision,"commit":commit,"base":work.base,
        "remote":remote,"summary":summary,"secrets":scan,"secret_notice":scan.notice(),
        // A URL with a password or token is not repeated here.
        "url":url.filter(|u| sources::valid_url(u).is_ok()),
        "onto":rec.onto,"state_at_adoption":rec.state,
        "commands":commands,
        "pull_request":{"title":title,"body":body,"base":rec.onto,"head":head.as_deref().unwrap_or(branch)},
        "missing":missing,
        "note":note}}))
}

/// One word for a POSIX shell, so the shown line is the argv it was built from.
fn quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&c))
    {
        return word.into();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(all(test, windows))]
#[test]
fn adoption_uses_a_local_drive() {
    assert_eq!(
        workspace::git_source(Path::new(r"\\?\C:\work")).unwrap(),
        r"C:\work"
    );
    assert!(workspace::git_source(Path::new(r"\\server\work")).is_err());
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};

    const WRITER: &str = "codex:gpt-6.3-astra:high";
    const REVIEWER: &str = "claude:sonnet:high";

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
        assert!(out.status.success(), "{args:?} {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
    fn commit(dir: &Path, file: &str, text: &str) -> String {
        fs::write(dir.join(file), text).unwrap();
        sh(dir, &["add", "--", file]);
        sh(dir, &["commit", "-qm", text.trim()]);
        sh(dir, &["rev-parse", "HEAD"])
    }

    /// One local project, a room on its HEAD and a reviewed assignment whose
    /// retained checkout holds one commit on top, as the engine leaves it.
    struct World {
        _t: tempfile::TempDir,
        root: PathBuf,
        db: Connection,
        project: PathBuf,
        checkout: PathBuf,
        room: String,
        base: String,
        revision: String,
        stamp: String,
        policy: Value,
    }

    fn world() -> World {
        project_world(false)
    }

    fn project_world(shallow: bool) -> World {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().canonicalize().unwrap();
        let project = root.join("project");
        for dir in ["project", "home", "rooms", "implementations"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        sh(&project, &["init", "-q", "-b", "main"]);
        sh(&project, &["config", "user.name", "Olga"]);
        sh(&project, &["config", "user.email", "olga@example.org"]);
        commit(&project, "other", "untouched\n");
        let base = commit(&project, "f", "one\n");
        if shallow {
            let origin = root.join("original");
            fs::rename(&project, &origin).unwrap();
            sh(
                &root,
                &[
                    "clone",
                    "--no-local",
                    "--depth=1",
                    origin.to_str().unwrap(),
                    "project",
                ],
            );
            sh(&project, &["config", "user.name", "Olga"]);
            sh(&project, &["config", "user.email", "olga@example.org"]);
        }
        let mut db = crate::open(&root.join("home/state.sqlite3")).unwrap();
        sources::run(
            &root.join("home/sources"),
            sources::Op::Local {
                name: "app".into(),
                path: project.clone(),
            },
            vec![],
            |a| crate::apply(&mut db, a),
        )
        .unwrap();
        let room = crate::apply(
            &mut db,
            Action::ProjectChat {
                test: None,
                test_sources: None,
                setup: None,
                question: "discuss".into(),
                repo: project.clone(),
                revision: base.clone(),
                base: None,
                root: Some(root.join("rooms")),
                budget: 7,
                seconds: 3600,
                order: crate::Order::RoundRobin,
            },
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let (_, mut copies) =
            workspace::prepare(&project, &base, Some(&root.join("implementations")), 1).unwrap();
        let checkout = copies.pop().unwrap().keep();
        let revision = commit(&checkout, "f", "one\ntwo\n");
        let policy = json!({"source":"app","profiles":[WRITER,REVIEWER]});
        let plan = json!({"ticket":"ticket-1","room":room,"base":base,"instruction":"x",
            "reference":"direct","task":"Add the owner's `$(second)` line\nwith care",
            "choices":{},"writer":WRITER,"reviewer":REVIEWER,"scope":"f","criteria":"two lines",
            "tests":"diff-check","minutes":30,"budget":4,"fixes":1,"transport":"native",
            "policy":policy,"version":1});
        let stamp = work::digest(&plan).unwrap();
        let result = json!({"deadline":0,"next":"owner","started":2,"checkout":checkout,
            "revision":revision,"reviewed":revision,"history":[
                {"role":"writer","revision":revision,"tests":"passed"},
                {"role":"reviewer","revision":revision,"verdict":"pass","finding":"ok"}]});
        db.execute(
            "INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('ticket-1',?,'complete',?,?,?)",
            params![room, plan.to_string(), stamp, result.to_string()],
        )
        .unwrap();
        World {
            _t: t,
            root,
            db,
            project,
            checkout,
            room,
            base,
            revision,
            stamp,
            policy,
        }
    }

    impl World {
        /// The owner's own `work accept`, through the real state machine.
        fn accept(&self) {
            let order = work::apply(
                &self.db,
                &self.room,
                work::Command::Accept {
                    reason: Some("Tests passed".into()),
                    revision: self.revision.clone(),
                    stamp: self.stamp.clone(),
                },
                Some(self.policy.clone()),
            )
            .unwrap();
            assert_eq!(order["state"], "accepted");
        }
        fn accepted() -> World {
            let w = world();
            w.accept();
            w
        }
        fn run(&mut self, op: Op) -> Result<Value> {
            let entries = sources::list(&self.db)?;
            run(op, entries, |a| crate::apply(&mut self.db, a))
        }
        fn branch(&mut self, branch: &str, approve: Option<&str>) -> Result<Value> {
            self.run(Op::Branch {
                id: self.room.clone(),
                revision: Some(self.revision.clone()),
                source: Some("app".into()),
                branch: Some(branch.into()),
                onto: None,
                author: None,
                message: None,
                ticket: None,
                approve: approve.map(str::to_owned),
            })
        }
        fn code(&mut self, branch: &str) -> String {
            self.branch(branch, None).unwrap()["preview"]["approval"]
                .as_str()
                .unwrap()
                .to_owned()
        }
        /// Everything of the project an adoption must leave alone.
        fn checkout_state(&self) -> Vec<String> {
            let p = &self.project;
            vec![
                sh(p, &["symbolic-ref", "HEAD"]),
                sh(p, &["rev-parse", "HEAD", "refs/heads/main"]),
                sh(p, &["status", "--porcelain", "--untracked-files=all"]),
                format!("{:?}", fs::read(p.join(".git/index")).unwrap()),
                fs::read_to_string(p.join("f")).unwrap(),
                fs::read_to_string(p.join("other")).unwrap(),
            ]
        }
        fn refs(&self) -> String {
            sh(
                &self.project,
                &["for-each-ref", "--format=%(refname) %(objectname)"],
            )
        }
        /// The commit on an adopted branch: the reviewed content on the reviewed base.
        fn adopted(&self, branch: &str) -> String {
            let commit = sh(
                &self.project,
                &["rev-parse", &format!("refs/heads/{branch}")],
            );
            assert_ne!(commit, self.revision);
            let tree = |dir: &Path, sha: &str| sh(dir, &["rev-parse", &format!("{sha}^{{tree}}")]);
            assert_eq!(
                tree(&self.project, &commit),
                tree(&self.checkout, &self.revision)
            );
            assert_eq!(
                sh(&self.project, &["show", "-s", "--format=%P", &commit]),
                self.base
            );
            commit
        }
        fn has(&self, sha: &str) -> bool {
            workspace::git(
                &self.project,
                &["cat-file", "-e", &format!("{sha}^{{commit}}")],
            )
            .is_ok()
        }
    }

    fn fails(r: Result<Value>) -> String {
        format!("{:#}", r.unwrap_err())
    }

    #[test]
    fn adopts_exactly_the_accepted_commit_and_leaves_the_checkout_alone() -> Result<()> {
        let mut w = world();
        assert!(
            fails(w.branch("topic", None)).contains("No accepted work"),
            "a reviewed but not accepted revision is not adopted"
        );
        w.accept();

        // The owner's checkout is in use: an edit, a staged file, an untracked file, hooks.
        let p = w.project.clone();
        fs::write(p.join("other"), "my edit\n")?;
        fs::write(p.join("staged"), "s\n")?;
        sh(&p, &["add", "staged"]);
        fs::write(p.join("notes"), "n\n")?;
        for hook in ["reference-transaction", "post-checkout", "post-merge"] {
            let file = p.join(".git/hooks").join(hook);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(
                &file,
                "#!/bin/sh\ntouch \"$(git rev-parse --git-dir)/hooked\"\n",
            )?;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755))?;
        }
        // The hooks are live: the owner's own Git command sets them off.
        let hooks = format!("core.hooksPath={}", p.join(".git/hooks").display());
        sh(&p, &["-c", &hooks, "update-ref", "refs/probe", "HEAD"]);
        assert!(p.join(".git/hooked").exists());
        sh(&p, &["update-ref", "-d", "refs/probe"]);
        fs::remove_file(p.join(".git/hooked"))?;
        let (state, refs) = (w.checkout_state(), w.refs());

        let preview = w.branch("topic", None)?["preview"].clone();
        let commit = preview["commit"].as_str().unwrap().to_owned();
        assert!(
            preview["summary"]
                .as_str()
                .unwrap()
                .contains("Tests passed")
        );
        assert_eq!(preview["state"], "current");
        assert_eq!(
            (&preview["revision"], &preview["base"], &preview["tip"]),
            (&json!(w.revision), &json!(w.base), &json!(w.base))
        );
        assert_eq!(
            (&preview["commits"], &preview["files"], &preview["onto"]),
            (&json!(1), &json!(["f"]), &json!("main"))
        );
        assert!(
            preview["summary"]
                .as_str()
                .unwrap()
                .contains(&format!("creates branch topic at {commit}"))
        );
        assert_eq!(
            (w.checkout_state(), w.refs()),
            (state.clone(), refs.clone())
        );
        assert!(
            !w.has(&w.revision) && !w.has(&commit),
            "a preview copies nothing"
        );

        // Declined or mistyped: nothing happens.
        assert!(fails(w.branch("topic", Some("wrong"))).contains("Preview again"));
        assert_eq!(
            (w.checkout_state(), w.refs()),
            (state.clone(), refs.clone())
        );
        assert!(!w.has(&w.revision) && !w.has(&commit));

        let code = preview["approval"].as_str().unwrap();
        let done = w.branch("topic", Some(code))?;
        assert_eq!(done["result"], "adopted");
        assert_eq!(w.adopted("topic"), commit);
        assert_eq!(w.checkout_state(), state, "HEAD, index and files untouched");
        assert_eq!(
            w.refs(),
            format!("{refs}\nrefs/heads/topic {commit}"),
            "one new branch, nothing else moved"
        );
        assert!(
            !p.join(".git/hooked").exists(),
            "no hook of the project ran"
        );
        assert!(!p.join(".git/FETCH_HEAD").exists());
        workspace::verify(&w.checkout, &w.revision)?;

        // The engine keeps the record with the assignment.
        let kept = accepted(&w.db, &w.room, None)?;
        assert_eq!(
            kept.adopted,
            [Record {
                ticket: "ticket-1".into(),
                stamp: w.stamp.clone(),
                revision: w.revision.clone(),
                commit: Some(commit.clone()),
                source: "app".into(),
                branch: "topic".into(),
                onto: Some("main".into()),
                state: State::Current,
            }]
        );
        let history = work::apply(&w.db, &w.room, work::Command::History, None)?;
        assert_eq!(history[0]["adopted"][0]["branch"], "topic");
        let status = work::apply(&w.db, &w.room, work::Command::Status, None)?;
        assert!(
            status["summary"]
                .as_str()
                .unwrap()
                .contains(&format!(
                    "Adopted as branch topic in app · commit {commit}, same content as the reviewed commit {}",
                    w.revision
                ))
        );
        let events: i64 = w.db.query_row(
            "SELECT count(*) FROM events WHERE review=? AND kind='assignment adopted'",
            [&w.room],
            |r| r.get(0),
        )?;
        assert_eq!(events, 1);

        // An existing branch is never moved, whoever made it.
        for (taken, why) in [("topic", "Nothing to do"), ("main", "never moved")] {
            assert!(fails(w.branch(taken, None)).contains(why), "{taken}");
            assert!(w.branch(taken, Some(code)).is_err(), "{taken}");
        }
        // Even past the preview, a branch that appeared meanwhile is not moved.
        let target = sources::list(&w.db)?.remove(0);
        let mut late = plan(&kept, &target, &w.revision, "late", None, None, None)?;
        late.branch = "main".into();
        assert!(create(&kept, &target, &late).is_err());
        assert_eq!(w.checkout_state(), state);

        // A later draft in the room does not hide the accepted assignment.
        w.db.execute(
            "INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES('ticket-2',?,'draft','{}','s')",
            [&w.room],
        )?;
        assert_eq!(w.code("second").len(), 12);
        Ok(())
    }

    #[test]
    fn the_adopted_commit_names_the_owner_and_keeps_the_reviewed_content() -> Result<()> {
        let mut w = world();
        // A correction round: the reviewed work is two commits of the private checkout.
        let first = w.revision.clone();
        w.revision = commit(&w.checkout, "f", "one\ntwo\nthree\n");
        w.db.execute(
            "UPDATE work_orders SET result=replace(result,?,?)",
            [&first, &w.revision],
        )?;
        w.accept();
        let code = w.code("topic");
        w.branch("topic", Some(&code))?;
        let show = |format: &str| {
            sh(
                &w.project,
                &[
                    "show",
                    "-s",
                    &format!("--format={format}"),
                    "refs/heads/topic",
                ],
            )
        };
        assert_eq!(
            show("%an <%ae>|%cn <%ce>"),
            "Olga <olga@example.org>|Olga <olga@example.org>"
        );
        assert_eq!(show("%B"), "Add the owner's `$(second)` line");
        assert_eq!(show("%P"), w.base);
        assert_eq!(
            show("%T"),
            sh(
                &w.checkout,
                &["rev-parse", &format!("{}^{{tree}}", w.revision)]
            )
        );
        assert!(
            !w.has(&w.revision) && !w.has(&first),
            "no commit of the private checkout enters the project"
        );
        Ok(())
    }

    #[test]
    fn author_and_message_are_the_owners_choice_and_part_of_the_approval() -> Result<()> {
        let mut w = World::accepted();
        let p = w.project.clone();
        let op = |w: &World, author: Option<&str>, message: Option<&str>, approve: Option<&str>| {
            Op::Branch {
                id: w.room.clone(),
                revision: None,
                source: None,
                branch: Some("topic".into()),
                onto: None,
                author: author.map(str::to_owned),
                message: message.map(str::to_owned),
                ticket: None,
                approve: approve.map(str::to_owned),
            }
        };
        let refs = w.refs();
        let (ada, note) = (
            "Ada Example <ada@example.org>",
            "fix: keep the second line\n\nIt's needed.",
        );
        let (own, text) = (Some(ada), Some(note));
        let request = op(&w, own, text, None);
        let shown = w.run(request)?;
        let summary = shown["preview"]["summary"].as_str().unwrap();
        let tree = sh(
            &w.checkout,
            &["rev-parse", &format!("{}^{{tree}}", w.revision)],
        );
        for part in [
            "author    Ada Example <ada@example.org>, also committer",
            "message   fix: keep the second line\n          \n          It's needed.\n",
            &format!(
                "content   same tree {tree} as the reviewed commit {}",
                w.revision
            ),
            &format!("parent    {}, where the reviewed work started\n", w.base),
        ] {
            assert!(summary.contains(part), "{part}: {summary}");
        }
        let next = shown["next"].as_str().unwrap();
        assert!(next.contains(
            r"--author='Ada Example <ada@example.org>' --message='fix: keep the second line"
        ));
        let code = shown["preview"]["approval"].as_str();

        // The code covers both. A changed identity of the checkout counts as well.
        let default = w.code("topic");
        for (author, message) in [(None, text), (own, None), (own, Some("fix: other"))] {
            let request = op(&w, author, message, code);
            assert!(fails(w.run(request)).contains("Preview again"));
        }
        sh(&p, &["config", "user.email", "new@example.org"]);
        assert!(fails(w.branch("topic", Some(&default))).contains("Preview again"));
        assert_eq!(w.refs(), refs);

        for bad in [
            "Ada",
            "<a@b>",
            "Ada <>",
            "Ada <a b>",
            "A\u{1b}da <a@b>",
            "A <b> <c@d>",
        ] {
            let request = op(&w, Some(bad), None, None);
            assert!(fails(w.run(request)).contains("Name <address>"), "{bad}");
        }
        for bad in [" \n", "fix\u{1b}[2J"] {
            let request = op(&w, None, Some(bad), None);
            assert!(fails(w.run(request)).contains("commit message"), "{bad}");
        }

        let request = op(&w, own, text, code);
        let done = w.run(request)?;
        let commit = w.adopted("topic");
        assert_eq!(done["commit"], commit.as_str());
        let message = done["message"].as_str().unwrap();
        assert!(message.contains(&commit) && message.contains(&w.revision));
        assert_eq!(
            sh(
                &p,
                &["show", "-s", "--format=%an <%ae>|%cn <%ce>|%B", "topic"]
            ),
            format!("{ada}|{ada}|{note}")
        );
        // Another message on the same branch would move it.
        assert!(fails(w.branch("topic", None)).contains("choose a new branch name"));
        Ok(())
    }

    #[test]
    fn without_a_git_identity_nothing_is_guessed() -> Result<()> {
        let mut w = World::accepted();
        // Set but empty: also hides an identity of the account that runs this test.
        sh(&w.project, &["config", "user.email", ""]);
        let refs = w.refs();
        let err = fails(w.branch("topic", None));
        for part in ["user.email", "--author", w.project.to_str().unwrap()] {
            assert!(err.contains(part), "{err}");
        }
        let offer = w.run(Op::Offer {
            id: w.room.clone(),
            ticket: None,
        })?;
        assert!(offer["sources"][0]["author"].is_null());
        assert_eq!(w.refs(), refs);
        Ok(())
    }

    #[test]
    fn a_branch_adopted_by_an_earlier_version_is_still_handed_over() -> Result<()> {
        let mut w = World::accepted();
        let from = w.checkout.to_str().unwrap().to_owned();
        sh(&w.project, &["fetch", "-q", &from, "HEAD:refs/heads/topic"]);
        let old = json!([{"ticket":"ticket-1","stamp":w.stamp,"revision":w.revision,
            "source":"app","branch":"topic","onto":"main","state":"current"}]);
        w.db.execute(
            "UPDATE work_orders SET result=json_set(result,'$.adopted',json(?))",
            [old.to_string()],
        )?;
        assert!(fails(w.branch("topic", None)).contains("Nothing to do"));
        let plan = w.run(Op::Handover {
            id: w.room.clone(),
            source: None,
            branch: None,
            remote: "origin".into(),
            ticket: None,
        })?;
        assert_eq!(plan["handover"]["commit"], w.revision.as_str());
        assert!(!plan.to_string().contains("same tree"));
        Ok(())
    }

    #[test]
    fn the_suggested_message_is_one_public_line() -> Result<()> {
        let w = World::accepted();
        let mut work = accepted(&w.db, &w.room, None)?;
        for (task, line) in [
            ("\n## Fix  the parser\nmore", "Fix the parser".into()),
            (
                "See /home/me/x and 10.0.0.7:80",
                "See [private] and [private]".into(),
            ),
            (" ", "Accepted work".into()),
            (&"word ".repeat(20), format!("{}…", ["word"; 14].join(" "))),
            (&"ä".repeat(80), format!("{}…", "ä".repeat(71))),
        ] {
            work.task = task.into();
            assert_eq!(suggested_message(&work), line);
        }
        Ok(())
    }

    #[test]
    fn adoption_masks_the_acceptance_reason() -> Result<()> {
        let mut w = world();
        let token = format!("ghp_{}", "Ab7k".repeat(9));
        work::apply(
            &w.db,
            &w.room,
            work::Command::Accept {
                reason: Some(token.clone()),
                revision: w.revision.clone(),
                stamp: w.stamp.clone(),
            },
            Some(w.policy.clone()),
        )?;
        let preview = w.branch("topic", None)?;
        assert!(!preview.to_string().contains(&token));
        assert!(
            preview["preview"]["summary"]
                .as_str()
                .unwrap()
                .contains("possible secrets")
        );
        assert_eq!(
            accepted(&w.db, &w.room, None)?.acceptance_reason,
            Some(token.clone())
        );
        let status = work::apply(&w.db, &w.room, work::Command::Status, None)?;
        assert!(!status.to_string().contains(&token));
        assert_eq!(status["result"]["acceptance_reason"], "[removed]");
        Ok(())
    }

    #[test]
    fn adoption_after_a_shallow_branch_moves() -> Result<()> {
        let mut w = project_world(true);
        w.accept();
        commit(&w.project, "other", "advanced");
        let preview = w.branch("topic", None)?;
        assert_eq!(preview["preview"]["state"], "advanced");
        w.branch("topic", preview["preview"]["approval"].as_str())?;
        Ok(())
    }

    #[test]
    fn a_moved_target_needs_a_new_preview_and_a_conflict_comes_with_a_way_out() -> Result<()> {
        let mut w = World::accepted();
        let p = w.project.clone();
        let stale = w.code("topic");

        // The target moves on without touching the same lines.
        commit(&p, "other", "moved on\n");
        assert!(fails(w.branch("topic", Some(&stale))).contains("Preview again"));
        assert!(!w.refs().contains("topic") && !w.has(&w.revision));
        let preview = w.branch("topic", None)?["preview"].clone();
        assert!(
            preview["summary"]
                .as_str()
                .unwrap()
                .contains("Tests passed")
        );
        assert_eq!(
            (&preview["state"], &preview["behind"], &preview["conflicts"]),
            (&json!("advanced"), &json!(1), &json!([]))
        );
        let text = preview["summary"].as_str().unwrap();
        assert!(text.contains("no textual conflict") && text.contains("new revision"));
        let clean = preview["approval"].as_str().unwrap().to_owned();

        // Now it changes the same line. Finding that out writes nothing into the project.
        let main = commit(&p, "f", "one\nmine\n");
        // The first name for the resolution is taken; the owner has work in progress.
        sh(&p, &["branch", "-q", "topic-resolved/test"]);
        fs::create_dir(w.root.join("topic-resolved-2"))?;
        fs::write(p.join("other"), "work in progress\n")?;
        let busy = w.checkout_state();
        let objects = sh(&p, &["count-objects", "-v"]);
        let refs = w.refs();
        assert!(fails(w.branch("topic", Some(&clean))).contains("Preview again"));
        let preview = w.branch("topic", None)?["preview"].clone();
        assert!(
            preview["summary"]
                .as_str()
                .unwrap()
                .contains("Tests passed")
        );
        assert_eq!(
            (&preview["state"], &preview["behind"], &preview["conflicts"]),
            (&json!("conflict"), &json!(2), &json!(["f"]))
        );
        let steps = preview["steps"].to_string();
        for part in [
            "conflicts in 1 file(s): f.",
            "git worktree add ../topic-resolved-3 -b topic-resolved-3 topic",
            "git merge main",
            "new revision without approval",
            "checked again",
        ] {
            assert!(steps.contains(part), "{part}: {steps}");
        }
        assert_eq!(
            (sh(&p, &["count-objects", "-v"]), w.refs()),
            (objects, refs)
        );
        assert_eq!(preview["resolve"], "topic-resolved-3");

        // The accepted commit itself can still be kept as a branch: unchanged, unmerged.
        let code = preview["approval"].as_str().unwrap();
        let done = w.branch("topic", Some(code))?;
        assert_eq!(done["state"], "conflict");
        w.adopted("topic");
        assert_eq!(
            sh(&p, &["rev-parse", "HEAD", "refs/heads/main"]),
            format!("{main}\n{main}")
        );
        assert_eq!(fs::read_to_string(p.join("f"))?, "one\nmine\n");

        // The owner follows the steps as shown. The checkout in use, with its
        // edit, is not involved. The resolved commit is new: the old acceptance
        // takes it nowhere, neither here nor in the engine.
        sh(
            &p,
            &[
                "worktree",
                "add",
                "-q",
                "../topic-resolved-3",
                "-b",
                "topic-resolved-3",
                "topic",
            ],
        );
        let tree = w.root.join("topic-resolved-3");
        let merge = Command::new("git")
            .current_dir(&tree)
            .args(["merge", "-q", "main"])
            .output()?;
        assert!(!merge.status.success(), "the predicted conflict is real");
        let resolved = commit(&tree, "f", "one\nmine\ntwo\n");
        assert_eq!(w.checkout_state(), busy);
        let err = fails(w.run(Op::Branch {
            id: w.room.clone(),
            revision: Some(resolved.clone()),
            source: Some("app".into()),
            branch: Some("again".into()),
            onto: None,
            author: None,
            message: None,
            ticket: None,
            approve: None,
        }));
        assert!(
            err.contains("not the accepted one") && err.contains("new review"),
            "{err}"
        );
        let forged = Action::Adopt {
            id: w.room.clone(),
            ticket: Some("ticket-1".into()),
            record: Some(Record {
                ticket: "ticket-1".into(),
                stamp: w.stamp.clone(),
                revision: resolved.clone(),
                commit: Some(resolved.clone()),
                source: "app".into(),
                branch: "again".into(),
                onto: None,
                state: State::Current,
            }),
        };
        let err = fails(crate::apply(&mut w.db, forged));
        assert!(err.contains("Acceptance covers only"), "{err}");
        assert_eq!(accepted(&w.db, &w.room, None)?.adopted.len(), 1);

        // A branch that moved after adoption is not handed over either.
        let handover = |w: &mut World| {
            w.run(Op::Handover {
                id: w.room.clone(),
                source: Some("app".into()),
                branch: Some("topic".into()),
                remote: "origin".into(),
                ticket: None,
            })
        };
        handover(&mut w)?;
        sh(&p, &["branch", "-q", "-f", "topic", &resolved]);
        let err = fails(handover(&mut w));
        assert!(
            err.contains("moved") && err.contains("Acceptance covers only"),
            "{err}"
        );
        Ok(())
    }

    #[test]
    fn wrong_revision_wrong_target_and_missing_rights_are_refused() -> Result<()> {
        let mut w = World::accepted();
        let (state, refs) = (w.checkout_state(), w.refs());
        let op = |w: &World, revision: &str, source: &str, branch: &str, onto: Option<&str>| {
            Op::Branch {
                id: w.room.clone(),
                revision: Some(revision.into()),
                source: Some(source.into()),
                branch: Some(branch.into()),
                onto: onto.map(str::to_owned),
                author: None,
                message: None,
                ticket: None,
                approve: None,
            }
        };

        // An agent's job can neither read the acceptance nor record an adoption.
        let read = Action::Adopt {
            id: w.room.clone(),
            ticket: None,
            record: None,
        };
        assert!(crate::check_actor(Some("job"), &read).is_err());

        // Only the accepted commit, named in full.
        for other in [w.base.clone(), w.revision[..12].to_owned(), "HEAD".into()] {
            let request = op(&w, &other, "app", "topic", None);
            let err = fails(w.run(request));
            assert!(err.contains("not the accepted one"), "{err}");
        }
        let request = Op::Branch {
            id: w.room.clone(),
            revision: Some(w.revision.clone()),
            source: Some("app".into()),
            branch: Some("topic".into()),
            onto: None,
            author: None,
            message: None,
            ticket: Some("another".into()),
            approve: None,
        };
        assert!(fails(w.run(request)).contains("No accepted work"));

        // The retained checkout changed after acceptance: it no longer is what was reviewed.
        let code = w.code("topic");
        fs::write(w.checkout.join("extra"), "x")?;
        for approve in [None, Some(code.as_str())] {
            assert!(fails(w.branch("topic", approve)).contains("retained checkout"));
        }
        fs::remove_file(w.checkout.join("extra"))?;
        sh(&w.checkout, &["commit", "-q", "--amend", "-m", "reworded"]);
        assert!(fails(w.branch("topic", Some(&code))).contains("retained checkout"));
        sh(&w.checkout, &["checkout", "-q", "--detach", &w.revision]);
        assert_eq!(w.code("topic"), code, "restored: the same preview again");

        // Targets: only a registered checkout of the owner that knows the base.
        let request = op(&w, &w.revision, "nope", "topic", None);
        assert!(fails(w.run(request)).contains("Unknown source"));
        let mut managed = sources::list(&w.db)?;
        managed[0].managed = true;
        managed[0].remote = Some("https://example.invalid/app.git".into());
        let request = op(&w, &w.revision, "app", "topic", None);
        let err = fails(run(request, managed, |a| crate::apply(&mut w.db, a)));
        assert!(err.contains("only mirrors"), "{err}");
        let elsewhere = w.root.join("elsewhere");
        fs::create_dir(&elsewhere)?;
        sh(&elsewhere, &["init", "-q", "-b", "main"]);
        commit(&elsewhere, "f", "unrelated\n");
        let entries = sources::list(&w.db)?;
        sources::run(
            &w.root.join("home/sources"),
            sources::Op::Local {
                name: "elsewhere".into(),
                path: elsewhere.clone(),
            },
            entries,
            |a| crate::apply(&mut w.db, a),
        )?;
        let request = op(&w, &w.revision, "elsewhere", "topic", None);
        let err = fails(w.run(request));
        assert!(err.contains("does not contain"), "{err}");
        assert_eq!(
            sh(&elsewhere, &["for-each-ref", "--format=%(refname)"]),
            "refs/heads/main"
        );

        // Names.
        for bad in ["-x", "a..b", "a b", "topic.lock", ""] {
            let request = op(&w, &w.revision, "app", bad, None);
            assert!(w.run(request).is_err(), "{bad}");
        }
        let request = op(&w, &w.revision, "app", "topic", Some("release"));
        let err = fails(w.run(request));
        assert!(err.contains("Branch release not found"), "{err}");
        assert_eq!(
            (w.checkout_state(), w.refs()),
            (state.clone(), refs.clone())
        );

        // No write access to the project's Git folder: named, and nothing half done.
        if !rustix::process::geteuid().is_root() {
            let lock = |dir: &Path, mode: u32| {
                let mut stack = vec![dir.to_path_buf()];
                while let Some(d) = stack.pop() {
                    for item in fs::read_dir(&d).unwrap().flatten() {
                        if item.file_type().unwrap().is_dir() {
                            stack.push(item.path());
                        }
                    }
                    fs::set_permissions(&d, fs::Permissions::from_mode(mode)).unwrap();
                }
            };
            for part in ["objects", "refs"] {
                let dir = w.project.join(".git").join(part);
                lock(&dir, 0o555);
                let err = fails(w.branch("topic", Some(&code)));
                lock(&dir, 0o755);
                assert!(
                    err.contains("Check access to its Git folder"),
                    "{part}: {err}"
                );
                assert_eq!(
                    (w.checkout_state(), w.refs()),
                    (state.clone(), refs.clone())
                );
            }
        }
        // The engine refuses the record after the branch exists: the branch
        // made here is taken back.
        let mut calls = 0;
        let entries = sources::list(&w.db)?;
        let request = |w: &World, approve: Option<String>| Op::Branch {
            id: w.room.clone(),
            revision: Some(w.revision.clone()),
            source: Some("app".into()),
            branch: Some("topic".into()),
            onto: None,
            author: None,
            message: None,
            ticket: None,
            approve,
        };
        let lost = run(request(&w, Some(code.clone())), entries, |a| {
            calls += 1;
            match a {
                Action::Adopt {
                    record: Some(_), ..
                } => anyhow::bail!("engine refused"),
                a => crate::apply(&mut w.db, a),
            }
        });
        assert!(fails(lost).contains("engine refused") && calls == 3);
        assert_eq!(
            (w.checkout_state(), w.refs()),
            (state.clone(), refs.clone())
        );

        // The engine is gone after the branch exists: nobody knows whether the
        // record was stored. The branch stays and the error names the way on.
        let mut calls = 0;
        let entries = sources::list(&w.db)?;
        let gone = run(request(&w, Some(code.clone())), entries, |a| {
            calls += 1;
            match calls {
                1 => crate::apply(&mut w.db, a),
                _ => anyhow::bail!("engine gone"),
            }
        });
        let err = fails(gone);
        assert!(
            err.contains("engine gone") && err.contains("approve once more"),
            "{err}"
        );
        w.adopted("topic");
        assert_eq!(calls, 3);
        assert_eq!(w.checkout_state(), state);
        assert!(accepted(&w.db, &w.room, None)?.adopted.is_empty());
        let handover = Op::Handover {
            id: w.room.clone(),
            source: Some("app".into()),
            branch: Some("topic".into()),
            remote: "origin".into(),
            ticket: None,
        };
        assert!(fails(w.run(handover.clone())).contains("Adopt it first"));

        // No dead end: the old approval is void, the new preview says that only
        // the record is missing, and approving it completes the adoption.
        assert!(fails(w.branch("topic", Some(&code))).contains("Preview again"));
        // Also while the branch is checked out, once the target is named.
        sh(&w.project, &["symbolic-ref", "HEAD", "refs/heads/topic"]);
        assert!(fails(w.branch("topic", None)).contains("--onto"));
        let mut named = request(&w, None);
        if let Op::Branch { onto, .. } = &mut named {
            *onto = Some("main".into());
        }
        assert_eq!(w.run(named)?["preview"]["exists"], true);
        sh(&w.project, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        let preview = w.branch("topic", None)?["preview"].clone();
        assert!(
            preview["summary"]
                .as_str()
                .unwrap()
                .contains("Tests passed")
        );
        assert_eq!(preview["exists"], true);
        assert!(
            preview["summary"]
                .as_str()
                .unwrap()
                .contains("Approval only adds the record")
        );
        let before = w.refs();
        w.branch("topic", preview["approval"].as_str())?;
        assert_eq!((w.checkout_state(), w.refs()), (state, before));
        assert_eq!(accepted(&w.db, &w.room, None)?.adopted.len(), 1);
        w.run(handover)?;
        assert!(fails(w.branch("topic", None)).contains("Nothing to do"));
        // A branch of that name at any other commit is still never touched.
        sh(&w.project, &["branch", "-q", "other", &w.base]);
        assert!(fails(w.branch("other", None)).contains("never moved"));
        Ok(())
    }

    #[test]
    fn handover_masks_private_words() {
        for path in [
            "file:///etc/app",
            "/srv/app",
            "/opt/app",
            "/mnt/app",
            "/var/app",
            r#"dir="/var/lib/app""#,
            "[log](file:///var/log/app)",
            "[diagnostics](/home/ana/client/report.log)",
            "host:/home/ana/client",
            "main.rs,/home/ana/client",
            "-I/home/ana/sdk/include",
            "CFLAGS=-isystem/opt/sdk/include",
            "`-L/home/ana/lib`",
            "file:/home/ana/client",
            r"C:\Users\Alice\private",
            "C:/Users/Alice/private",
            r#"dir="d:/work""#,
            "fe80::1%eth0",
            "::1,",
            "http://[2001:db8::7]:8080/x",
            "2001:db8::7.",
            "fdab::dead:beef",
            "10.1.2.3,10.1.2.4",
            "10.1.2.3-10.1.2.9",
            "[10.1.2.3];ok",
        ] {
            assert_eq!(public_text(path, "room", 72), "[private]", "{path}");
        }
        for word in [
            "std::fs",
            "mod2::add",
            "a::b",
            "12:30:45",
            "src/a.rs:12:3",
            "https://example.com/x",
            "https://example.com:8080/home/x",
            "app/[slug]/home/page.tsx",
        ] {
            assert_eq!(public_text(word, "room", 72), word);
        }
    }

    #[test]
    fn handover_without_the_writer_checkout() -> Result<()> {
        let mut w = World::accepted();
        let code = w.code("topic");
        w.branch("topic", Some(&code))?;
        sh(
            &w.project,
            &["remote", "add", "origin", "git@github.com:Acme/App.git"],
        );
        // Quarantined, then expired.
        for result in [
            "json_set(json_remove(result,'$.checkout'),'$.quarantine','moved')",
            "json_remove(result,'$.quarantine')",
        ] {
            w.db.execute(&format!("UPDATE work_orders SET result={result},plan=json_set(plan,'$.task',char(10)||'## Fix the parser')"),[])?;
            let plan = w.run(Op::Handover {
                id: w.room.clone(),
                source: None,
                branch: None,
                remote: "origin".into(),
                ticket: None,
            })?;
            // A pull request needs a title even if the task starts with a blank line.
            assert!(plan.to_string().contains("--title 'Fix the parser'"));
            assert!(w.branch("another", None).is_err());
        }
        Ok(())
    }

    #[test]
    fn handover_is_a_plan_for_a_person_and_contacts_nothing() -> Result<()> {
        let mut w = World::accepted();
        let p = w.project.clone();
        let handover = |w: &mut World, branch: &str, remote: &str| {
            w.run(Op::Handover {
                id: w.room.clone(),
                source: Some("app".into()),
                branch: Some(branch.into()),
                remote: remote.into(),
                ticket: None,
            })
        };
        assert!(fails(handover(&mut w, "topic", "origin")).contains("Adopt it first"));
        let code = w.code("topic");
        w.branch("topic", Some(&code))?;
        let commit = w.adopted("topic");
        assert!(fails(handover(&mut w, "main", "origin")).contains("Adopt it first"));

        // A real remote on disk proves that nothing is sent.
        let bare = w.root.join("remote.git");
        sh(&w.root, &["init", "-q", "--bare", bare.to_str().unwrap()]);
        sh(&p, &["remote", "add", "disk", bare.to_str().unwrap()]);
        sh(
            &p,
            &["remote", "add", "origin", "git@github.com:Acme/App.git"],
        );
        sh(
            &p,
            &[
                "remote",
                "add",
                "secret",
                "https://me:hunter2@example.invalid/app.git",
            ],
        );
        let refs = w.refs();

        let plan = handover(&mut w, "topic", "origin")?["handover"].clone();
        assert_eq!(plan["secrets"]["count"], 0);
        let body = plan["pull_request"]["body"].as_str().unwrap();
        for part in [
            "Criteria: two lines",
            "Review: pass · claude:sonnet:high",
            "Corrections: 0",
            "Acceptance reason: Tests passed",
            &format!("Commit {commit} on base {}.", w.base),
            &format!(
                "exactly that of the reviewed commit {}: same tree",
                w.revision
            ),
        ] {
            assert!(body.contains(part), "{body}");
        }
        assert!(!body.contains("CHECKED") && !body.contains("Project test"));
        assert_eq!(
            (
                &plan["revision"],
                &plan["commit"],
                &plan["cwd"],
                &plan["onto"]
            ),
            (
                &json!(w.revision),
                &json!(commit),
                &json!(p),
                &json!("main")
            )
        );
        let commands = plan["commands"].as_array().unwrap();
        assert_eq!(
            commands[0]["argv"],
            json!(["git", "rev-parse", "refs/heads/topic"])
        );
        assert_eq!(
            commands[2]["argv"],
            json!([
                "git",
                "push",
                "--no-follow-tags",
                "--force-with-lease=refs/heads/topic:",
                "origin",
                format!("{commit}:refs/heads/topic")
            ])
        );
        let pr = &commands[3];
        assert_eq!(
            pr["argv"].as_array().unwrap()[..9],
            json!([
                "gh", "pr", "create", "--repo", "acme/app", "--base", "main", "--head", "topic"
            ])
            .as_array()
            .unwrap()[..]
        );
        // The shown line is the argv: a title cannot smuggle a command into a shell.
        assert!(
            pr["text"]
                .as_str()
                .unwrap()
                .contains(r"--title 'Add the owner'\''s `$(second)` line' --body '")
        );
        assert_eq!(
            plan["pull_request"]["title"],
            "Add the owner's `$(second)` line"
        );
        assert!(plan["note"].as_str().unwrap().contains("ran none of them"));
        // Every surface shows this one text: the note and each command as built.
        let text = plan["summary"].as_str().unwrap();
        assert!(text.starts_with(plan["note"].as_str().unwrap()));
        for c in commands {
            assert!(text.contains(c["text"].as_str().unwrap()));
        }

        let disk = handover(&mut w, "topic", "disk")?["handover"].clone();
        assert_eq!(disk["commands"].as_array().unwrap().len(), 3);
        assert!(
            disk["missing"][0]
                .as_str()
                .unwrap()
                .contains("not on GitHub")
        );
        let none = handover(&mut w, "topic", "upstream")?["handover"].clone();
        assert_eq!(
            none["commands"].as_array().unwrap().len(),
            2,
            "no push without a remote"
        );
        assert!(
            none["missing"][0]
                .as_str()
                .unwrap()
                .contains("no remote named upstream")
        );
        let secret = handover(&mut w, "topic", "secret")?;
        assert!(secret["handover"]["url"].is_null() && !secret.to_string().contains("hunter2"));
        assert!(handover(&mut w, "topic", "--upload-pack=x").is_err());
        let token = ["gh", "p_", &"Za7b".repeat(9)].concat();
        let mut work = accepted(&w.db, &w.room, None)?;
        work.task = format!("{} {token}", "a".repeat(60));
        let target = sources::list(&w.db)?
            .into_iter()
            .find(|e| e.name == "app")
            .unwrap();
        let masked = super::handover(&work, &target, &work.adopted[0], "origin")?;
        assert_eq!(masked["handover"]["secrets"]["count"], 1);
        assert!(!masked.to_string().contains(&token[..9]));
        work.task = format!("Fix /home/user 10.0.0.7 {}", work.room);
        let masked = super::handover(&work, &target, &work.adopted[0], "origin")?;
        assert_eq!(
            masked["handover"]["pull_request"]["title"],
            "Fix [private] [private] [private]"
        );
        work.task = format!(
            "## @here ![alt](url) <!-- hide --> {} /tmp/private 10.0.0.7:80 src/zeit.py fixes #12",
            work.room
        );
        work.evidence = evidence(
            &json!({"criteria":"checks","policy":{"test":["cargo","test"]}}),
            &json!({"accepted":work.revision,"history":[
            {"role":"reviewer","revision":"old","verdict":"fix","profile":"old-review"},
            {"role":"writer","verdict":"question","finding":"Why?","answer":"Keep it"},
            {"role":"writer","revision":work.revision,"test_status":"passed","red_green":"proven","test_output":"private"},
            {"role":"reviewer","profile":"first","revision":work.revision,"verdict":"pass",
             "coverage":{"checked":"unit cases\n# injected","not_checked":format!("{} session-id {}",token,"x".repeat(30000))}},
            {"role":"reviewer","profile":"second","revision":work.revision,"verdict":"pass"}]}),
        );
        let out = super::handover(&work, &target, &work.adopted[0], "origin")?;
        let body = out["handover"]["pull_request"]["body"].as_str().unwrap();
        assert!(body.len() < 2000);
        for part in [
            "Corrections: 1",
            "Question: Why?",
            "Owner answer: Keep it",
            "passed · cargo test",
            "fails without the change",
            "pass · first",
            "pass · second",
            "CHECKED: unit cases injected",
            "NOT CHECKED:",
            "src/zeit.py fixes #12",
        ] {
            assert!(body.contains(part), "{body}");
        }
        for part in [
            "old-review",
            "@here",
            "![",
            "<!--",
            "##",
            "/tmp/",
            "10.0.0.7",
            &work.room,
            &token,
        ] {
            assert!(!body.contains(part), "{body}");
        }
        assert_eq!(out["handover"]["secrets"]["count"], 1);

        assert_eq!(w.refs(), refs, "no remote-tracking branch appeared");
        assert!(
            sh(&bare, &["for-each-ref"]).is_empty(),
            "nothing was pushed"
        );
        assert!(!p.join(".git/FETCH_HEAD").exists());

        // The person runs the prepared push: it creates the branch, and it is
        // refused once the remote has a branch of that name, even an older one.
        let push = |argv: &Value| {
            let words: Vec<&str> = argv
                .as_array()
                .unwrap()
                .iter()
                .flat_map(Value::as_str)
                .collect();
            Command::new(words[0])
                .current_dir(&p)
                .args(&words[1..])
                .output()
                .unwrap()
                .status
                .success()
        };
        let argv = &disk["commands"][2]["argv"];
        sh(&p, &["update-ref", "refs/heads/topic", &w.base]);
        sh(&p, &["config", "push.followTags", "true"]);
        sh(&p, &["tag", "-a", "internal", "-m", "private", &w.base]);
        assert!(push(argv));
        assert!(sh(&bare, &["tag", "--list"]).is_empty());
        assert_eq!(sh(&bare, &["rev-parse", "refs/heads/topic"]), commit);
        sh(&bare, &["update-ref", "refs/heads/topic", &w.base]);
        assert!(!push(argv), "not even a fast-forward of an existing branch");
        assert_eq!(sh(&bare, &["rev-parse", "refs/heads/topic"]), w.base);
        Ok(())
    }

    #[test]
    fn handover_hides_secrets_in_remote_paths() -> Result<()> {
        let mut w = World::accepted();
        let code = w.code("topic");
        w.branch("topic", Some(&code))?;
        let work = accepted(&w.db, &w.room, None)?;
        let target = sources::list(&w.db)?.remove(0);
        let token = ["gh", "p_", &"Za7b".repeat(9)].concat();
        let address = format!("https://github.com/acme/{token}");
        let plain = "https://github.com/acme/app";
        for (fetch, push) in [(plain, &address[..]), (&address[..], &address[..])] {
            sh(&w.project, &["config", "remote.origin.url", fetch]);
            sh(&w.project, &["config", "remote.origin.pushurl", push]);
            let plan = super::handover(&work, &target, &work.adopted[0], "origin")?;
            assert!(!plan.to_string().contains(&token));
            let plan = &plan["handover"];
            assert_eq!(plan["secrets"]["count"], 1);
            assert_eq!(plan["url"].is_null(), fetch == address);
            if fetch != push {
                assert!(
                    plan["summary"]
                        .as_str()
                        .unwrap()
                        .contains("an address not shown here")
                );
            }
        }
        Ok(())
    }

    #[test]
    fn a_pull_request_names_the_repository_the_push_reaches() -> Result<()> {
        let mut w = World::accepted();
        let code = w.code("topic");
        w.branch("topic", Some(&code))?;
        let p = w.project.clone();
        sh(
            &p,
            &["remote", "add", "origin", "https://github.com/acme/app"],
        );
        let work = accepted(&w.db, &w.room, None)?;
        let target = sources::list(&w.db)?.remove(0);
        // Each address replaces the push addresses before it.
        for (address, head) in [
            ("git@github.com:ana/app.git", Some("ana:topic")),
            ("git@github.com:acme/app.git", Some("topic")),
            ("ssh://git@github.com:22/acme/app.git", Some("topic")),
            ("https://github.com:443/ana/app.git", Some("ana:topic")),
            ("ssh://git@github.com:2222/acme/app.git", None),
            ("git@github.com:ana/other.git", None),
            ("https://git.example.org/ana/app.git", None),
            ("https://ana:hunter2@git.example.org/ana/app.git", None),
        ] {
            sh(&p, &["config", "remote.origin.pushurl", address]);
            let plan = super::handover(&work, &target, &work.adopted[0], "origin")?;
            let plan = &plan["handover"];
            let commands = plan["commands"].as_array().unwrap();
            assert!(!plan.to_string().contains("hunter2"));
            if !address.contains("hunter2") {
                assert!(
                    commands[2]["purpose"].as_str().unwrap().contains(address),
                    "{address}"
                );
            }
            match head {
                Some(head) => {
                    assert_eq!(
                        commands[3]["argv"].as_array().unwrap()[4..9],
                        json!(["acme/app", "--base", "main", "--head", head])
                            .as_array()
                            .unwrap()[..]
                    );
                    assert_eq!(plan["pull_request"]["head"], head);
                }
                None => {
                    assert_eq!(commands.len(), 3, "{address}");
                    assert!(
                        plan["missing"][0]
                            .as_str()
                            .unwrap()
                            .contains("pushes elsewhere")
                    );
                }
            }
        }
        // A mirror beside the repository itself changes nothing for the pull request.
        sh(
            &p,
            &[
                "config",
                "--add",
                "remote.origin.pushurl",
                "git@github.com:acme/app.git",
            ],
        );
        let plan = super::handover(&work, &target, &work.adopted[0], "origin")?;
        assert_eq!(plan["handover"]["pull_request"]["head"], "topic");
        assert_eq!(plan["handover"]["commands"].as_array().unwrap().len(), 4);
        // A second address of the remote is a mirror. The first one is fetched.
        sh(&p, &["config", "--unset-all", "remote.origin.pushurl"]);
        let mirror = "https://github.com/ana/app";
        sh(&p, &["config", "--add", "remote.origin.url", mirror]);
        let plan = super::handover(&work, &target, &work.adopted[0], "origin")?;
        let argv = &plan["handover"]["commands"][3]["argv"];
        assert_eq!(argv[4], "acme/app", "{argv}");
        Ok(())
    }

    #[test]
    fn handover_shows_commits_the_target_lacks_before_the_reviewed_base() -> Result<()> {
        let mut w = World::accepted();
        let p = w.project.clone();
        let code = w.code("topic");
        w.branch("topic", Some(&code))?;
        let commit = w.adopted("topic");
        let read = |w: &mut World| -> Result<(String, String)> {
            let plan = w.run(Op::Handover {
                id: w.room.clone(),
                source: None,
                branch: None,
                remote: "origin".into(),
                ticket: None,
            })?;
            let read = &plan["handover"]["commands"][1];
            Ok((
                read["purpose"].as_str().unwrap().into(),
                read["argv"][3].as_str().unwrap().into(),
            ))
        };
        let (purpose, range) = read(&mut w)?;
        assert_eq!(purpose, "Read what would be published");
        assert_eq!(range, format!("{}..{commit}", w.base));
        // The remote's branch as last fetched is one commit behind the base.
        let tracking = "refs/remotes/origin/main";
        sh(&p, &["update-ref", tracking, &format!("{}~1", w.base)]);
        let (purpose, range) = read(&mut w)?;
        assert!(
            purpose.contains("1 earlier commit(s)") && purpose.contains("outside this review"),
            "{purpose}"
        );
        // A later fetch moves the branch, so the range names the counted commit.
        let behind = sh(&p, &["rev-parse", tracking]);
        assert!(purpose.contains(tracking), "{purpose}");
        assert_eq!(range, format!("{behind}..{commit}"));
        // Without one the local target branch counts.
        sh(&p, &["update-ref", "-d", tracking]);
        sh(&p, &["checkout", "-qb", "work"]);
        sh(&p, &["branch", "-f", "main", &format!("{}~1", w.base)]);
        let (purpose, range) = read(&mut w)?;
        assert!(purpose.contains("refs/heads/main"), "{purpose}");
        assert_eq!(range, format!("{behind}..{commit}"));
        Ok(())
    }

    #[test]
    fn a_branch_adopted_again_is_the_latest_adoption() -> Result<()> {
        let mut w = World::accepted();
        for branch in ["alpha", "beta"] {
            let code = w.code(branch);
            w.branch(branch, Some(&code))?;
        }
        sh(&w.project, &["branch", "-qD", "alpha"]);
        let code = w.code("alpha");
        w.branch("alpha", Some(&code))?;
        let latest = Op::Handover {
            id: w.room.clone(),
            source: None,
            branch: None,
            remote: "origin".into(),
            ticket: None,
        };
        assert_eq!(w.run(latest)?["handover"]["branch"], "alpha");
        // The engine may get the same record twice. It keeps one.
        let known = accepted(&w.db, &w.room, None)?.adopted;
        assert_eq!(known.len(), 2);
        record(&w.db, &w.room, &known[1])?;
        assert_eq!(accepted(&w.db, &w.room, None)?.adopted, known);
        Ok(())
    }

    #[test]
    fn a_conflict_with_the_at_branch_names_its_full_ref() -> Result<()> {
        let mut w = World::accepted();
        sh(&w.project, &["checkout", "-qb", "@"]);
        commit(&w.project, "f", "one\nthree\n");
        let preview = w.branch("late", None)?["preview"].clone();
        assert_eq!(preview["state"], "conflict");
        let summary = preview["summary"].as_str().unwrap();
        assert!(summary.contains("`git merge refs/heads/@`"), "{summary}");
        Ok(())
    }

    #[test]
    fn a_leading_space_stays_in_the_first_file_name() -> Result<()> {
        let mut w = world();
        let old = std::mem::replace(&mut w.revision, commit(&w.checkout, " a", "x\n"));
        w.db.execute(
            "UPDATE work_orders SET result=replace(result,?,?)",
            params![old, w.revision],
        )?;
        w.accept();
        let preview = w.branch("topic", None)?["preview"].take();
        assert_eq!(preview["files"], json!([" a", "f"]));
        Ok(())
    }

    #[test]
    fn a_tag_of_the_same_name_does_not_replace_the_target_branch() -> Result<()> {
        let mut w = World::accepted();
        sh(&w.project, &["tag", "main"]);
        assert_eq!(w.branch("topic", None)?["preview"]["onto"], "main");
        commit(&w.project, "f", "one\nthree\n");
        let preview = w.branch("topic", None)?["preview"].clone();
        assert_eq!(preview["state"], "conflict");
        let summary = preview["summary"].as_str().unwrap();
        assert!(summary.contains("`git merge refs/heads/main`"), "{summary}");
        assert!(summary.contains("-b topic-resolved topic`"), "{summary}");
        sh(&w.project, &["tag", "topic", &w.base]);
        let tagged = w.branch("topic", None)?["preview"]["summary"].clone();
        let full = "-b topic-resolved refs/heads/topic`";
        assert!(tagged.as_str().unwrap().contains(full), "{tagged}");
        sh(&w.project, &["tag", "-d", "topic"]);
        // The steps changed with the tag: a code for the other wording is void.
        sh(&w.project, &["tag", "-d", "main"]);
        let error = fails(w.branch("topic", preview["approval"].as_str()));
        assert!(error.contains("Preview again"), "{error}");
        Ok(())
    }

    #[test]
    fn the_next_command_names_the_previewed_assignment() -> Result<()> {
        let mut w = World::accepted();
        let request = |w: &World, ticket: Option<&str>| Op::Branch {
            id: w.room.clone(),
            revision: None,
            source: None,
            branch: None,
            onto: None,
            author: None,
            message: None,
            ticket: ticket.map(str::to_owned),
            approve: None,
        };
        let op = request(&w, Some("ticket-1"));
        let next = w.run(op)?["next"].as_str().unwrap().to_owned();
        assert!(next.contains(" --ticket=ticket-1 --approve "), "{next}");
        let op = request(&w, None);
        let next = w.run(op)?["next"].as_str().unwrap().to_owned();
        assert_eq!(next.matches("--ticket").count(), 1, "{next}");
        Ok(())
    }

    #[test]
    fn a_branch_name_below_or_above_another_branch_is_refused_in_the_preview() -> Result<()> {
        let mut w = World::accepted();
        sh(&w.project, &["branch", "fix"]);
        sh(&w.project, &["branch", "area/one"]);
        for (wanted, other) in [("fix/queue", "fix"), ("area", "area/one")] {
            let error = fails(w.branch(wanted, None));
            assert!(
                error.contains(&format!("next to refs/heads/{other}.")),
                "{wanted}: {error}"
            );
        }
        // Git also allows names that are not UTF-8.
        sh(&w.project, &["pack-refs", "--all"]);
        let packed = w.project.join(".git/packed-refs");
        let mut refs = fs::read(&packed)?;
        refs.extend([w.base.as_bytes(), b" refs/heads/z\xff\n"].concat());
        fs::write(&packed, refs)?;
        w.branch("fixed", None)?;
        w.branch("area/two", None)?;
        Ok(())
    }

    #[test]
    fn work_can_be_meant_for_any_branch_git_allows() -> Result<()> {
        for name in ["feature/prüfung", "fix#12", "a;b"] {
            let mut w = World::accepted();
            sh(&w.project, &["checkout", "-qb", name]);
            let code = w.code("topic");
            assert_eq!(w.branch("topic", Some(&code))?["onto"], name);
            let request = Op::Branch {
                id: w.room.clone(),
                revision: None,
                source: None,
                branch: Some("named".into()),
                onto: Some(name.into()),
                author: None,
                message: None,
                ticket: None,
                approve: None,
            };
            assert_eq!(w.run(request)?["preview"]["onto"], name);
            let known = accepted(&w.db, &w.room, None)?.adopted;
            let bad = Record {
                branch: "other".into(),
                onto: Some("a..b".into()),
                ..known[0].clone()
            };
            assert!(record(&w.db, &w.room, &bad).is_err());
            // The shown merge command keeps such a name in one word.
            commit(&w.project, "f", "one\nthree\n");
            let preview = w.branch("late", None)?["preview"].clone();
            assert_eq!(preview["state"], "conflict");
            assert!(
                preview["summary"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("`git merge {}`", quote(name)))
            );
        }
        Ok(())
    }

    #[test]
    fn a_parent_repository_cannot_receive_the_branch() -> Result<()> {
        let w = World::accepted();
        let work = accepted(&w.db, &w.room, None)?;
        let entries = sources::list(&w.db)?;
        let target = &entries[0];
        let plan = plan(&work, target, &work.revision, "topic", None, None, None)?;
        fs::rename(w.project.join(".git"), w.root.join(".git"))?;
        assert!(fitting(&work, &entries).is_empty());
        assert!(create(&work, target, &plan).is_err());
        assert!(workspace::resolve_commit(&w.root, "topic").is_err());
        Ok(())
    }

    #[test]
    fn known_commit_checkout_and_branch_name_are_offered() -> Result<()> {
        let mut w = World::accepted();
        let bare = |w: &World| Op::Branch {
            id: w.room.clone(),
            revision: None,
            source: None,
            branch: None,
            onto: None,
            author: None,
            message: None,
            ticket: None,
            approve: None,
        };
        let name = format!("accepted-{}", &w.revision[..8]);
        let offer = w.run(Op::Offer {
            id: w.room.clone(),
            ticket: None,
        })?;
        assert_eq!(
            (
                &offer["revision"],
                &offer["branch"],
                &offer["message"],
                &offer["sources"][0]["name"],
                &offer["sources"][0]["author"]
            ),
            (
                &json!(w.revision),
                &json!(name),
                &json!("Add the owner's `$(second)` line"),
                &json!("app"),
                &json!("Olga <olga@example.org>")
            )
        );
        // Nothing to remember: the room is enough, and the preview shows the rest.
        let request = bare(&w);
        let preview = w.run(request)?["preview"].clone();
        assert_eq!(
            (&preview["revision"], &preview["source"], &preview["branch"]),
            (&json!(w.revision), &json!("app"), &json!(name))
        );
        let mut request = bare(&w);
        if let Op::Branch { approve, .. } = &mut request {
            *approve = preview["approval"].as_str().map(str::to_owned);
        }
        w.run(request)?;
        w.adopted(&name);
        let plan = w.run(Op::Handover {
            id: w.room.clone(),
            source: None,
            branch: None,
            remote: "origin".into(),
            ticket: None,
        })?;
        assert_eq!(plan["handover"]["branch"], name.as_str());

        // A second checkout of the same project: the owner chooses, nothing is guessed.
        let twin = w.root.join("twin");
        sh(
            &w.root,
            &["clone", "-q", w.project.to_str().unwrap(), "twin"],
        );
        let entries = sources::list(&w.db)?;
        sources::run(
            &w.root.join("home/sources"),
            sources::Op::Local {
                name: "twin".into(),
                path: twin,
            },
            entries,
            |a| crate::apply(&mut w.db, a),
        )?;
        let request = bare(&w);
        let err = fails(w.run(request));
        assert!(err.contains("Several checkouts fit: app, twin"), "{err}");
        Ok(())
    }

    #[test]
    fn long_listings_keep_their_real_count() {
        let out: String = (0..60).map(|n| format!("f{n}\0")).collect();
        let (shown, total) = listed(&format!("tree\0{out}"), 1);
        assert_eq!((shown.len(), total), (50, 60));
        assert!(named(&shown, total).ends_with("f49 and 10 more"));
        assert_eq!(named(&shown[..2], 2), "f0, f1");
    }

    #[test]
    fn shell_words_are_quoted() {
        for (word, shown) in [
            ("refs/heads/a:refs/heads/a", "refs/heads/a:refs/heads/a"),
            ("", "''"),
            ("it's $(x)", r"'it'\''s $(x)'"),
            ("two\nlines; rm -rf ~", "'two\nlines; rm -rf ~'"),
        ] {
            assert_eq!(quote(word), shown);
        }
    }
}
