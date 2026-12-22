//! Take accepted work into a local project. After the owner's `work accept`,
//! exactly that commit can become a new, named branch of a registered local
//! checkout: previewed first, then approved on its own. Nothing is checked
//! out, merged, pushed or overwritten, and no existing branch moves.
//! Git work runs in the owner's process. The engine names the accepted commit
//! and keeps the record. Contract for the surfaces: docs/development/git-handover.md.
use super::*;
use sources::Entry;

/// The accepted assignment of a room, as the engine holds it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Accepted {
    pub room: String,
    pub ticket: String,
    pub stamp: String,
    pub base: String,
    /// The commit the owner accepted. Nothing else is ever adopted.
    pub revision: String,
    /// Retained private checkout whose HEAD is that commit.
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
    pub revision: String,
    pub source: String,
    pub branch: String,
    /// Branch the work is meant for, None for a detached checkout.
    pub onto: Option<String>,
    pub state: State,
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
    /// Preview taking the accepted commit into a new branch of a registered local
    /// checkout. Repeat with --approve CODE to create the branch. Nothing is
    /// checked out, merged or pushed.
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
        checkout: field(&result["checkout"])?.into(),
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
        sources::valid_branch(onto)?;
    }
    if work.adopted.contains(rec) {
        return Ok(());
    }
    let mut list = work.adopted;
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
            ticket,
            approve,
        } => {
            let work = load(&mut store, &id, ticket)?;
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
            let plan = plan(&work, target, &revision, &branch, onto.as_deref())?;
            let Some(code) = approve else {
                let onto = onto.map(|o| format!(" --onto {o}")).unwrap_or_default();
                let next = format!(
                    "gladsheim adopt branch {id} --source {} --branch {branch}{onto} --approve {}",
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
                // stays: it names the accepted commit either way, and the next
                // preview offers to add the missing record.
                let known = load(&mut store, &id, Some(rec.ticket.clone())).map_err(|_| {
                    anyhow::anyhow!(
                        "{e:#}. Branch {branch} is in place. Preview and approve once more to complete the record"
                    )
                })?;
                if !known.adopted.contains(&rec) {
                    // The engine answered and refused: take back only the branch made here.
                    if !plan.exists {
                        let full = format!("refs/heads/{branch}");
                        let _ = workspace::git(
                            &target.path,
                            &["update-ref", "-d", &full, &work.revision],
                        );
                    }
                    return Err(e);
                }
            }
            Ok(
                json!({"result":"adopted","source":target.name,"path":target.path,
                "branch":branch,"revision":work.revision,"onto":plan.onto,"state":plan.state,
                "steps":plan.steps,
                "message":format!(
                    "Branch {branch} in {} now names the accepted commit {}. No file, no other branch and no remote changed.",
                    target.name, work.revision)}),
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
                .map(|e| json!({"name":e.name,"path":e.path,"branch":e.branch}))
                .collect();
            Ok(
                json!({"room":work.room,"ticket":work.ticket,"revision":work.revision,
                "base":work.base,"task":work.task,"sources":sources,
                "branch":suggested(&work),"adopted":work.adopted}),
            )
        }
    }
}

