//! A second opinion while a session keeps working: one command opens the room,
//! gives the session its seat, asks one other agent and waits for its answer.
//! The preview sends nothing. Its code covers exactly what it showed.
use crate::{call, knowledge, presets, provider_limits, request, rounds, run_request, settings};
use anyhow::{Context, Result, bail, ensure};
use gladsheim_core::{Action, Order, approvals, secrets::Scan, send::Submission};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const SCOPE: &str = "second";

#[derive(clap::Args)]
pub struct Request {
    /// The question for the other agent. Pass a dash to read from stdin.
    pub question: String,
    /// Ask again in this room. The other agent reads its history.
    #[arg(long, value_name = "ROOM", conflicts_with_all = ["repo", "view"])]
    room: Option<String>,
    /// Who answers: provider:model:effort, or a provider from your defaults.
    /// Without it, the profile of participant B. The preview flags a shared provider.
    #[arg(long)]
    client: Option<String>,
    /// Your own answer for the record. The other agent starts first and does not see it.
    #[arg(long, allow_hyphen_values = true)]
    view: Option<String>,
    /// Let the other agent read your answer and challenge it.
    #[arg(long, requires = "view")]
    challenge: bool,
    /// Hand over the current commit and its history. Ask what was checked and what was left out.
    #[arg(long, value_name = "DIR")]
    repo: Option<PathBuf>,
    /// Run the permitted project test once before asking. Needs native clients.
    #[arg(long, requires = "repo")]
    test: bool,
    /// Let the other agent run commands and tests in a disposable virtual machine (Docker Sandboxes).
    /// For a new room. Change an open room with gladsheim vm.
    #[arg(long, requires = "repo", conflicts_with = "room")]
    vm: bool,
    /// Hand over the uncommitted files of --repo as well. The preview names each one.
    #[arg(long, requires = "repo")]
    with_edits: bool,
    /// Hand over the diff since this commit or branch too. With --with-edits it starts at HEAD.
    #[arg(long, value_name = "REV", requires = "repo")]
    base: Option<String>,
    /// Send the original text, including values hidden in the preview.
    #[arg(long, value_name = "CODE")]
    approve: Option<String>,
    /// Stop waiting after this many seconds. The answer still arrives in the room.
    #[arg(long, default_value_t = 540)]
    seconds: u32,
}

/// A bare provider picks the profile the defaults hold for it.
fn client(home: &Path, req: &Request, repo: Option<&Path>, view: Option<&Value>) -> Result<String> {
    if let Some(spec) = req.client.as_deref().filter(|c| c.contains(':')) {
        run_request("", spec, None)?;
        return Ok(spec.into());
    }
    if let (None, Some(view)) = (&req.client, view) {
        return view["launch"]["pair"][1]
            .as_str()
            .map(String::from)
            .context("Name the other agent with --client provider:model:effort");
    }
    let project = repo.map(|r| settings::project_for(home, r)).transpose()?;
    let profiles = presets::Config::load_for(home, project)?.choices().profiles;
    match &req.client {
        None => profiles.get("b").cloned(),
        Some(name) => profiles
            .values()
            .find(|p| p.split(':').next() == Some(name))
            .cloned(),
    }
    .with_context(|| match req.client.as_deref() {
        Some(name @ ("claude" | "codex")) if !settings::installed(name) => {
            format!("{name} is not installed or not on PATH. Check with gladsheim doctor")
        }
        _ => "No profile for this client yet. Run gladsheim setup once, or use --client provider:model:effort".into(),
    })
}

fn approval(home: &Path, op: approvals::Op) -> Result<Value> {
    call(home, Action::Approval { op })
}

/// Stops where an approval was refused because its question may be on its way.
fn unused(refused: &anyhow::Error) -> Result<()> {
    ensure!(
        !refused.to_string().contains("already used"),
        "This code was used before, so the question may have been sent. Do not ask again. Find the room with gladsheim list"
    );
    Ok(())
}

