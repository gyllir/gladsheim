use anyhow::Result;
use gladsheim_core::{Action, adopt, apply, open, sources, work, workspace};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(repo)
        .args([
            "-c",
            "user.name=Sample",
            "-c",
            "user.email=sample@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().into()
}

#[test]
fn the_approved_snapshot_is_reviewed_and_adopted_from_head() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let repo = root.join("source");
    fs::create_dir(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Olga"]);
    git(&repo, &["config", "user.email", "olga@example.org"]);
    fs::write(repo.join("old"), "original\n")?;
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "seed"]);
    let head = git(&repo, &["rev-parse", "HEAD"]);
    fs::write(repo.join("old"), "staged\n")?;
    git(&repo, &["add", "old"]);
    fs::write(repo.join("old"), "session\n")?;
    fs::write(repo.join("new"), "unfinished\n")?;
    let index = fs::read(repo.join(".git/index"))?;
    let objects = git(&repo, &["count-objects", "-v"]);
    let mut db = open(&root.join("state.db"))?;
    let policy = |db: &Connection, base: &str| sources::work_policy(&root, db, base);
    let mut req = work::delegate::Request {
        task: "Finish the example".into(),
        repo: repo.clone(),
        with_edits: false,
        template: None,
        criteria: Some("Both lines".into()),
        to: None,
        reviewer: None,
        scope: None,
        minutes: 15,
        fixes: 1,
        red_green: false,
        seconds: 0,
        quiet: false,
        approve: None,
        root: Some(root.clone()),
    };
    let run = |db: &mut Connection, req: &work::delegate::Request| {
        work::delegate::run(db, req, Some(&"f".repeat(64)), policy)
    };
    assert!(
        run(&mut db, &req)
            .unwrap_err()
            .to_string()
            .contains("gladsheim source allow")
    );
    for op in [
        sources::Op::Local {
            name: "example".into(),
            path: repo.clone(),
        },
        sources::Op::Allow {
            name: "example".into(),
            profiles: vec!["codex:fixture:low".into(), "claude:fixture:low".into()],
            reviewer: Some("claude:fixture:low".into()),
            review_files: vec![],
            setup: None,
            test: vec![],
            test_minutes: 5,
            unsandboxed_test: false,
            test_read: vec![],
            gjallarhorn: None,
        },
    ] {
        sources::run(&root, op, sources::list(&db)?, |a| apply(&mut db, a))?;
    }
    // A mirror with the same commit is not the permitted checkout.
    let (_, mirror) = workspace::prepare(&repo, &head, Some(&root), 1)?;
    req.repo = mirror[0].path().to_owned();
    assert!(run(&mut db, &req).is_err());
    req.repo = repo.clone();
    req.red_green = true;
    assert!(
        run(&mut db, &req)
            .unwrap_err()
            .to_string()
            .contains("configured project test")
    );
    req.red_green = false;
    let plain = run(&mut db, &req)?;
    assert_eq!(plain["plan"]["notice_scope"], "f".repeat(64));
    assert!(
        plain["summary"]
            .as_str()
            .unwrap()
            .contains("notice without content")
    );
    req.quiet = true;
    let quiet = run(&mut db, &req)?;
    assert!(quiet["plan"]["notice_scope"].is_null());
    req.quiet = false;
    req.approve = Some(quiet["code"].as_str().unwrap().into());
    assert!(run(&mut db, &req).is_err());
    req.approve = None;
    assert_eq!(plain["revision"], head);
    assert_eq!(plain["local_edits"], 2);
    req.with_edits = true;
    let token = ["gh", "p_", &"Za7b".repeat(9)].concat();
    fs::write(repo.join("new"), format!("unfinished\n{token}\n"))?;
    let original = req.task.clone();
    req.task = format!("Finish {token}");
    let warning = run(&mut db, &req)?;
    assert_eq!(warning["secrets"]["count"], 2);
    assert!(!warning.to_string().contains(&token));
    assert!(
        warning["secret_notice"]
            .as_str()
            .unwrap()
            .contains("new:2 GitHub")
    );
    req.approve = warning["code"].as_str().map(String::from);
    req.task = req.task.replace("Za7b", "Ya7b");
    let error = run(&mut db, &req).unwrap_err();
    assert!(!format!("{error:#}").contains(&token));
    req.task = original;
    req.approve = None;
    fs::write(repo.join("new"), "unfinished\n")?;
    let shown = run(&mut db, &req)?;
    assert_eq!(shown["plan"]["review_base"], head);
    assert_ne!(shown["revision"], head);
    assert_eq!(shown["edits"], json!(["A  new", "M  old"]));
    assert_eq!(git(&repo, &["count-objects", "-v"]), objects);
    assert_eq!(apply(&mut db, Action::List)?, json!([]));
    // The reviewer also gets a large deletion, so the preview checks it.
    let big = format!("{token}\n{}", "-".repeat(65 << 20));
    fs::write(repo.join("big"), big)?;
    git(&repo, &["add", "big"]);
    git(&repo, &["commit", "-qm", "large file", "--", "big"]);
    fs::remove_file(repo.join("big"))?;
    let deleted = run(&mut db, &req)?;
    assert_eq!(deleted["secrets"]["count"], 1, "{}", deleted["secrets"]);
    git(&repo, &["reset", "-q", "--soft", &head]);
    git(&repo, &["rm", "-q", "--cached", "big"]);
    req.approve = Some(shown["code"].as_str().unwrap().into());
    assert!(work::delegate::run(&mut db, &req, Some(&"a".repeat(64)), policy).is_err());
    assert!(work::delegate::run(&mut db, &req, None, policy).is_err());
    fs::write(repo.join("new"), "changed\n")?;
    assert!(run(&mut db, &req).is_err());
    fs::write(repo.join("new"), "unfinished\n")?;
    req.fixes = 0;
    assert!(run(&mut db, &req).is_err());
    req.fixes = 1;
    db.execute_batch("CREATE TRIGGER fail_queue BEFORE UPDATE ON work_orders BEGIN SELECT raise(ABORT,'no queue'); END")?;
    assert!(run(&mut db, &req).is_err());
    assert_eq!(apply(&mut db, Action::List)?, json!([]));
    db.execute_batch("DROP TRIGGER fail_queue")?;
    let sent = run(&mut db, &req)?;
    assert_eq!(sent["state"], "queued");
    assert_eq!(sent, run(&mut db, &req)?);
    // A lost reply is read again even if the session changed a file since.
    fs::write(repo.join("new"), "later\n")?;
    assert_eq!(sent, run(&mut db, &req)?);
    req.task.push('!');
    assert!(run(&mut db, &req).is_err());
    req.task.pop();
    fs::write(repo.join("new"), "unfinished\n")?;
    let id = sent["room"].as_str().unwrap().to_owned();
    let view = apply(&mut db, Action::Show { id: id.clone() })?;
    assert_eq!(view["question"], req.task);
    assert!(
        view["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|j| j["state"] == "done" && j["omission"] == "passed")
    );
    let order = work::apply(&db, &id, work::Command::Status, None)?;
    let plan = &order["plan"];
    let snapshot = plan["base"].as_str().unwrap();
    // A held question survives reopening. Only its own stamp can release it.
    let now: i64 = db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    let held = json!({"started":1,"deadline":now-5,"revision":snapshot,
        "awaiting_answer":true,"answer_stamp":"question-1","next":"owner",
        "history":[{"role":"writer","profile":plan["writer"],"revision":snapshot,
            "verdict":"question","finding":format!("Which line? {token}"),"asked_at":now-60}]});
    db.execute(
        "UPDATE work_orders SET result=?,state='held' WHERE review=?",
        rusqlite::params![held.to_string(), id],
    )?;
    let offered =
        |db: &mut Connection| anyhow::Ok(run(db, &req)?["result"]["awaiting_answer"] == true);
    assert!(offered(&mut db)?);
    // The repeated receipt masks what a client wrote, like the status.
    assert!(!run(&mut db, &req)?.to_string().contains(&token));
    // With one call left no answer can lead to a finished review.
    let limit = |db: &Connection, n: u64| {
        db.execute(
            "UPDATE work_orders SET plan=json_set(plan,'$.budget',?)",
            [n],
        )
    };
    limit(&db, 2)?;
    assert!(!offered(&mut db)?);
    limit(&db, 4)?;
    drop(db);
    let mut db = open(&root.join("state.db"))?;
    let answer = |stamp: &str, text: &str| work::Command::Answer {
        text: text.into(),
        expected: Some(stamp.into()),
    };
    let cmd = || answer("question-1", "The second line");
    assert!(
        gladsheim_core::check_actor(
            Some("job"),
            &Action::Work {
                id: id.clone(),
                command: cmd()
            }
        )
        .is_err()
    );
    let permitted = Some(plan["policy"].clone());
    for stale in [answer("question-0", "No"), answer("question-1", " ")] {
        assert!(work::apply(&db, &id, stale, permitted.clone()).is_err());
    }
    assert!(work::apply(&db, &id, cmd(), None).is_err());
    let queued = work::apply(&db, &id, cmd(), permitted.clone())?;
    assert_eq!(queued["state"], "queued");
    assert_eq!(queued["stamp"], sent["stamp"]);
    assert_eq!(queued["result"]["next"], "writer");
    assert!(queued["result"]["deadline"].as_i64().unwrap() >= now + 55);
    assert!(work::apply(&db, &id, cmd(), permitted).is_err());
    let paused = work::apply(&db, &id, work::Command::Pause, None)?;
    let resumed = work::apply(&db, &id, work::Command::Resume, None)?;
    assert_eq!(paused["result"]["deadline"], resumed["result"]["deadline"]);
    assert_eq!(
        work::apply(&db, &id, work::Command::History, None)?[0]["findings"][0]["answer"],
        "The second line"
    );
    let share = |revision: &str| Action::SharePreview {
        id: id.clone(),
        catalog: json!({"channel":"test","destination":"test","interactive":true,
            "scope":"f".repeat(64),"projects":{"example":{"path":repo,"revision":revision}}}),
        bind_digest: None,
    };
    assert!(apply(&mut db, share(&head)).is_err());
    let card = apply(&mut db, share(snapshot))?;
    assert!(
        card["header"]
            .as_str()
            .unwrap()
            .starts_with("Gladsheim · Handover")
    );
    assert!(
        card["messages"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Check status with")
    );
    assert_eq!(card["assignment"], plan["ticket"]);
    assert_eq!(card["pair"], json!([plan["writer"], plan["reviewer"]]));
    assert!(
        card["messages"][0]["text"]
            .as_str()
            .unwrap()
            .contains(&req.task)
    );
    let (_, copies) = workspace::prepare(&repo, snapshot, Some(&root), 1)?;
    let path = copies[0].path();
    let before = workspace::git_state(path)?;
    fs::write(path.join("finished"), "writer\n")?;
    let writer = workspace::commit_worktree(path, snapshot, plan, &before, &|| false)?;
    let revision = writer["revision"].as_str().unwrap().to_owned();
    let result = json!({"started":2,"checkout":path,"revision":revision,"reviewed":revision,"history":[writer,
        {"role":"reviewer","revision":revision,"verdict":"pass","finding":"Both lines checked"}]});
    db.execute(
        "UPDATE work_orders SET result=?,state='complete' WHERE review=?",
        rusqlite::params![result.to_string(), id],
    )?;
    // A thread opened now has to say how the owner accepts.
    let card = apply(&mut db, share(snapshot))?;
    assert!(
        card["messages"][0]["text"]
            .as_str()
            .unwrap()
            .contains("`!glad work accept`")
    );
    assert!(
        card["messages"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Ready for acceptance")
    );
    let mut german = share(snapshot);
    if let Action::SharePreview { catalog, .. } = &mut german {
        catalog["language"] = json!("de");
    }
    let translated = apply(&mut db, german)?;
    assert!(
        translated["header"]
            .as_str()
            .unwrap()
            .starts_with("Gladsheim · Übergabe")
    );
    assert!(
        translated["messages"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Fertig zur Abnahme")
    );
    assert_ne!(card["digest"], translated["digest"]);
    let status = work::apply(&db, &id, work::Command::Status, None)?;
    assert_eq!(status["diff"]["text"], writer["diff"]);
    let scope = "f".repeat(64);
    let queued = apply(
        &mut db,
        Action::ChatQueue {
            scope: scope.clone(),
        },
    )?;
    let notice = queued[0]["notice"].as_str().unwrap();
    assert_eq!(
        queued,
        json!([{"local":&id[..8],"state":"complete","notice":notice}])
    );
    for state in ["uncertain", "sent"] {
        apply(
            &mut db,
            Action::ChatReceipt {
                scope: scope.clone(),
                job: notice.into(),
                status: state.into(),
            },
        )?;
    }
    assert_eq!(apply(&mut db, Action::ChatQueue { scope })?, json!([]));
    for line in ["-original", "+session", "+unfinished", "+writer"] {
        assert!(writer["diff"].as_str().unwrap().contains(line));
    }
    let accept = || work::Command::Accept {
        reason: Some("Two independent passes".into()),
        revision: revision.clone(),
        stamp: sent["stamp"].as_str().unwrap().into(),
    };
    assert!(work::apply(&db, &id, accept(), None).is_err());
    let saved = sources::list(&db)?.remove(0);
    let mut moved = saved.clone();
    moved.path = mirror[0].path().to_owned();
    db.execute(
        "UPDATE sources SET entry=?",
        [serde_json::to_string(&moved)?],
    )?;
    assert!(work::apply_with_policy(&db, &id, accept(), |base| policy(&db, base)).is_err());
    db.execute(
        "UPDATE sources SET entry=?",
        [serde_json::to_string(&saved)?],
    )?;
    work::apply_with_policy(&db, &id, accept(), |base| policy(&db, base))?;
    let branch = |db: &mut Connection, approve| -> Result<Value> {
        adopt::run(
            adopt::Op::Branch {
                id: id.clone(),
                revision: None,
                source: None,
                branch: Some("accepted".into()),
                onto: None,
                author: None,
                message: None,
                ticket: None,
                approve,
            },
            sources::list(db)?,
            |a| apply(db, a),
        )
    };
    let preview = branch(&mut db, None)?;
    assert_eq!(preview["preview"]["base"], head);
    assert!(
        preview["preview"]["summary"]
            .as_str()
            .unwrap()
            .contains("Two independent passes")
    );
    branch(
        &mut db,
        Some(preview["preview"]["approval"].as_str().unwrap().into()),
    )?;
    // The snapshot and the writer's commit become one commit of the owner on HEAD.
    assert_eq!(
        git(&repo, &["show", "-s", "--format=%an|%s|%P", "accepted"]),
        format!("Olga|Finish the example|{head}")
    );
    assert_eq!(
        git(&repo, &["rev-parse", "accepted^{tree}"]),
        git(path, &["rev-parse", "HEAD^{tree}"])
    );
    assert_eq!(git(&repo, &["show", "accepted:new"]), "unfinished");
    assert_eq!(git(&repo, &["show", "accepted:finished"]), "writer");
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(repo.join(".git/index"))?, index);
    assert_eq!(fs::read_to_string(repo.join("old"))?, "session\n");
    assert_eq!(fs::read_to_string(repo.join("new"))?, "unfinished\n");
    assert!(!repo.join("finished").exists());
    Ok(())
}