/// Branch name offered when the owner names none.
fn suggested(work: &Accepted) -> String {
    format!("accepted-{}", &work.revision[..8.min(work.revision.len())])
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

fn check_root(dir: &Path) -> Result<()> {
    ensure!(
        dir.canonicalize()
            .ok()
            .zip(workspace::repository_root(dir).ok())
            .is_some_and(|(real, root)| real == root),
        "{} is no longer the root of a Git checkout. Register it again",
        dir.display()
    );
    Ok(())
}

/// What the owner approves: every fact the decision rests on, and the code that binds them.
#[derive(Serialize, Debug)]
pub struct Plan {
    pub room: String,
    pub ticket: String,
    pub revision: String,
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
    /// Commits the accepted work adds to its base.
    pub commits: u64,
    /// Up to 50 changed paths; `files_total` counts all of them.
    pub files: Vec<String>,
    pub files_total: usize,
    pub conflicts: Vec<String>,
    pub conflicts_total: usize,
    /// The branch already names the accepted commit and only its record is
    /// missing, after an engine answer was lost. Approval then adds the record.
    pub exists: bool,
    /// Free branch name for resolving a conflict in a worktree of its own.
    pub resolve: Option<String>,
    pub steps: Vec<String>,
    pub summary: String,
    pub approval: String,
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
) -> Result<Plan> {
    let (name, dir) = (&target.name, &target.path);
    ensure!(
        revision == work.revision,
        "Revision {revision} is not the accepted one. Acceptance covers only {}. Submit any other revision for a new review",
        work.revision
    );
    // The retained checkout still holds exactly the accepted commit, unchanged.
    workspace::verify(&work.checkout, revision).context(
        "The retained checkout no longer holds the accepted commit unchanged. Inspect it and submit its revision for a new review",
    )?;
    let git = |args: &[&str]| workspace::git(dir, args);
    sources::valid_branch(branch)?;
    git(&["check-ref-format", "--branch", branch]).context("Use a plain branch name")?;
    let full = format!("refs/heads/{branch}");
    let existing = git(&["rev-parse", "--verify", "--quiet", &full]).ok();
    let recorded = work
        .adopted
        .iter()
        .any(|r| r.source == *name && r.branch == branch);
    // A branch that already names the accepted commit without a record is what an
    // adoption leaves when the engine's answer was lost: only the record is missing.
    let exists = existing.as_deref() == Some(revision);
    ensure!(
        !(exists && recorded),
        "Branch {branch} of {name} already holds this accepted commit and is recorded. Nothing to do"
    );
    // Also refused: an unborn HEAD on that name, which would change what the checkout shows.
    ensure!(
        (existing.is_none() || exists)
            && git(&["symbolic-ref", "--quiet", "HEAD"]).ok().as_deref() != Some(full.as_str()),
        "Branch {branch} exists in {name}. Choose a new name; an existing branch is never moved"
    );
    ensure!(
        git(&["cat-file", "-e", &format!("{}^{{commit}}", work.base)]).is_ok(),
        "{name} does not contain {}, the commit this work started from. Fetch or pull in that checkout, or choose the project the work belongs to",
        work.base
    );
    let (onto, tip) = match onto {
        Some(b) => {
            sources::valid_branch(b)?;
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
    let behind = count(format!("{revision}..{tip}"))?;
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
                revision,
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
    let changed = trial(&[
        "diff",
        "--name-only",
        "--no-renames",
        "-z",
        &work.base,
        revision,
        "--",
    ])?;
    let (files, files_total) = listed(&changed, 0);
    // A name for the resolution that is free as a branch and as a folder next to the checkout.
    let free = |c: &String| {
        git(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{c}"),
        ])
        .is_err()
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
    // one of them makes this preview invalid.
    let approval = sources::digest(&json!([
        "adopt",
        work.room,
        work.ticket,
        work.stamp,
        revision,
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
    };
    plan.steps = steps(&plan);
    plan.summary = [
        format!("Adopt accepted work into {name} ({}).", dir.display()),
        format!("commit    {revision}"),
        format!("base      {}", work.base),
        format!(
            "adds      {commits} commit(s), {files_total} file(s): {}",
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
        plan.summary
            .push_str(&format!("\nAcceptance reason · {reason}"));
    }
    Ok(plan)
}

/// What approval does and, when the target moved on, the safe way to a
/// resolved and newly reviewed revision.
fn steps(p: &Plan) -> Vec<String> {
    let (name, branch, revision, behind) = (&p.source, &p.branch, &p.revision, p.behind);
    let onto = p.onto.as_deref().unwrap_or(&p.tip);
    let untouched = format!(
        "No file in the checkout changes, {onto} stays where it is, nothing is merged or pushed."
    );
    let mut steps = vec![if p.exists {
        format!(
            "Branch {branch} in {name} already names {revision}, left by an adoption whose record was not confirmed. Approval only adds the record. {untouched}"
        )
    } else {
        format!("Approval creates branch {branch} at {revision} in {name}. {untouched}")
    }];
    let again = format!(
        "Acceptance covers only {revision}. A merged or rebased result is a new revision without approval."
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
                    "Resolve in a worktree of its own, so {branch} keeps the accepted commit and your checkout with its local changes stays as it is: in {name} run `git worktree add ../{} -b {resolve} {branch}`, then in that new folder `git merge {onto}`, fix the listed files and commit.",
                    folder(resolve)
                ),
                None => format!(
                    "Resolve in a worktree and branch of its own, so {branch} keeps the accepted commit and your checkout stays as it is. Choose the names yourself: the usual ones are taken."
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
        alternates += &objects;
        alternates.push('\n');
    }
    let info = dir.path().join("objects").join("info");
    std::fs::create_dir_all(&info)?;
    std::fs::write(info.join("alternates"), alternates)?;
    Ok(dir)
}

/// Copy the accepted commit into the project and name it. The branch is created
/// only if it does not exist; HEAD, index and files of the checkout are not touched.
fn create(work: &Accepted, target: &Entry, plan: &Plan) -> Result<()> {
    let dir = &target.path;
    check_root(dir)?;
    let from = workspace::git_source(&work.checkout)?;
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
    // Named by the accepted commit itself, whatever the retained HEAD says by now.
    let commit = format!("{}^{{commit}}", plan.revision);
    workspace::git(dir, &["cat-file", "-e", &commit])
        .context("The accepted commit did not arrive. Inspect the retained checkout")?;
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
            &plan.revision,
            // All zeros: create only, never move an existing branch.
            &"0".repeat(plan.revision.len()),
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
        workspace::resolve_commit(dir, &full)? == plan.revision,
        "Branch {} does not name the accepted commit. Inspect {}",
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

/// One line for a public pull request. Paths in the project stay readable. Paths of this
/// host, addresses and the room do not. Markup from a model cannot shape the page.
fn public_text(s: &str, room: &str, limit: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut size = 0;
    for word in s.split_whitespace() {
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric() && !"/~\\".contains(c));
        let local = [
            "/home/",
            "/Users/",
            "/root/",
            "/tmp/",
            "/var/",
            "/private/",
            "~/",
        ]
        .iter()
        .any(|p| bare.starts_with(p) || word.contains(&format!("={p}")))
            || bare.get(1..3) == Some(":\\")
            || bare.starts_with("\\\\");
        let address = bare
            .split(['/', ':', '=', '@'])
            .any(|p| p == "localhost" || p.parse::<std::net::Ipv4Addr>().is_ok());
        let word = if local || address || word.contains(room) {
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
    let revision = &work.revision;
    let at = workspace::resolve_commit(dir, &format!("refs/heads/{branch}"))
        .with_context(|| format!("Branch {branch} is gone from {name}. Adopt it again"))?;
    ensure!(
        at == *revision,
        "Branch {branch} moved to {at} since adoption. Acceptance covers only {revision}. Submit the new revision for a review before handing it over"
    );
    sources::valid_name(remote)?;
    // Read from the checkout's settings only. No remote is contacted.
    let url = workspace::git(dir, &["config", "--get", &format!("remote.{remote}.url")])
        .ok()
        .filter(|u| !u.is_empty());
    let argv = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let command = |purpose: &str, words: Vec<String>| json!({"purpose":purpose,"text":words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "),"argv":words});
    let full = format!("refs/heads/{branch}");
    let range = format!("{}..{revision}", work.base);
    let mut commands = vec![
        command(
            &format!("Check: prints {revision}"),
            argv(&["git", "rev-parse", &full]),
        ),
        command(
            "Read what would be published",
            argv(&["git", "log", "--stat", &range]),
        ),
    ];
    let mut scan = crate::secrets::Scan::default();
    let task = scan.redact("pull request", &work.task);
    let title: String = task
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(72)
        .collect();
    let task: Vec<_> = task
        .lines()
        .take(60)
        .map(|line| public_text(line, &work.room, 600))
        .collect();
    let mut body = format!(
        "{}\n\nCommit {revision} on base {}.\nWritten and independently reviewed locally, accepted by the owner.\n",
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
        Some(_) => {
            // An empty expected value: the remote must not have this branch at all,
            // so not even a fast-forward of someone else's branch happens.
            commands.push(command(
                "Publish the branch. Refused if the remote already has a branch of this name",
                argv(&[
                    "git",
                    "push",
                    &format!("--force-with-lease={full}:"),
                    remote,
                    &format!("{revision}:{full}"),
                ]),
            ));
            let slug = url.as_deref().and_then(sources::github_slug);
            match (slug, &rec.onto) {
                (Some(slug), Some(onto)) => commands.push(command(
                    "Open the pull request",
                    argv(&[
                        "gh", "pr", "create", "--repo", &slug, "--base", onto, "--head", branch,
                        "--title", &title, "--body", &body,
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
    let mut summary = format!("{note}\nBranch {branch} in {name} at {revision}\n");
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
        "source":name,"cwd":dir,"branch":branch,"revision":revision,"base":work.base,
        "remote":remote,"summary":summary,"secrets":scan,"secret_notice":scan.notice(),
        // A URL with a password or token is not repeated here.
        "url":url.filter(|u| sources::valid_url(u).is_ok()),
        "onto":rec.onto,"state_at_adoption":rec.state,
        "commands":commands,
        "pull_request":{"title":title,"body":body,"base":rec.onto,"head":branch},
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
        let t = tempfile::tempdir().unwrap();
        let root = t.path().canonicalize().unwrap();
        let project = root.join("project");
        for dir in ["project", "home", "rooms", "implementations"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        sh(&project, &["init", "-q", "-b", "main"]);
        commit(&project, "other", "untouched\n");
        let base = commit(&project, "f", "one\n");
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
                .contains(&format!("creates branch topic at {}", w.revision))
        );
        assert_eq!(
            (w.checkout_state(), w.refs()),
            (state.clone(), refs.clone())
        );
        assert!(!w.has(&w.revision), "a preview copies nothing");

        // Declined or mistyped: nothing happens.
        assert!(fails(w.branch("topic", Some("wrong"))).contains("Preview again"));
        assert_eq!(
            (w.checkout_state(), w.refs()),
            (state.clone(), refs.clone())
        );
        assert!(!w.has(&w.revision));

        let code = preview["approval"].as_str().unwrap();
        let done = w.branch("topic", Some(code))?;
        assert_eq!(done["result"], "adopted");
        assert_eq!(sh(&p, &["rev-parse", "refs/heads/topic"]), w.revision);
        assert_eq!(w.checkout_state(), state, "HEAD, index and files untouched");
        assert_eq!(
            w.refs(),
            format!("{refs}\nrefs/heads/topic {}", w.revision),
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
                .contains("Adopted as branch topic in app")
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
        let mut late = plan(&kept, &target, &w.revision, "late", None)?;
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
        sh(&p, &["branch", "-q", "topic-resolved"]);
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
            "git worktree add ../topic-resolved-2 -b topic-resolved-2 topic",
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
        assert_eq!(preview["resolve"], "topic-resolved-2");

        // The accepted commit itself can still be kept as a branch: unchanged, unmerged.
        let code = preview["approval"].as_str().unwrap();
        let done = w.branch("topic", Some(code))?;
        assert_eq!(done["state"], "conflict");
        assert_eq!(sh(&p, &["rev-parse", "refs/heads/topic"]), w.revision);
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
                "../topic-resolved-2",
                "-b",
                "topic-resolved-2",
                "topic",
            ],
        );
        let tree = w.root.join("topic-resolved-2");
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
        let topic = sh(&w.project, &["rev-parse", "refs/heads/topic"]);
        assert_eq!((topic, calls), (w.revision.clone(), 3));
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
        ] {
            assert!(body.contains(part), "{body}");
        }
        assert!(!body.contains("CHECKED") && !body.contains("Project test"));
        assert_eq!(
            (&plan["revision"], &plan["cwd"], &plan["onto"]),
            (&json!(w.revision), &json!(p), &json!("main"))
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
                "--force-with-lease=refs/heads/topic:",
                "origin",
                format!("{}:refs/heads/topic", w.revision)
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
        assert!(push(argv));
        assert_eq!(sh(&bare, &["rev-parse", "refs/heads/topic"]), w.revision);
        sh(&bare, &["update-ref", "refs/heads/topic", &w.base]);
        assert!(!push(argv), "not even a fast-forward of an existing branch");
        assert_eq!(sh(&bare, &["rev-parse", "refs/heads/topic"]), w.base);
        Ok(())
    }

    #[test]
    fn a_parent_repository_cannot_receive_the_branch() -> Result<()> {
        let w = World::accepted();
        let work = accepted(&w.db, &w.room, None)?;
        let entries = sources::list(&w.db)?;
        let target = &entries[0];
        let plan = plan(&work, target, &work.revision, "topic", None)?;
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
                &offer["sources"][0]["name"]
            ),
            (&json!(w.revision), &json!(name), &json!("app"))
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
        assert_eq!(
            sh(&w.project, &["rev-parse", &format!("refs/heads/{name}")]),
            w.revision
        );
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
