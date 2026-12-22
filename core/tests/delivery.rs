#![forbid(unsafe_code)]
use anyhow::Result;
use gladsheim_core::{Action::*, Mode, apply, delivery::*, open};
use std::{
    process::Command,
    sync::{Arc, Barrier},
};
struct Fake {
    calls: usize,
    fail: bool,
}
impl Adapter for Fake {
    fn name(&self) -> &str {
        "test"
    }
    fn ready(&self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    fn start(&mut self, _: &str, _: &str) -> Result<()> {
        self.calls += 1;
        anyhow::ensure!(!self.fail, "lost acknowledgement");
        Ok(())
    }
}
fn fixture() -> Result<(tempfile::TempDir, rusqlite::Connection, String, [String; 2])> {
    let d = tempfile::tempdir()?;
    let repo = d.path().join("repo");
    std::fs::create_dir(&repo)?;
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(&repo)
                .args(args)
                .status()
                .unwrap()
                .success()
        )
    };
    git(&["init", "-q"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "core.hooksPath=",
        "commit",
        "-qm",
        "test",
        "--no-gpg-sign",
        "--allow-empty",
    ]);
    let mut db = open(&d.path().join("db"))?;
    let r = apply(
        &mut db,
        New {
            repo,
            question: "q".into(),
            revision: "HEAD".into(),
            base: None,
            root: Some(d.path().into()),
            budget: 2,
            seconds: 3600,
            checkpoints: Mode::Off,
            reviewer: vec![],
            setup: None,
        },
    )?;
    Ok((
        d,
        db,
        r["id"].as_str().unwrap().into(),
        [0, 1].map(|i| r["jobs"][i]["job"].as_str().unwrap().into()),
    ))
}
#[test]
fn competing_reservations() -> Result<()> {
    let (d, db, _, jobs) = fixture()?;
    db.execute("UPDATE reviews SET remaining=1", [])?;
    let barrier = Arc::new(Barrier::new(2));
    let handles = jobs.map(|job| {
        let path = d.path().join("db");
        let b = barrier.clone();
        let ticket = prepare(
            &db,
            &job,
            &Fake {
                calls: 0,
                fail: false,
            },
        )
        .unwrap();
        std::thread::spawn(move || {
            let mut other = open(&path).unwrap();
            b.wait();
            reserve(&mut other, &ticket).unwrap_or(false)
        })
    });
    assert_eq!(
        handles
            .map(|h| h.join().unwrap())
            .into_iter()
            .filter(|v| *v)
            .count(),
        1
    );
    let status:(i64,i64,i64)=db.query_row("SELECT remaining,(SELECT count(*) FROM deliveries),(SELECT count(*) FROM events WHERE kind='reserved') FROM reviews",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    assert_eq!(status, (0, 1, 1));
    Ok(())
}
#[test]
fn failure_boundaries() -> Result<()> {
    let (d, mut db, id, [a, b]) = fixture()?;
    let mut fake = Fake {
        calls: 0,
        fail: true,
    };
    let t = prepare(&db, &a, &fake)?;
    apply(&mut db, Pause { id: id.clone() })?;
    assert!(reserve(&mut db, &t).is_err());
    apply(&mut db, Resume { id: id.clone() })?;
    assert!(reserve(&mut db, &t)?);
    assert!(!reserve(&mut db, &t)?);
    drop(db);
    let mut db = open(&d.path().join("db"))?;
    recover(&mut db)?;
    assert_eq!(dispatch(&mut db, &a, &mut fake)?, "uncertain");
    assert_eq!(dispatch(&mut db, &a, &mut fake)?, "uncertain");
    assert_eq!(fake.calls, 1);
    assert!(prepare(&db, &b, &fake).is_err());
    apply(
        &mut db,
        Answer {
            job: a,
            text: "late".into(),
        },
    )?;
    assert!(prepare(&db, &b, &fake).is_err());
    apply(&mut db, Resume { id: id.clone() })?;
    let t = prepare(&db, &b, &fake)?;
    reserve(&mut db, &t)?;
    fake.fail = false;
    assert_eq!(dispatch(&mut db, &b, &mut fake)?, "started");
    drop(db);
    let mut db = open(&d.path().join("db"))?;
    recover(&mut db)?;
    assert_eq!(dispatch(&mut db, &b, &mut fake)?, "uncertain");
    assert_eq!(fake.calls, 2);
    assert_eq!(apply(&mut db, Show { id })?["paused"], true);
    Ok(())
}
#[test]
fn crash_between_claim_and_start() -> Result<()> {
    let (_d, mut db, id, [a, b]) = fixture()?;
    let mut fake = Fake {
        calls: 0,
        fail: false,
    };
    for job in [&a, &b] {
        let t = prepare(&db, job, &fake)?;
        reserve(&mut db, &t)?;
    }
    db.execute("UPDATE deliveries SET state='claimed' WHERE job=?", [&a])?;
    db.execute("UPDATE jobs SET state='reserved' WHERE job=?", [&a])?;
    recover(&mut db)?;
    assert_eq!(dispatch(&mut db, &a, &mut fake)?, "uncertain");
    assert!(dispatch(&mut db, &b, &mut fake).is_err());
    apply(&mut db, Stop { id })?;
    assert_eq!(dispatch(&mut db, &b, &mut fake)?, "cancelled");
    assert_eq!(fake.calls, 0);
    Ok(())
}

#[test]
fn late_worker_cannot_resolve_uncertainty() -> Result<()> {
    let (_dir, mut db, _, [job, _]) = fixture()?;
    let mut fake = Fake {
        calls: 0,
        fail: false,
    };
    let ticket = prepare(&db, &job, &fake)?;
    assert!(reserve(&mut db, &ticket)?);
    db.execute(
        "INSERT INTO native_runs(job,provider) VALUES(?,'fixture')",
        [&job],
    )?;
    assert_eq!(dispatch(&mut db, &job, &mut fake)?, "started");
    recover(&mut db)?;
    let late = |db: &mut rusqlite::Connection| {
        gladsheim_core::complete_native(db, job.clone(), "late".into())
    };
    assert!(late(&mut db).is_err());
    apply(
        &mut db,
        Answer {
            job: job.clone(),
            text: "checked".into(),
        },
    )?;
    assert!(late(&mut db).is_err());
    assert_eq!(dispatch(&mut db, &job, &mut fake)?, "manual_recovery");
    assert_eq!(fake.calls, 1);
    Ok(())
}

#[test]
fn local_restart_releases_only_unclaimed_turns_once() -> Result<()> {
    struct Local;
    impl Adapter for Local {
        fn name(&self) -> &str {
            "claude"
        }
        fn ready(&self, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
        fn start(&mut self, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
    }
    let (dir, mut db, id, [a, b]) = fixture()?;
    for job in [&a, &b] {
        let t = prepare(&db, job, &Local)?;
        assert!(reserve_native(&mut db, &t, "model", "low")?);
    }
    assert_eq!(dispatch(&mut db, &b, &mut Local)?, "started");
    drop(db);
    let mut db = open(&dir.path().join("db"))?;
    recover(&mut db)?;
    recover(&mut db)?;
    let view = apply(&mut db, Show { id: id.clone() })?;
    assert_eq!(view["remaining"], 1);
    assert_eq!(view["paused"], true);
    assert_eq!(view["jobs"][0]["state"], "ready");
    assert!(view["jobs"][0].get("native").is_none());
    assert_eq!(view["jobs"][1]["state"], "uncertain");
    assert!(prepare(&db, &a, &Local).is_err());
    assert!(apply(&mut db, Resume { id: id.clone() }).is_err());
    apply(
        &mut db,
        Answer {
            job: b,
            text: "verified".into(),
        },
    )?;
    apply(&mut db, Resume { id })?;
    let t = prepare(&db, &a, &Local)?;
    assert!(reserve_native(&mut db, &t, "model", "low")?);
    Ok(())
}

#[test]
fn pause_before_local_claim_releases_once() -> Result<()> {
    struct Native;
    impl Adapter for Native {
        fn name(&self) -> &str {
            "codex"
        }
        fn ready(&self, _: &str, _: &str) -> Result<()> {
            Ok(())
        }
        fn start(&mut self, _: &str, _: &str) -> Result<()> {
            panic!("must not dispatch")
        }
    }
    let (_d, mut db, id, [job, _]) = fixture()?;
    let ticket = prepare(&db, &job, &Native)?;
    assert!(reserve_native(&mut db, &ticket, "model", "low")?);
    apply(&mut db, Pause { id: id.clone() })?;
    assert_eq!(
        dispatch(&mut db, &job, &mut Native)?,
        "released_before_start"
    );
    assert!(dispatch(&mut db, &job, &mut Native).is_err());
    recover(&mut db)?;
    let view = apply(&mut db, Show { id: id.clone() })?;
    assert_eq!(view["paused"], true);
    assert_eq!(view["remaining"], 2);
    assert_eq!(view["jobs"][0]["state"], "ready");
    assert!(prepare(&db, &job, &Native).is_err());
    apply(&mut db, Resume { id })?;
    assert!(prepare(&db, &job, &Native).is_ok());
    Ok(())
}

#[test]
fn legacy_history_and_atomic_origins() -> Result<()> {
    let (dir, db, id, [job, _]) = fixture()?;
    // Reproduce the pre-origin database without changing the historical row.
    db.execute("DROP TABLE event_origins", [])?;
    db.pragma_update(None, "user_version", 0)?;
    drop(db);
    let mut db = open(&dir.path().join("db"))?;
    let history = || History { id: id.clone() };
    let original = apply(&mut db, history())?;
    assert_eq!(original[0]["version"], 0);
    assert_eq!(original[0]["actor"], "unknown");
    db.execute_batch(
        "CREATE TEMP TRIGGER reject_origin BEFORE INSERT ON event_origins
        BEGIN SELECT RAISE(ABORT,'simulated failure'); END;",
    )?;
    assert!(apply(&mut db, Start { job: job.clone() }).is_err());
    assert_eq!(apply(&mut db, history())?, original);
    assert_eq!(apply(&mut db, Show { id: id.clone() })?["remaining"], 2);
    db.execute("DROP TRIGGER reject_origin", [])?;
    apply(&mut db, Start { job: job.clone() })?;
    apply(
        &mut db,
        Answer {
            job,
            text: "private answer".into(),
        },
    )?;
    let log = apply(&mut db, history())?;
    assert_eq!(log[0], original[0]);
    assert_eq!(log[1]["version"], 1);
    assert_eq!(log[1]["actor"], "owner");
    assert_eq!(log[2]["position"], 3);
    assert!(!log.to_string().contains("private answer"));
    drop(db);
    assert_eq!(apply(&mut open(&dir.path().join("db"))?, history())?, log);
    Ok(())
}

#[test]
fn local_history_requires_reveal_and_same_preview() -> Result<()> {
    use serde_json::json;
    let (d, mut db, id, _) = fixture()?;
    let scope = "a".repeat(64);
    let revision = apply(&mut db, Show { id: id.clone() })?["revision"].clone();
    let mut catalog = json!({"interactive":true,"scope":scope,"channel":"demo","destination":"private","projects":{"selected":{"path":d.path().join("repo"),"revision":revision}}});
    let share = |catalog: &serde_json::Value, digest: Option<&str>| SharePreview {
        id: id.clone(),
        catalog: catalog.clone(),
        bind_digest: digest.map(str::to_owned),
    };
    let reconnect = || BindChat {
        id: id.clone(),
        scope: scope.clone(),
    };
    assert!(apply(&mut db, reconnect()).is_err());
    db.execute(
        "UPDATE jobs SET state='done',answer='public' WHERE review=?",
        [&id],
    )?;
    db.execute("INSERT INTO native_runs(job,provider,model,effort) SELECT job,'claude','fixture','low' FROM jobs WHERE review=?", [&id])?;
    db.execute(
        "INSERT INTO deliveries SELECT job,'claude','sha','done' FROM jobs WHERE review=?",
        [&id],
    )?;
    assert!(apply(&mut db, share(&catalog, None)).is_err());
    apply(&mut db, Reveal { id: id.clone() })?;
    apply(
        &mut db,
        PrivateNote {
            id: id.clone(),
            text: "never share me".into(),
        },
    )?;
    assert!(apply(&mut db, reconnect()).is_err());
    let data = apply(&mut db, share(&catalog, None))?;
    assert_eq!(data["opening"], "independent");
    assert_eq!(data["messages"].as_array().unwrap().len(), 2);
    assert!(!data.to_string().contains("never share me"));
    let digest = data["digest"].as_str();
    assert!(apply(&mut db, share(&catalog, Some("incorrect"))).is_err());
    catalog["projects"]["selected"]["revision"] = json!("changed");
    assert!(apply(&mut db, share(&catalog, digest)).is_err());
    catalog["projects"]["selected"]["revision"] = revision;
    assert!(apply(&mut db, Show { id: id.clone() })?["mattermost"].is_null());
    apply(&mut db, share(&catalog, digest))?;
    apply(&mut db, reconnect())?;
    assert!(apply(&mut db, share(&catalog, digest)).is_err());
    Ok(())
}

#[test]
fn recover_only_a_confirmed_private_review() -> Result<()> {
    use gladsheim_core::send::Submission;
    let (d, mut db, initial, _) = fixture()?;
    let sha: String = db.query_row("SELECT revision FROM reviews WHERE id=?", [initial], |r| {
        r.get(0)
    })?;
    let request = || Submission {
        token: "mm-card".into(),
        mattermost: Some("a".repeat(64)),
        message: New {
            repo: d.path().join("repo"),
            question: "install".into(),
            revision: sha.clone(),
            base: None,
            root: Some(d.path().into()),
            budget: 7,
            seconds: 3600,
            checkpoints: Mode::Off,
            reviewer: vec![],
            setup: None,
        },
        profiles: vec!["claude:fixture:low".into(), "codex:fixture:low".into()],
        resume: None,
        label: Default::default(),
    };
    assert!(request().confirmed_review(&mut db).is_err());
    let before = db.total_changes();
    let unavailable = request()
        .accept_with_preflight(&mut db, |profiles| {
            assert_eq!(profiles.len(), 2);
            anyhow::bail!("second client missing")
        })
        .unwrap_err();
    assert_eq!(unavailable.to_string(), "second client missing");
    assert_eq!(db.total_changes(), before);
    let (room, fresh) = request().accept(&mut db)?;
    assert!(fresh);
    let mut adapter = Fake {
        calls: 0,
        fail: false,
    };
    for j in room["jobs"].as_array().unwrap() {
        assert!(request().confirmed_review(&mut db).is_err());
        let job = j["job"].as_str().unwrap();
        let ticket = prepare(&db, job, &adapter)?;
        assert!(reserve_native(&mut db, &ticket, "fixture", "low")?);
        assert!(request().confirmed_review(&mut db).is_err());
        dispatch(&mut db, job, &mut adapter)?;
    }
    let changes = db.total_changes();
    let (prior, fresh) =
        request().accept_with_preflight(&mut db, |_| panic!("unexpected client check"))?;
    assert!(!fresh);
    assert_eq!(prior["id"], room["id"]);
    let mut changed = request();
    changed.profiles.swap(0, 1);
    assert!(
        changed
            .accept_with_preflight(&mut db, |_| panic!("changed request"))
            .is_err()
    );
    assert_eq!(db.total_changes(), changes);
    for _ in 0..2 {
        let found = request().confirmed_review(&mut db)?;
        assert_eq!(found["id"], room["id"]);
        assert_eq!(found.as_object().unwrap().len(), 3);
        assert!(found.get("question").is_none());
        assert_eq!(found["jobs"].as_array().unwrap().len(), 2);
        assert_eq!(
            db.query_row(
                "SELECT remaining FROM reviews WHERE id=?",
                [found["id"].as_str().unwrap()],
                |r| r.get::<_, i64>(0)
            )?,
            5
        );
        assert!(found["jobs"][0]["answer"].is_null());
    }
    let mut other = request();
    other.mattermost = Some("b".repeat(64));
    assert!(other.confirmed_review(&mut db).is_err());
    let mut changed = request();
    changed.profiles.reverse();
    assert!(changed.confirmed_review(&mut db).is_err());
    for field in [0, 1] {
        let mut modified = request();
        let New {
            question, revision, ..
        } = &mut modified.message
        else {
            unreachable!()
        };
        if field == 0 {
            question.push('!')
        } else {
            revision.push('!')
        }
        assert!(modified.confirmed_review(&mut db).is_err());
    }
    assert_eq!(db.total_changes(), changes);
    for change in [
        "UPDATE reviews SET paused=1",
        "UPDATE reviews SET deadline=unixepoch()-1",
        "UPDATE reviews SET phase='open'",
        "UPDATE jobs SET state='uncertain' WHERE job IN (SELECT job FROM deliveries LIMIT 1)",
        "UPDATE deliveries SET state='uncertain'",
    ] {
        db.execute(change, [])?;
        assert!(request().confirmed_review(&mut db).is_err());
        db.execute(
            "UPDATE reviews SET paused=0,deadline=unixepoch()+3600,phase='blind'",
            [],
        )?;
        db.execute(
            "UPDATE jobs SET state='reserved' WHERE state='uncertain'",
            [],
        )?;
        db.execute("UPDATE deliveries SET state='started'", [])?;
        request().confirmed_review(&mut db)?;
    }
    assert_eq!(adapter.calls, 2);
    Ok(())
}

#[test]
fn reading_copy_keeps_source_and_recheck_separate_across_rooms() -> Result<()> {
    use gladsheim_core::{MaterialChoice, recheck::Request};
    let (d, mut db, id, jobs) = fixture()?;
    let repo = d.path().join("repo");
    db.execute("UPDATE reviews SET remaining=10", [])?;
    let answer = |db: &mut rusqlite::Connection, job: &str, text: &str| -> Result<()> {
        apply(db, Start { job: job.into() })?;
        apply(
            db,
            Answer {
                job: job.into(),
                text: text.into(),
            },
        )?;
        Ok(())
    };
    for j in &jobs {
        answer(&mut db, j, "Installer works")?;
    }
    let v = apply(&mut db, Reveal { id: id.clone() })?;
    let origin = v["revision"].as_str().unwrap();
    let v = apply(
        &mut db,
        Check {
            id: id.clone(),
            seat: "a".into(),
            source: jobs[1].clone(),
            question: "Evidence?".into(),
            paragraph: None,
            material: Some(MaterialChoice::Argument),
            after: None,
        },
    )?;
    answer(&mut db, v["jobs"][2]["job"].as_str().unwrap(), "Unverified")?;
    assert!(
        Command::new("git")
            .current_dir(&repo)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.hooksPath=",
                "commit",
                "-qm",
                "fix",
                "--no-gpg-sign",
                "--allow-empty"
            ])
            .status()?
            .success()
    );
    let mut request = Request {
        id: id.clone(),
        number: 1,
        question: None,
        criterion: None,
        material: Some("Private attachment".into()),
        repo: Some(repo.clone()),
        revision: Some("HEAD".into()),
        approve: None,
    };
    let preview = apply(&mut db, Recheck(Box::new(request.clone())))?;
    request.approve = Some(preview["approve"].as_str().unwrap().into());
    let v = apply(&mut db, Recheck(Box::new(request)))?;
    let amended = v["points"][0]["revision"].as_str().unwrap();
    assert_ne!(origin, amended);
    answer(
        &mut db,
        v["jobs"][3]["job"].as_str().unwrap(),
        "Verified fix",
    )?;
    let v = apply(
        &mut db,
        Revise {
            id: id.clone(),
            point: Some(1),
            question: None,
            repo,
            revision: "HEAD".into(),
            root: Some(d.path().into()),
        },
    )?;
    let new = v["id"].as_str().unwrap();
    for j in v["jobs"].as_array().unwrap() {
        answer(&mut db, j["job"].as_str().unwrap(), "Needs tests")?;
    }
    apply(&mut db, Reveal { id: new.into() })?;
    apply(
        &mut db,
        Decide {
            id: new.into(),
            decision: "Wait".into(),
            evidence: "Coverage missing".into(),
            record: Default::default(),
        },
    )?;
    let read = || ReadingCopy { id: new.into() };
    let copy = apply(&mut db, read())?;
    let s = copy.as_str().unwrap();
    assert!(s.contains(&format!("Quoted from Reviewer B · Git revision {origin}")));
    assert!(!s.contains(&format!("Quoted from Reviewer B · Git revision {amended}")));
    assert!(s.contains("Earlier assessment · Reviewer A · quoted argument only"));
    assert!(s.contains(&format!(
        "Earlier assessment · Reviewer A · Git revision {amended}"
    )));
    assert!(s.contains("Verified fix") && s.contains("Carried forward without a separate check"));
    assert!(s.contains("Supplement omitted") && !s.contains("Private attachment"));
    // Simulate a carried record without a retained reassessment mapping.
    db.execute("DELETE FROM reassessments WHERE review=?", [id])?;
    let copy = apply(&mut db, read())?;
    assert!(
        copy.as_str()
            .unwrap()
            .contains("Earlier reviewer not recorded")
    );
    Ok(())
}
#[test]
fn held_seat_needs_no_client_and_shows_who_listens() -> Result<()> {
    use gladsheim_core::{Order, send::Submission};
    let d = tempfile::tempdir()?;
    let mut db = open(&d.path().join("db"))?;
    let room = apply(
        &mut db,
        Chat {
            advice: false,
            members: vec!["Ada".into(), "Lin".into()],
            setup: None,
            question: "q".into(),
            brainstorm: false,
            order: Order::Together,
            root: Some(d.path().into()),
            budget: 6,
            seconds: 3600,
        },
    )?;
    let id = room["id"].as_str().unwrap().to_owned();
    db.execute(
        "UPDATE jobs SET state='done',answer='public' WHERE review=?",
        [&id],
    )?;
    let seat = |db: &mut rusqlite::Connection, seat: &str| {
        apply(
            db,
            Seat {
                id: id.clone(),
                seat: seat.into(),
                release: false,
                session: None,
            },
        )
    };
    let view = seat(&mut db, "a")?;
    assert_eq!(view["participants"][0]["listening"], false);
    let hear = |seat: &str| Hear {
        id: id.clone(),
        seat: seat.into(),
    };
    let view = apply(&mut db, hear("a"))?;
    assert_eq!(view["participants"][0]["listening"], true);
    // Polling alone takes no seat.
    assert_eq!(
        apply(&mut db, hear("b"))?["participants"][1]["listening"],
        false
    );
    let request = |token: &str| Submission {
        token: token.into(),
        mattermost: None,
        message: Discuss {
            guard: None,
            setup: None,
            guide: None,
            id: id.clone(),
            question: "next".into(),
            order: Some(Order::Together),
            after: None,
        },
        profiles: vec!["claude:fixture:low".into(), "codex:fixture:low".into()],
        resume: None,
        label: Default::default(),
    };
    let missing = request("one")
        .accept_with_preflight(&mut db, |needed| {
            assert_eq!(needed, ["codex:fixture:low"]);
            anyhow::bail!("codex missing")
        })
        .unwrap_err();
    assert_eq!(missing.to_string(), "codex missing");
    seat(&mut db, "b")?;
    request("two").accept_with_preflight(&mut db, |needed| {
        assert!(needed.is_empty());
        Ok(())
    })?;
    Ok(())
}
