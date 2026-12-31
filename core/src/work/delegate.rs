//! A running session hands its unfinished work to a fresh writer and reviewer.
use super::*;
use crate::{Action, Order, approvals, send, sources, workspace};
use std::path::PathBuf;

#[derive(Debug, clap::Args, Serialize, Deserialize)]
pub struct Request {
    /// What you want, what is done and what remains. Use - for stdin.
    pub task: String,
    /// Checkout with work permission from gladsheim source allow.
    #[arg(long)]
    pub repo: PathBuf,
    /// Include uncommitted changes. Review everything since HEAD.
    #[arg(long)]
    pub with_edits: bool,
    /// Fill acceptance criteria from an owner template.
    #[arg(long, value_name = "NAME")]
    pub template: Option<String>,
    /// Override the template. Use separate lines for up to 20 individual verdicts.
    #[arg(long, value_name = "TEXT", required_unless_present = "template")]
    pub criteria: Option<String>,
    /// Permitted writer. Give a provider or provider:model:effort.
    #[arg(long)]
    pub to: Option<String>,
    /// Permitted provider or provider:model:effort. Defaults to the required reviewer
    /// or a profile from another provider.
    #[arg(long)]
    pub reviewer: Option<String>,
    /// Limits on what the writer may change.
    #[arg(long, value_name = "TEXT")]
    pub scope: Option<String>,
    /// Assignment deadline in minutes, 1 to 240.
    #[arg(long, default_value_t = 30)]
    pub minutes: u32,
    /// Corrections with a fresh review, 0 to 3. Each pair takes two calls.
    /// A failed test after a writer call uses one correction.
    #[arg(long, default_value_t = 1)]
    pub fixes: u32,
    /// Require a configured project test. Run it again on the base with only the changed tests.
    /// A pass there or no test changes uses a correction. A build failure counts as a failure.
    #[arg(long)]
    #[serde(default)]
    pub red_green: bool,
    /// Stop waiting after this many seconds. The assignment continues.
    #[arg(long, default_value_t = 540)]
    pub seconds: u32,
    /// Skip the content-free Mattermost notice while the room is local.
    #[arg(long)]
    #[serde(default)]
    pub quiet: bool,
    /// Start the assignment with the original text, including masked values. Never accept or adopt it.
    #[arg(long, value_name = "CODE")]
    pub approve: Option<String>,
    #[arg(skip)]
    pub root: Option<PathBuf>,
}

fn provider(spec: &str) -> &str {
    spec.split(':').next().unwrap_or_default()
}

fn profiles(to: Option<&str>, reviewer: Option<&str>, work: &sources::Work) -> Result<[String; 2]> {
    let pick = |flag: &str, name: Option<&str>, other: Option<&str>| -> Result<String> {
        let mut choices: Vec<_> = work
            .profiles
            .iter()
            .filter(|p| match name {
                Some(name) => *p == name || provider(p) == name,
                None => other.is_none_or(|s| provider(s) != provider(p)),
            })
            .cloned()
            .collect();
        choices.sort();
        choices.dedup();
        if choices.len() == 1 {
            return Ok(choices.remove(0));
        }
        let possible = if choices.is_empty() {
            &work.profiles
        } else {
            &choices
        };
        bail!(
            "Choose one permitted profile with {flag}. Possible profiles: {}",
            possible.join(", ")
        )
    };
    let required = work.required_reviewer.as_deref();
    let writer = pick("--to", to, required.or(reviewer))?;
    let reviewer = match required {
        Some(spec) => {
            ensure!(
                reviewer.is_none_or(|r| r == spec || r == provider(spec)),
                "The owner requires --reviewer {spec}"
            );
            spec.to_owned()
        }
        None => pick("--reviewer", reviewer, Some(&writer))?,
    };
    Ok([writer, reviewer])
}

fn redeem(code: &str, binding: &str, check: bool) -> approvals::Op {
    approvals::Op::Redeem {
        code: code.into(),
        scope: "delegate".into(),
        binding: binding.into(),
        check,
        again: false,
    }
}