/// The first turn of this seat, after `after` if given, or the one that took over from
/// it after a usage limit. Later turns are not ours.
fn turn<'a>(view: &'a Value, seat: &str, after: Option<&str>) -> Result<&'a Value> {
    let jobs = view["jobs"].as_array().context("missing jobs")?;
    let from = match after {
        Some(after) => jobs.iter().position(|j| j["job"] == after).map(|i| i + 1),
        None => Some(0),
    };
    let mut at = from
        .and_then(|i| (i..jobs.len()).find(|&i| jobs[i]["seat"] == seat))
        .context("missing turn")?;
    while jobs[at]["repeated_by"].is_string()
        && let Some(next) = jobs
            .iter()
            .position(|j| j["job"] == jobs[at]["repeated_by"])
    {
        at = next;
    }
    Ok(&jobs[at])
}

fn check(what: &str, text: &str) -> Result<()> {
    ensure!(
        !text.trim().is_empty() && text.len() <= 65536,
        "{what}: expected 1..65536 bytes of text"
    );
    Ok(())
}

pub(crate) fn read_db(home: &Path) -> rusqlite::Result<rusqlite::Connection> {
    rusqlite::Connection::open_with_flags(
        home.join("state.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
}

pub(crate) fn scan_review(home: &Path, view: &Value, scan: &mut Scan) -> Result<()> {
    scan.committed = view["material"]["project_revision"].is_string();
    if let Some(base) = view["base"].as_str() {
        let revision = view["revision"].as_str().context("missing revision")?;
        let id = view["id"].as_str().context("missing room")?;
        let checkout = gladsheim_core::work::working_copy(&read_db(home)?, id, revision)?
            .context("This room has no working copy")?;
        scan.changes(Path::new(&checkout), base, revision)?;
    }
    Ok(())
}

fn opening_question(view: &Value) -> Option<&str> {
    match view["purpose"].as_str() {
        Some("review" | "topic") => view["question"].as_str(),
        _ => None,
    }
}

/// The text a topic was opened with. B finds it in the working copy.
pub(crate) fn proposal(home: &Path, view: &Value) -> Result<Option<String>> {
    if view["purpose"] != "topic" {
        return Ok(None);
    }
    let checkout: String = read_db(home)?.query_row(
        "SELECT path FROM jobs WHERE review=? AND seat='b' AND path<>'' ORDER BY rowid LIMIT 1",
        [view["id"].as_str()],
        |r| r.get(0),
    )?;
    let text = std::fs::read_to_string(Path::new(&checkout).join("BRIEF.md"))
        .context("The proposal of this room is missing")?;
    Ok(Some(text))
}

fn context(
    home: &Path,
    view: &Value,
    setup: Value,
    rights: Value,
    profile: &str,
    scan: &mut Scan,
) -> Result<(String, BTreeMap<String, String>)> {
    scan_review(home, view, scan)?;
    if let Some(criteria) = setup["criteria"].as_str() {
        scan.inspect("criteria", criteria);
    }
    if let Some(question) = opening_question(view) {
        scan.inspect("opening question", question);
        if let Some(text) = proposal(home, view)?.filter(|text| text != question) {
            scan.inspect("proposal", &text);
        }
    }
    if let Some(role) = setup["b"]["brief"].as_str() {
        scan.inspect("role", role);
    }
    for source in setup["sources"].as_array().into_iter().flatten() {
        let label = scan.redact("source name", source["label"].as_str().unwrap_or("source"));
        scan.inspect(&label, source["text"].as_str().unwrap_or_default());
    }
    for job in view["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .skip(setup["history_start"].as_u64().unwrap_or_default() as usize)
        .filter(|j| j["shared"] == true && j["answer"].is_string())
    {
        for k in ["question", "answer"] {
            if let Some(text) = job[k].as_str() {
                scan.inspect("history", text);
            }
        }
        for a in job["additions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["state"] == "taken in")
        {
            scan.inspect("history", a["text"].as_str().unwrap_or_default());
        }
    }
    let mut bases = BTreeMap::new();
    let access = presets::Config::load_for(home, None)?.knowledge;
    let mut notes = Vec::new();
    for grant in rights["grants"]
        .as_array()
        .context("missing note permissions")?
    {
        if grant["seat"] == "b" && grant["profile"] == profile {
            let note = grant["note"].as_str().context("missing note")?;
            if grant["permission"] != "disabled" {
                let (body, base) = access.original(&access.path(Path::new(note), false)?)?;
                scan.inspect(note, &body);
                bases.insert(note.to_owned(), base);
            }
            notes.push(grant);
        }
    }
    let mut people = view["participants"].clone();
    for person in people.as_array_mut().context("missing participants")? {
        person
            .as_object_mut()
            .context("invalid participant")?
            .remove("listening");
    }
    let stamp = rounds::digest(&json!([
        gladsheim_core::guide::guard(view)?,
        people,
        view["mattermost"],
        view["material"],
        view["base"],
        view["vm"],
        setup,
        notes,
        bases,
        scan,
        view["exchanges"]
    ]))?;
    Ok((stamp, bases))
}

// The engine checks a new send after redemption. A receipt only reads the old answer.
pub fn verify(
    home: &Path,
    db: &mut rusqlite::Connection,
    send: &Submission,
) -> Result<BTreeMap<String, String>> {
    let (
        Some(code),
        Action::Challenge {
            id,
            question,
            after,
            seat,
            shared_context: true,
            criterion: false,
        },
        [spec],
    ) = (
        send.token.strip_prefix("second-"),
        &send.message,
        send.profiles.as_slice(),
    )
    else {
        bail!("Invalid second opinion")
    };
    ensure!(
        seat == "b" && send.resume.is_none() && send.mattermost.is_none(),
        "Invalid second opinion"
    );
    if db
        .prepare("SELECT 1 FROM sent_messages WHERE token=?")?
        .exists([&send.token])?
    {
        return Ok(BTreeMap::new());
    }
    crate::clients::required_all([spec.as_str()])?;
    let view = gladsheim_core::apply(db, Action::Show { id: id.clone() })?;
    let setup = gladsheim_core::apply(db, Action::RoomSetup { id: id.clone() })?;
    let rights = knowledge::exchange::serve(
        home,
        db,
        None,
        home,
        &serde_json::to_string(&knowledge::Operation::Rights { id: id.clone() })?,
    )?;
    let (current, bases) = context(
        home,
        &view,
        setup,
        rights,
        spec,
        &mut gladsheim_core::secrets::scan("question", question),
    )?;
    let binding = rounds::digest(&json!([question, id, after, spec, current]))?;
    approvals::apply(
        db,
        approvals::Op::Redeem {
            code: code.into(),
            scope: SCOPE.into(),
            binding,
            check: false,
            again: true,
        },
    )
    .context("Conversation changed. Preview again")?;
    Ok(bases)
}

fn same_provider(profile: &str, codex: bool, claude: bool) -> bool {
    matches!(
        (codex, claude, profile.split(':').next()),
        (true, false, Some("codex")) | (false, true, Some("claude"))
    )
}

#[test]
fn a_repeat_after_a_usage_limit_answers_for_its_turn() -> Result<()> {
    let mut view = json!({"jobs":[
        {"job":"a","seat":"a","question":"q"},
        {"job":"refused","seat":"b","question":"q","repeated_by":"again"},
        {"job":"other","seat":"b","question":"else"},
        {"job":"again","seat":"b","question":"q"},
        {"job":"later","seat":"b","question":"q"}]});
    assert_eq!(turn(&view, "b", None)?["job"], "again");
    assert_eq!(turn(&view, "b", Some("again"))?["job"], "later");
    view["jobs"][1]["repeated_by"] = Value::Null;
    assert_eq!(turn(&view, "b", Some("a"))?["job"], "refused");
    Ok(())
}

#[test]
fn shared_provider_requires_a_known_session() {
    assert!(same_provider("codex:model:low", true, false));
    assert!(same_provider("claude:model:low", false, true));
    assert!(!same_provider("claude:model:low", true, false));
    assert!(!same_provider("codex:model:low", false, false));
    assert!(!same_provider("codex:model:low", true, true));
}

pub fn run(home: &Path, req: Request, issues: &[String]) -> Result<Value> {
    check("question", &req.question)?;
    if let Some(view) = &req.view {
        check("--view", view)?;
    }
    let repo = req
        .repo
        .as_deref()
        .map(gladsheim_core::repository_root)
        .transpose()?;
    let mut scan = Scan {
        committed: repo.is_some(),
        ..Default::default()
    };
    let question = scan.redact("question", &req.question);
    let shown_view = req.view.as_ref().map(|text| scan.redact("view", text));
    let requested_base = repo
        .as_deref()
        .zip(req.base.as_deref())
        .map(|(repo, base)| gladsheim_core::resolve_commit(repo, base))
        .transpose()?;
    let mut edits = None;
    let revision = match repo.as_deref() {
        Some(repo) if req.with_edits => {
            let (sha, files) = gladsheim_core::workspace::preview_edits(
                repo,
                &mut scan,
                requested_base.as_deref(),
                100_000,
            )?;
            edits = Some(files);
            Some(sha)
        }
        Some(repo) => Some(gladsheim_core::resolve_commit(repo, "HEAD")?),
        None => None,
    };
    let base = match (repo.as_deref(), requested_base, &edits) {
        (_, Some(base), _) => Some(base),
        (Some(repo), None, Some(files)) if !files.is_empty() => {
            Some(gladsheim_core::resolve_commit(repo, "HEAD")?)
        }
        _ => None,
    };
    if let (Some(repo), Some(base), Some(sha), None) = (&repo, &base, &revision, &edits) {
        scan.review(repo, base, sha)?;
    }
    let (_, native, compatible) = request(home, Action::LastProfiles)?;
    ensure!(
        compatible,
        "Update the engine before asking for a second opinion."
    );
    ensure!(
        native || !req.test,
        "A project test needs native clients. Start the engine with --enable-native."
    );
    ensure!(
        native,
        "This engine starts no models. Finish its work, then run gladsheim shutdown and gladsheim engine --enable-native"
    );
    let view = match &req.room {
        Some(id) => Some(call(home, Action::Show { id: id.clone() })?),
        None => None,
    };
    if let Some(view) = &view
        && req.approve.is_none()
    {
        let b = view["participants"]
            .as_array()
            .and_then(|all| all.iter().find(|p| p["seat"] == "b"))
            .context("This room has no participant B to ask")?;
        ensure!(
            b["session"] != true,
            "A running session holds seat B here. Ask it with gladsheim challenge ROOM b QUESTION --shared-context"
        );
    }
    let test = if req.test && edits.as_ref().is_some_and(|files| !files.is_empty()) {
        let entries: Vec<_> = serde_json::from_value(call(home, Action::SourceList)?)?;
        Some(crate::project_test_preview(
            &gladsheim_core::sources::edited_test(
                &entries,
                &presets::Config::sources_dir(home)?,
                repo.as_deref().context("--test requires --repo")?,
                revision.as_deref().context("missing snapshot")?,
            )?,
        ))
    } else if req.test {
        Some(call(
            home,
            Action::ProjectTest {
                revision: revision.clone().context("--test requires --repo")?,
            },
        )?)
    } else {
        None
    };
    let spec = client(home, &req, repo.as_deref(), view.as_ref())?;
    // Keep the approved context in the code so a retry can read its own answer.
    let mut parts = req.approve.as_deref().map(|s| s.split(':'));
    let code = parts.as_mut().and_then(|p| p.next()).map(String::from);
    let (after, stamp) = match (&req.room, &view, &mut parts) {
        (Some(_), _, Some(p)) => {
            let after = p.next().context("Missing turn in approval")?;
            let stamp = p.next().context("Missing context in approval")?;
            ensure!(p.next().is_none(), "Invalid approval");
            (Some(after.to_owned()), Some(stamp.to_owned()))
        }
        (Some(id), Some(view), None) => {
            let last = view["jobs"]
                .as_array()
                .and_then(|j| j.last())
                .context("missing turn")?;
            let setup = call(home, Action::RoomSetup { id: id.clone() })?;
            let rights = knowledge::exchange::request(
                home,
                knowledge::Operation::Rights { id: id.clone() },
            )?;
            (
                Some(last["job"].as_str().context("missing job")?.to_owned()),
                Some(context(home, view, setup, rights, &spec, &mut scan)?.0),
            )
        }
        _ => (None, None),
    };
    ensure!(
        issues.is_empty() || req.room.is_none(),
        "Use --issue when opening a second opinion"
    );
    let mut setup = gladsheim_core::meeting::Setup::default();
    if !issues.is_empty() {
        if let Some(code) = &code {
            let sources = approval(home, approvals::Op::ReadSources { code: code.clone() })
                .or_else(|error| {
                    // The sources expire with the code. A used one must not lead to a second send.
                    let state = approval(
                        home,
                        approvals::Op::Redeem {
                            code: code.clone(),
                            scope: SCOPE.into(),
                            binding: String::new(),
                            check: true,
                            again: false,
                        },
                    );
                    state.map_or_else(|e| unused(&e), |_| Ok(()))?;
                    Err(error)
                })?;
            setup.sources = serde_json::from_value(sources)?;
        } else {
            gladsheim_core::sources::attach_issues(&mut setup, issues)?;
        }
    }
    let mut shown_sources = Vec::new();
    for s in &setup.sources {
        let mut shown = s.summary();
        let label = scan.redact("source name", &s.label);
        shown["text"] = json!(scan.redact(&label, &s.text));
        shown["label"] = json!(label);
        shown_sources.push(shown);
    }
    let binding = if let Some(stamp) = &stamp {
        rounds::digest(&json!([req.question, req.room, after, spec, stamp]))?
    } else {
        let mut facts = json!([
            req.question,
            req.room,
            after,
            spec,
            req.view,
            req.challenge,
            repo,
            revision,
            base,
            scan,
            test
        ]);
        if !issues.is_empty() {
            facts
                .as_array_mut()
                .unwrap()
                .push(json!([issues, setup.sources]));
        }
        if req.vm {
            facts.as_array_mut().unwrap().push(json!("vm"));
        }
        rounds::digest(&facts)?
    };
    let Some(code) = code else {
        if let Some(view) = &view {
            let can = view["can"]["ask_one"].as_str().unwrap_or("closed");
            ensure!(can == "ok", "This room takes no question now: {can}");
        }
        call(
            home,
            Action::CheckClients {
                a: spec.clone(),
                b: spec.clone(),
            },
        )?;
        let grant = if setup.sources.is_empty() {
            approvals::Op::Grant {
                scope: SCOPE.into(),
                binding,
                ttl: 600,
                replace: false,
            }
        } else {
            approvals::Op::GrantSources {
                scope: SCOPE.into(),
                binding,
                replace: false,
                sources: setup.sources,
            }
        };
        let grant = approval(home, grant)?;
        let code = grant["code"].as_str().context("missing code")?;
        let vm = req.vm || view.as_ref().is_some_and(|v| v["vm"] == true);
        let room = view.map(|v| {
            json!({"id":v["id"],"turns":v["jobs"].as_array().map_or(0, Vec::len),
                "channel":v["mattermost"].is_string(),"exchanges":v["exchanges"],
                "opening":opening_question(&v).map(|q| Scan::default().redact("opening question", q)),
                "proposal":v["purpose"] == "topic",
                "sources":v["material"]["shared_sources"],
                "revision":v["material"]["project_revision"]})
        });
        let mut preview = json!({"sent":false,"client":spec,"question":question,"room":room,"secrets":scan,"secret_notice":scan.notice(),
            "sources":shown_sources,"view":shown_view,"view_sent":req.challenge,"repo":repo,"revision":revision,"base":base,
            "project_test":test,"edits":edits,"local_edits":repo.as_deref().map(gladsheim_core::local_edits).transpose()?,
            "code":after.zip(stamp).map_or(code.to_owned(), |(a, s)| format!("{code}:{a}:{s}"))});
        if vm || preview["room"]["revision"].is_string() {
            preview["vm"] = json!(vm);
        }
        let known = |key| env::var(key).is_ok_and(|s| !s.trim().is_empty());
        if same_provider(
            &spec,
            known("CODEX_THREAD_ID"),
            known("CLAUDE_CODE_SESSION_ID"),
        ) {
            preview["warning"] =
                json!("Both sessions use the same provider and may share blind spots.");
        }
        return Ok(preview);
    };
    // A repeated call after a lost reply finds the same room by its send ID.
    let redeem = |again| approvals::Op::Redeem {
        code: code.clone(),
        scope: SCOPE.into(),
        binding: binding.clone(),
        check: false,
        again,
    };
    if let Err(first) = approval(home, redeem(false))
        && approval(home, redeem(true)).is_err()
    {
        unused(&first)?;
        return Err(first.context("Nothing sent. Preview again"));
    }
    // Only what was approved is written to the owner's repository.
    if let (true, Some(repo)) = (req.with_edits, repo.as_deref()) {
        let (kept, _) = gladsheim_core::workspace::snapshot(repo, true)?;
        ensure!(
            Some(&kept) == revision.as_ref(),
            "Nothing sent. A file changed just now. Preview again"
        );
    }
    let root = env::var_os("GLADSHEIM_WORK")
        .map(std::path::absolute)
        .transpose()?;
    let (budget, seconds) = (20, 86400);
    let question = req.question.clone();
    let setup = (!setup.sources.is_empty()).then(|| Box::new(setup));
    let message = match (&req.room, repo, revision) {
        (Some(id), ..) => Action::Challenge {
            id: id.clone(),
            seat: "b".into(),
            question,
            criterion: false,
            shared_context: true,
            after: after.clone(),
        },
        (None, Some(repo), Some(revision)) => Action::ProjectChat {
            test: test.and_then(|t| t["stamp"].as_str().map(String::from)),
            test_sources: None,
            setup,
            question,
            repo,
            revision,
            base,
            order: Order::Together,
            root,
            budget,
            seconds,
        },
        _ => Action::Chat {
            advice: false,
            members: vec![],
            setup,
            question,
            brainstorm: false,
            order: Order::Together,
            root,
            budget,
            seconds,
        },
    };
    let opened = call(
        home,
        Action::Send(Box::new(Submission {
            mattermost: None,
            token: format!("second-{code}"),
            message,
            // A new room starts nobody by itself: the session takes its seat first.
            profiles: req.room.iter().map(|_| spec.clone()).collect(),
            resume: None,
            label: Default::default(),
        })),
    )?;
    let id = opened["id"].as_str().context("missing room")?.to_owned();
    let other = turn(&opened, "b", after.as_deref())?;
    let job = other["job"].as_str().context("missing job")?;
    if req.vm && other["state"] == "ready" {
        // The room can have a receipt before the first VM switch.
        let vm = gladsheim_core::delivery::vm_setting(&read_db(home)?, &id)?;
        ensure!(
            vm != Some(false),
            "VM disabled in room {id}. Run gladsheim vm {id} on before trying again."
        );
        if vm.is_none()
            && let Err(error) = call(
                home,
                Action::Vm {
                    id: id.clone(),
                    state: gladsheim_core::Switch::On,
                },
            )
        {
            if opened["project_test"]["running"] == true {
                call(home, Action::Pause { id: id.clone() })?;
            }
            return Err(error.context(format!("Room {id} is open. No agent started")));
        }
    }
    let show = || call(home, Action::Show { id: id.clone() });
    // In a stopped room only the answer is left to fetch.
    if req.room.is_none()
        && opened["phase"] != "stopped"
        && (turn(&opened, "a", None)?["state"] != "done" || other["state"] == "ready")
        && let Err(error) = open(home, &req, &id, job, &spec)
    {
        // Nobody will start a test whose client was refused.
        if let Ok(view) = show()
            && view["project_test"]["running"] == true
            && turn(&view, "b", None)?["state"] == "ready"
        {
            call(home, Action::Pause { id: id.clone() })?;
        }
        return Err(error.context(format!(
            "Room {id} is open. Check it with gladsheim show {id}"
        )));
    }
    let begun = Instant::now();
    let mut steps = json!(0);
    let mut testing = req.test;
    if opened["project_test"]["running"] == true {
        eprintln!("Project test running");
    }
    loop {
        let view = show()?;
        if testing && view["project_test"]["running"] != true {
            if let Some(summary) = view["project_test"]["summary"].as_str() {
                eprintln!(
                    "{}",
                    crate::clean(&gladsheim_core::work::test_line(summary))
                );
            }
            testing = false;
        }
        let turn = turn(&view, "b", after.as_deref())?;
        let saved;
        let turn = if view["phase"] == "stopped"
            && turn["state"] == "done"
            && turn["omission"].is_null()
        {
            saved = gladsheim_core::send::stopped_second(&read_db(home)?, &code, turn)?;
            &saved
        } else {
            turn
        };
        // On stderr: a session reads the answer from stdout and sees signs of life meanwhile.
        let seen = &turn["progress"];
        if seen["steps"].is_u64() && seen["steps"] != steps {
            steps = seen["steps"].clone();
            eprintln!(
                "{}s · step {steps} · {}",
                begun.elapsed().as_secs(),
                seen["last"].as_str().unwrap_or("working")
            );
        }
        let mut out = json!({"sent":true,"room":id,"job":job,"client":spec,"state":turn["state"]});
        if let Some(reason) = crate::clients::outcome(turn) {
            provider_limits::report(&view["current_limits"]);
            bail!("{reason} See gladsheim show {id}")
        }
        match turn["state"].as_str() {
            Some("done") if turn["answer"].is_string() => {
                let actual = if turn["native"]["state"] == "done" {
                    gladsheim_core::channel::profile_spec(&turn["native"])
                } else {
                    "manual".into()
                };
                if actual != spec {
                    out["requested_client"] = json!(spec);
                    out["client"] = json!(actual);
                }
                out["answer"] = turn["answer"].clone();
                for key in ["coverage", "coverage_text", "native"] {
                    if let Some(value) = turn.get(key) {
                        out[key] = value.clone();
                    }
                }
                if turn["tool_issue"] == true {
                    out["tool_issue"] = json!(true);
                }
                return Ok(out);
            }
            Some("cancelled") => bail!("Room {id} stopped without an answer."),
            Some("done") => bail!("The turn ended without an answer. See gladsheim show {id}"),
            Some("uncertain") => {
                provider_limits::report(&view["current_limits"]);
                let reason = match turn["failure"].as_str() {
                    Some("too_large") => "The client output was too large.",
                    Some("empty") => "The client returned an empty answer.",
                    Some("timeout") => "The client timed out.",
                    Some("sandbox") if turn["vm"] == true => crate::native::sandbox::ERROR,
                    Some("sandbox") => crate::native::codex::PROBE_ERROR,
                    _ if turn["login_required"] == true && turn["vm"] == true => {
                        "The client requires sign-in to Docker Sandboxes on the engine host."
                    }
                    _ if turn["login_required"] == true => "The client requires sign-in.",
                    _ => "It is unknown whether the question arrived.",
                };
                bail!("{reason} Do not send it again. See gladsheim recover {job}")
            }
            Some("ready") if req.room.is_some() => bail!(
                "Saved in room {id}. The other agent did not start. Run gladsheim pass {job} before asking again. {}",
                opened["notice"].as_str().unwrap_or_default()
            ),
            Some("ready") if !req.challenge && own_answer(&view)? => bail!(independent_retry(job)),
            Some("ready") => bail!(
                "Saved in room {id}, but the other agent did not start. Start turn {job} with gladsheim run or withdraw it with gladsheim pass. {}",
                opened["notice"].as_str().unwrap_or_default()
            ),
            _ if begun.elapsed() >= Duration::from_secs(req.seconds.into()) => return Ok(out),
            _ => std::thread::sleep(Duration::from_secs(1)),
        }
    }
}

fn own_answer(view: &Value) -> Result<bool> {
    Ok(turn(view, "a", None)?["answer"].is_string())
}

fn independent_retry(job: &str) -> String {
    format!(
        "If restarted, the other agent would read your answer. Withdraw the turn with gladsheim pass {job} and ask for a fresh independent opinion in a new room."
    )
}

/// Start the other agent and record the session's own answer.
/// Every step looks first, so a repeated call continues where the last one broke off.
fn open(home: &Path, req: &Request, id: &str, job: &str, spec: &str) -> Result<()> {
    let show = || call(home, Action::Show { id: id.into() });
    let begun = show()?;
    if turn(&begun, "b", None)?["state"] == "uncertain" {
        return Ok(());
    }
    let start = || -> Result<()> {
        let view = show()?;
        if turn(&view, "b", None)?["state"] != "ready" {
            return Ok(());
        }
        ensure!(req.challenge || !own_answer(&view)?, independent_retry(job));
        let own = &turn(&view, "a", None)?["answer"];
        ensure!(
            !req.challenge || own.as_str() == req.view.as_deref(),
            "The room does not hold your approved answer. Withdraw the turn with gladsheim pass {job} and preview again in a new room."
        );
        call(home, run_request(job, spec, None)?)?;
        Ok(())
    };
    // The other agent reads what is in the room when it starts.
    if !req.challenge {
        start()?;
    }
    let own = turn(&show()?, "a", None)?.clone();
    if own["state"] != "done" {
        let mine = own["job"].as_str().context("missing job")?.to_owned();
        if let Some(text) = req.view.clone() {
            call(home, Action::Start { job: mine.clone() })?;
            call(home, Action::Answer { job: mine, text })?;
        } else {
            call(home, Action::Pass { job: mine })?;
        }
    }
    if req.challenge {
        start()?;
    }
    Ok(())
}

/// The same result as text for a person or a session reading along.
pub fn text(out: &Value) -> String {
    let s = |k: &str| out[k].as_str().unwrap_or_default();
    if out["sent"] == true {
        let room = s("room");
        let warning = if out["tool_issue"] == true {
            "A tool failed. This may have limited the review.\n\n"
        } else {
            ""
        };
        return match out["answer"].as_str() {
            Some(answer) => format!(
                "{} in room {room}{}\n\n{warning}{answer}{}\n\nAsk again: gladsheim second --room {room} \"QUESTION\"",
                if s("client") == "manual" {
                    "Manual answer".into()
                } else {
                    format!("{} answered", s("client"))
                },
                out["native"]["model_note"]
                    .as_str()
                    .map(|s| format!(" · {s}"))
                    .unwrap_or_default(),
                // The answer states it itself. Only a missing statement needs a line.
                out["coverage_text"]
                    .as_str()
                    .filter(|_| out["coverage"] == json!({}))
                    .map(|s| format!("\n\n{s}"))
                    .unwrap_or_default()
            ),
            None => format!(
                "{} is still answering in room {room}.\nLater: gladsheim wait {room}, then gladsheim show {room}",
                s("client")
            ),
        };
    }
    let mut lines = vec![
        "Preview. Nothing sent yet.".into(),
        s("secret_notice").into(),
        format!("\nTo: {}\nQuestion:\n{}\n", s("client"), s("question")),
    ];
    if out["vm"] == true {
        lines.push(
            "The other agent works in a disposable virtual machine and may run commands there."
                .into(),
        );
    } else if out["vm"] == false {
        lines.push("Virtual machine off. The client runs outside a VM.".into());
    }
    if let Some(warning) = out["warning"].as_str() {
        lines.push(warning.into());
    }
    for source in out["sources"].as_array().into_iter().flatten() {
        lines.push(format!(
            "Quoted source {} · SHA256 {}\n{}",
            source["label"],
            source["sha256"],
            source["text"].as_str().unwrap_or_default()
        ));
    }
    let room = &out["room"];
    if room.is_object() {
        lines.push(format!(
            "Goes along: what participant B may read in room {}: its history ({} turns), {} attached sources, B's role and the notes you granted B.",
            room["id"].as_str().unwrap_or_default(), room["turns"], room["sources"]
        ));
        if let Some(opening) = room["opening"].as_str() {
            lines.push(format!("Opening question:\n{opening}"));
        }
        if room["proposal"] == true {
            lines.push("Also the proposal this room was opened with (BRIEF.md).".into());
        }
        if let Some(revision) = room["revision"].as_str() {
            lines.push(format!(
                "Also the room's copy of the project at {revision}."
            ));
        }
        if room["exchanges"] != 0 {
            lines.push(format!(
                "Participants may give each other up to {} further turns here.",
                room["exchanges"]
            ));
        }
        if room["channel"] == true {
            lines.push(
                "This room is shared with Mattermost. Question and answer are not posted there."
                    .into(),
            );
        }
    }
    if let Some(files) = out["edits"].as_array() {
        lines.push(format!(
            "Goes along: a copy of {} with its history and these {} uncommitted files:",
            s("repo"),
            files.len()
        ));
        lines.extend(
            files
                .iter()
                .map(|f| format!("  {}", f.as_str().unwrap_or_default())),
        );
        lines.push("Files Git ignores stay out.".into());
    } else if out["revision"].is_string() {
        lines.push(format!(
            "Goes along: a copy of {} at {} with its history. Uncommitted files stay out: {}. Add --with-edits to include them.",
            s("repo"),
            s("revision"),
            out["local_edits"]
        ));
    }
    if let Some(preview) = out["project_test"]["preview"].as_str() {
        lines.push(preview.into());
    }
    if out["base"].is_string() {
        lines.push(format!("Also the diff since {}.", s("base")));
    }
    if let Some(view) = out["view"].as_str() {
        lines.push(if out["view_sent"] == true {
            format!("Goes along, to be challenged. Your answer:\n{view}")
        } else {
            format!("Added after the other agent has started. Your answer:\n{view}")
        });
    }
    lines.push(format!(
        "\nTo send, repeat the command with --approve {} within 10 minutes.",
        s("code")
    ));
    lines.join("\n")
}