pub fn run(
    db: &mut Connection,
    req: &Request,
    bridge: Option<&str>,
    policy: impl Fn(&Connection, &str) -> Result<Option<Value>>,
) -> Result<Value> {
    crate::valid(&req.task)?;
    if let Some(code) = &req.approve {
        let room: Option<Option<String>> = db
            .query_row(
                "SELECT review FROM sent_messages WHERE token=?",
                [format!("delegate-{code}")],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(room) = room {
            return status(db, &room.context("This room was deleted")?, &req.task);
        }
    }
    ensure!(
        req.template.is_none(),
        "Resolve the assignment template first"
    );
    crate::points::validate_criteria(
        req.criteria
            .as_deref()
            .context("Provide --criteria or choose a template with criteria")?,
    )?;
    ensure!(
        (1..=240).contains(&req.minutes) && req.fixes <= 3,
        "Expected minutes 1–240 and fixes 0–3"
    );
    let repo = workspace::repository_root(&req.repo)?;
    let head = workspace::resolve_commit(&repo, "HEAD")?;
    let permission = "This checkout needs work permission. Ask the owner to run gladsheim source allow PROJECT --profile provider:model:effort";
    let allowed = policy(db, &head)?.context(permission)?;
    ensure!(
        allowed["source"].is_string(),
        "A home work policy overrides gladsheim source allow. Delegation needs the checkout's project permission"
    );
    let entry = sources::list(db)?
        .into_iter()
        .find(|e| e.path == repo && allowed["source"] == e.name)
        .context(permission)?;
    let work = entry.work.context(permission)?;
    ensure!(
        allowed == work.policy(&entry.name),
        "The project permission changed"
    );
    let [writer, reviewer] = profiles(req.to.as_deref(), req.reviewer.as_deref(), &work)?;
    let mut scan = crate::secrets::Scan {
        committed: true,
        ..Default::default()
    };
    let (revision, edits) = if req.with_edits {
        // The reviewer can get the start of any diff, so check all of it.
        let (sha, paths) = workspace::preview_edits(&repo, &mut scan, None, isize::MAX as usize)?;
        (sha, Some(paths))
    } else {
        (head.clone(), None)
    };
    let mut plan = draft(&req.task, &json!(revision));
    plan["task"] = json!(req.task);
    plan["reference"] = json!("direct");
    plan["delegated"] = json!(true);
    if !req.quiet
        && let Some(scope) =
            bridge.filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        plan["notice_scope"] = json!(scope);
    }
    plan["writer"] = json!(writer);
    plan["reviewer"] = json!(reviewer);
    plan["criteria"] = json!(req.criteria);
    if let Some(scope) = &req.scope {
        clean(scope)?;
        plan["scope"] = json!(scope);
    }
    plan["minutes"] = json!(req.minutes);
    plan["fixes"] = json!(req.fixes);
    plan["transport"] = json!("native");
    plan["policy"] = allowed;
    if req.red_green {
        plan["red_green"] = json!(true);
        check_red_green(&plan)?;
    }
    plan["budget"] = json!(calls(&plan));
    if revision != head {
        plan["review_base"] = json!(head);
    }
    validate_targets(&plan)?;
    let mut description = summary(&plan);
    if plan["notice_scope"].is_string() {
        description
            .push_str("\nThe Mattermost channel gets a notice without content when it needs you.");
    }
    let mut preview = json!({"sent":false,"repo":repo,"revision":revision,"plan":plan,
        "summary":description,"edits":edits,"local_edits":workspace::local_edits(&repo)?});
    scan.assignment_preview(&mut preview);
    let binding = digest(&json!([preview, plan]))?;
    let Some(code) = req.approve.as_deref() else {
        let grant = approvals::apply(
            db,
            approvals::Op::Grant {
                scope: "delegate".into(),
                binding,
                ttl: 600,
                replace: false,
            },
        )?;
        preview["code"] = grant["code"].clone();
        return Ok(preview);
    };
    approvals::apply(db, redeem(code, &binding, true))?;
    if req.with_edits {
        ensure!(
            workspace::snapshot(&repo, true)?.0 == revision,
            "A file changed"
        );
    }
    ensure!(
        workspace::resolve_commit(&repo, "HEAD")? == head
            && policy(db, &head)?.as_ref() == Some(&plan["policy"]),
        "Project or permission changed"
    );
    let message = Action::ProjectChat {
        test: None,
        test_sources: None,
        setup: None,
        question: req.task.clone(),
        repo,
        revision,
        base: plan["review_base"].as_str().map(String::from),
        order: Order::Together,
        root: req.root.clone(),
        budget: 20,
        seconds: 86400,
    };
    let receipt = send::Receipt::delegate(code, binding, plan);
    let opened = crate::apply_inner(db, message, false, Some(receipt), None)?;
    status(db, text(&opened["id"]), &req.task)
}

/// The assignment this code started. Files may have changed since, so only the task is compared.
fn status(db: &Connection, room: &str, task: &str) -> Result<Value> {
    // A later assignment in the same room does not replace this receipt.
    let (ticket, state, stamp, plan, result): (String, String, String, String, String) = db
        .query_row(
            "SELECT ticket,state,stamp,plan,result FROM work_orders WHERE review=? ORDER BY rowid LIMIT 1",
            [room],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
    let question: String =
        db.query_row("SELECT question FROM reviews WHERE id=?", [room], |r| {
            r.get(0)
        })?;
    ensure!(
        question == task,
        "This code already started another task in room {room}"
    );
    let mut result = serde_json::from_str::<Value>(&result)?;
    super::end_question(&state, &mut result);
    super::normalize_questions(&mut result);
    let plan = serde_json::from_str(&plan)?;
    if result["awaiting_answer"] == true && answerable(&plan, &result).is_err() {
        result["awaiting_answer"] = json!(false);
    }
    let table = super::criterion_table(&plan, &result);
    let mut texts = json!({"criterion_table":table,"result":result});
    // As in the status of the assignment: every text that leaves the engine is masked.
    crate::secrets::Scan::default().fields("assignment", &mut texts);
    Ok(
        json!({"criterion_table":texts["criterion_table"],"sent":true,"room":room,"ticket":ticket,"state":state,"stamp":stamp,"result":texts["result"]}),
    )
}

/// Save the room, used code, receipt and approved assignment in one transaction.
pub(crate) fn queue(
    db: &Connection,
    id: &str,
    code: &str,
    binding: &str,
    mut plan: Value,
) -> Result<()> {
    approvals::apply(db, redeem(code, binding, false))?;
    // The opening records the question and supplies the working copies. Nobody owes an answer.
    db.execute(
        "INSERT INTO omissions SELECT job,'passed' FROM jobs WHERE review=?",
        [id],
    )?;
    db.execute("UPDATE jobs SET state='done' WHERE review=?", [id])?;
    plan["room"] = json!(id);
    plan["ticket"] = json!(crate::fresh());
    plan["version"] = json!(1);
    let stamp = digest(&plan)?;
    db.execute(
        "INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES(?,?,'draft',?,?)",
        params![text(&plan["ticket"]), id, plan.to_string(), stamp],
    )?;
    apply(
        db,
        id,
        Command::Approve { stamp },
        Some(plan["policy"].clone()),
    )?;
    Ok(())
}

#[test]
fn a_repeated_code_shows_unmet_criteria() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = crate::open(&dir.path().join("db"))?;
    db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','do it','abc',0,0,'open');")?;
    let plan = json!({"criteria":"Help\nTests","reviewer":"b"});
    let result = json!({"history":[{"role":"writer"},{"role":"reviewer","verdict":"pass",
        "criteria":crate::criterion_verdicts("Help\nTests","C1 met: guide\nC2 not met: tests")}]});
    db.execute(
        "INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('t','r','complete',?,'s',?)",
        params![plan.to_string(), result.to_string()],
    )?;
    let table = status(&db, "r", "do it")?["criterion_table"].take();
    assert!(text(&table).contains("C2 | not met"), "{table}");
    Ok(())
}

#[test]
fn a_stopped_assignment_waits_for_no_answer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = crate::open(&dir.path().join("db"))?;
    db.execute_batch(
        r#"INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','do it','abc',0,0,'stopped');
        INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('t','r','cancelled','{}','s',
            '{"awaiting_answer":true,"answer_stamp":"a","history":[{"role":"writer","verdict":"question","finding":"Which?"}]}');"#,
    )?;
    let result = status(&db, "r", "do it")?["result"].take();
    assert!(result.get("awaiting_answer").is_none() && result.get("answer_stamp").is_none());
    assert_eq!(result["history"][0]["finding"], "Which?");
    Ok(())
}

#[test]
fn choose_only_unambiguous_permitted_profiles() -> Result<()> {
    let a = "codex:small:low";
    let b = "claude:fixture:high";
    let c = "codex:large:high";
    let mut work = sources::Work {
        profiles: vec![a.into(), b.into(), c.into()],
        required_reviewer: None,
        review_files: vec![],
        setup: vec![],
        test: vec![],
        test_minutes: 15,
        test_read: vec![],
        gjallarhorn: None,
        test_unsandboxed: false,
    };
    assert_eq!(profiles(Some(c), None, &work)?, [c, b]);
    for (writer, reviewer) in [(Some("codex"), None), (Some(b), None), (None, None)] {
        let message = profiles(writer, reviewer, &work).unwrap_err().to_string();
        assert!(message.contains(a) && message.contains(c));
    }
    assert!(profiles(Some("codex:missing:high"), None, &work).is_err());
    work.required_reviewer = Some(c.into());
    assert_eq!(profiles(None, None, &work)?, [b, c]);
    assert_eq!(profiles(Some("claude"), Some("codex"), &work)?, [b, c]);
    assert!(profiles(None, Some(a), &work).is_err());
    Ok(())
}
