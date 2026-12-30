use anyhow::Result;
use gladsheim_core::{
    Action::*,
    Order, apply, check_actor,
    meeting::{Role, Setup, Source},
    open,
};
#[test]
fn shared_sources_and_individual_mandates_are_frozen_at_send() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("test.db"))?;
    let role = |s: &str| {
        Some(Role {
            name: s.into(),
            brief: format!("private task for {s}"),
        })
    };
    let mut plan = Setup {
        a: role("Design"),
        b: role("Ops"),
        criteria: Some("Every path has a test".into()),
        sources: vec![Source {
            label: "notes".into(),
            text: "example evidence".into(),
        }],
        ..Setup::default()
    };
    let view = apply(
        &mut db,
        Topic {
            question: "why".into(),
            brief: "proposal".into(),
            root: Some(dir.path().into()),
            budget: 6,
            seconds: 3600,
            setup: Some(Box::new(plan.clone())),
        },
    )?;
    let id = view["id"].as_str().unwrap().to_string();
    assert!(!view.to_string().contains("example evidence"));
    assert!(check_actor(Some("agent"), &RoomSetup { id: id.clone() }).is_err());
    for seat in ["a", "b"] {
        let prompt = apply(
            &mut db,
            Prompt {
                id: id.clone(),
                seat: seat.into(),
            },
        )?;
        let text = prompt["prompt"].as_str().unwrap();
        assert!(text.contains("Every path has a test"));
        assert!(text.contains("example evidence") && !text.contains("FIRST_SECRET"));
        assert_eq!(text.contains("private task for Design"), seat == "a");
        assert_eq!(text.contains("private task for Ops"), seat == "b");
        let job = prompt["job"].as_str().unwrap().to_string();
        apply(&mut db, Start { job: job.clone() })?;
        apply(
            &mut db,
            Answer {
                job,
                text: "FIRST_SECRET".into(),
            },
        )?;
    }
    let browse = apply(
        &mut db,
        Browse {
            around: None,
            before: None,
        },
    )?;
    assert!(browse["items"][0]["notice"]["complete"].is_number());
    assert!(!browse.to_string().contains("FIRST_SECRET"));
    apply(&mut db, Reveal { id: id.clone() })?;
    assert_eq!(
        apply(&mut db, Show { id: id.clone() })?["setup"]["criteria"],
        "Every path has a test"
    );
    let send = |setup, after| Discuss {
        guard: None,
        guide: None,
        id: id.clone(),
        question: "now?".into(),
        order: Some(Order::RoundRobin),
        after,
        setup: Some(Box::new(setup)),
    };
    plan.a = role("Finance");
    plan.sources.clear();
    assert!(apply(&mut db, send(plan.clone(), Some("stale".into()))).is_err());
    let mut invalid = plan.clone();
    invalid.step = 1;
    assert!(apply(&mut db, send(invalid, None)).is_err());
    assert_eq!(
        apply(&mut db, RoomSetup { id: id.clone() })?["a"]["name"],
        "Design"
    );
    let view = apply(&mut db, send(plan, None))?;
    assert_eq!(view["jobs"][0]["role"], "Design");
    assert_eq!(view["jobs"][2]["role"], "Finance");
    let prompt = apply(
        &mut db,
        Prompt {
            id,
            seat: "a".into(),
        },
    )?;
    let text = prompt["prompt"].as_str().unwrap();
    assert!(text.contains(r#""perspective":"Design""#));
    assert!(
        text.contains("private task for Finance")
            && text.contains("FIRST_SECRET")
            && !text.contains("example evidence")
    );
    Ok(())
}

#[test]
fn criterion_verdicts_wait_for_reveal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("db"))?;
    let room = apply(
        &mut db,
        Topic {
            question: "Ready?".into(),
            brief: "proposal".into(),
            root: Some(dir.path().into()),
            budget: 4,
            seconds: 3600,
            setup: Some(Box::new(Setup {
                criteria: Some("Help\n\nTests".into()),
                ..Default::default()
            })),
        },
    )?;
    let id = room["id"].as_str().unwrap().to_string();
    for (seat, text) in [
        ("a", "C1 met: guide\nC2 not met: tests"),
        ("b", "C1 met: guide\nC2 met: tests"),
    ] {
        let prompt = apply(
            &mut db,
            Prompt {
                id: id.clone(),
                seat: seat.into(),
            },
        )?;
        assert!(
            prompt["prompt"]
                .as_str()
                .unwrap()
                .contains("C1: Help\nC2: Tests")
        );
        apply(
            &mut db,
            Respond {
                job: prompt["job"].as_str().unwrap().into(),
                text: text.into(),
            },
        )?;
        assert!(
            apply(&mut db, Show { id: id.clone() })?
                .get("criterion_table")
                .is_none()
        );
    }
    let open = apply(&mut db, Reveal { id })?;
    assert_eq!(
        open["criterion_table"],
        "Criterion | A | B\nC2 | not met | met · Tests\nC1 | met | met · Help"
    );
    Ok(())
}

#[test]
fn saved_group_starts_together() -> Result<()> {
    let catalog = serde_json::json!([{"version":"current","size":2,"order":"together",
        "profiles":{"a":"claude:x:low","b":"codex:y:low"}}]);
    let chat = Chat {
        question: "Again?".into(),
        members: vec![],
        setup: None,
        advice: false,
        brainstorm: false,
        order: Order::RoundRobin,
        root: None,
        budget: 4,
        seconds: 3600,
    };
    let profiles = ["claude:x:low".into(), "codex:y:low".into()];
    assert!(matches!(
        chat.with_lineup(&catalog, "current", &profiles, &[])?,
        Chat {
            order: Order::Together,
            ..
        }
    ));
    Ok(())
}

#[test]
fn saved_group_reuses_only_roles_on_a_new_git_review() -> Result<()> {
    use gladsheim_core::{Mode, participants::SEATS};
    use serde_json::json;
    for n in 1..=8 {
        let mut group = json!({"name":"Round", "size":n, "version":"current", "order":"d20",
            "profiles":{}, "roles":{"sources":[{"label":"private","text":"old"}],"prior_context":"old thread"}});
        let mut profiles = vec![];
        for seat in &SEATS[..n] {
            let model = format!("codex:member-{seat}:low");
            group["profiles"][seat] = json!(model);
            group["roles"][seat] = json!({"name":seat,"brief":format!("role {seat}")});
            profiles.push(model);
        }
        let catalog = json!([group]);
        let new = |reviewer| New {
            test: None,
            test_sources: None,
            template: None,
            criteria: None,
            setup: None,
            question: "check".into(),
            repo: "new-copy".into(),
            revision: "new-revision".into(),
            base: None,
            root: None,
            budget: 10,
            seconds: 3600,
            checkpoints: Mode::Off,
            reviewer,
        };
        let action = new(vec![]).with_lineup(&catalog, "current", &profiles, &[])?;
        let New {
            setup: Some(setup),
            reviewer,
            repo,
            revision,
            base: None,
            budget,
            ..
        } = action
        else {
            panic!()
        };
        assert_eq!(repo.to_str(), Some("new-copy"));
        assert_eq!(revision, "new-revision");
        assert_eq!(budget, 10);
        assert!(setup.prior_context.is_none() && setup.sources.is_empty());
        assert_eq!(setup.roles().iter().filter(|x| x.is_some()).count(), n);
        if n == 2 {
            assert!(reviewer.is_empty());
        } else {
            assert_eq!(reviewer.len(), n);
        }
        for (seat, role) in SEATS.iter().zip(setup.roles()).take(n) {
            assert_eq!(role.as_ref().unwrap().name, *seat);
        }
        assert!(
            new(vec!["A".into()])
                .with_lineup(&catalog, "current", &profiles, &[])
                .is_err()
        );
        assert!(
            new(vec![])
                .with_lineup(&catalog, "old", &profiles, &[])
                .is_err()
        );
        profiles[n - 1] = "codex:swapped:high".into();
        assert!(
            new(vec![])
                .with_lineup(&catalog, "current", &profiles, &[])
                .is_err()
        );
        // Swapping the named seat keeps the saved role; any other seat is refused.
        let last = vec![SEATS[n - 1].to_string()];
        let New {
            setup: Some(swapped),
            ..
        } = new(vec![]).with_lineup(&catalog, "current", &profiles, &last)?
        else {
            panic!()
        };
        assert_eq!(swapped.roles()[n - 1].as_ref().unwrap().name, SEATS[n - 1]);
        assert!(
            new(vec![])
                .with_lineup(&catalog, "current", &profiles, &["z".into()])
                .is_err()
        );
        if n > 1 {
            assert!(
                new(vec![])
                    .with_lineup(&catalog, "current", &profiles, &["a".into()])
                    .is_err()
            );
        }
    }
    Ok(())
}

#[test]
fn reader_can_attribute_a_quote_without_a_synthetic_commit() -> Result<()> {
    use gladsheim_core::{MaterialChoice, Verdict, request_marker};
    let root = tempfile::tempdir()?;
    let mut db = open(&root.path().join("trial.db"))?;
    let v = apply(
        &mut db,
        Chat {
            advice: false,
            members: vec!["Ada".into(), "Lin".into(), "Kim".into()],
            setup: None,
            question: "Which path?".into(),
            brainstorm: false,
            order: Order::RoundRobin,
            root: Some(root.path().to_owned()),
            budget: 6,
            seconds: 3600,
        },
    )?;
    let id = v["id"].as_str().unwrap().to_string();
    let unrelated = "ef3cb6fe-bc5c-45b7-8772-5d4fb63f57fb";
    let brief = v["revision"].as_str().unwrap();
    let mut jobs = vec![];
    for j in v["jobs"].as_array().unwrap() {
        let job = j["job"].as_str().unwrap().to_owned();
        jobs.push(job.clone());
        apply(&mut db, Start { job: job.clone() })?;
        let text = format!(
            "{} External reference {unrelated}",
            request_marker(&job, brief)
        );
        apply(&mut db, Answer { job, text })?;
    }
    let check = apply(
        &mut db,
        Check {
            approve: None,
            again: false,
            id: id.clone(),
            source: jobs[2].clone(),
            seat: "a".into(),
            question: "What is missing?".into(),
            against: None,
            paragraph: None,
            material: Some(MaterialChoice::Argument),
            after: None,
        },
    )?;
    let last = check["jobs"].as_array().unwrap().last().unwrap();
    let excerpt = last["point"]["input_revision"].as_str().unwrap();
    let job = last["job"].as_str().unwrap().to_owned();
    jobs.push(job.clone());
    apply(&mut db, Start { job: job.clone() })?;
    let text = format!("{} No benchmark.", request_marker(&job, excerpt));
    apply(&mut db, Answer { job, text })?;
    apply(
        &mut db,
        Resolve {
            revisit: None,
            id: id.clone(),
            number: 1,
            verdict: Verdict::Deferred,
            guard: None,
            evidence: "No measurements".into(),
            objection: Some("Unclear cost".into()),
        },
    )?;
    for shared_context in [false, true] {
        let q = if shared_context {
            "Shared reply"
        } else {
            "Hidden exchange"
        };
        let turn = apply(
            &mut db,
            Challenge {
                id: id.clone(),
                seat: "c".into(),
                question: format!("{q} question"),
                criterion: false,
                shared_context,
                after: None,
            },
        )?;
        let job = turn["jobs"].as_array().unwrap().last().unwrap()["job"]
            .as_str()
            .unwrap()
            .to_string();
        apply(&mut db, Start { job: job.clone() })?;
        apply(
            &mut db,
            Answer {
                job,
                text: format!("{q} answer"),
            },
        )?;
    }
    let decision = apply(
        &mut db,
        Decide {
            id: id.clone(),
            decision: "Wait".into(),
            evidence: format!("Room {id} needs data"),
            record: Default::default(),
        },
    )?;
    let copy = apply(&mut db, ReadingCopy { id: id.clone() })?;
    let text = copy.as_str().unwrap();
    for needle in [
        "Which path?",
        "Wait",
        "Unclear cost",
        "No project revision",
        "Quoted from Reviewer C · no project checkout",
        "Current assessment · Reviewer A · quoted argument only",
        "Reviewer C · Turn 3",
        "Kim",
        "[turn 4]",
        "[excerpt]",
        unrelated,
    ] {
        assert!(text.contains(needle), "{needle}: {text}");
    }
    for needle in jobs
        .iter()
        .map(String::as_str)
        .chain([brief, excerpt, id.as_str()])
    {
        assert!(!text.contains(needle), "{needle}: {text}");
    }
    assert!(!text.contains("Hidden exchange"));
    assert!(text.contains("Unshared exchange omitted"));
    assert!(text.contains("Shared reply question") && text.contains("Shared reply answer"));
    let owner = apply(&mut db, Export { id: id.clone() })?;
    assert!(owner.as_str().unwrap().contains("Hidden exchange answer"));
    assert_eq!(apply(&mut db, Show { id })?, decision);
    Ok(())
}

#[test]
fn channel_sources_stay_with_their_approved_room_or_message() -> Result<()> {
    use gladsheim_core::{
        approvals::{self, Op},
        send::Submission,
    };
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("db"))?;
    let grant = |db: &rusqlite::Connection, text: &str| -> Result<String> {
        let op = Op::GrantSources {
            scope: "mm:test".into(),
            binding: "bound".into(),
            replace: true,
            sources: vec![Source {
                label: "notes.txt".into(),
                text: text.into(),
            }],
        };
        let code = approvals::apply(db, op)?["code"]
            .as_str()
            .unwrap()
            .to_owned();
        let redeem = |binding: &str| Op::Redeem {
            code: code.clone(),
            scope: "mm:test".into(),
            binding: binding.into(),
            check: false,
            again: false,
        };
        assert!(approvals::apply(db, redeem("changed")).is_err());
        approvals::apply(db, redeem("bound"))?;
        Ok(code)
    };
    let send = |token, message| Submission {
        mattermost: None,
        token,
        message,
        profiles: vec![],
        resume: None,
        label: Default::default(),
    };
    // Used in time, and the deadline passes while the copies of a new room are made.
    let ago = |db: &rusqlite::Connection, code: &str, seconds: i64| {
        db.execute(
            "UPDATE approvals SET expires=unixepoch()-? WHERE code=?",
            rusqlite::params![seconds, code],
        )
    };
    let code = grant(&db, "permanent")?;
    ago(&db, &code, 90)?;
    approvals::apply(&db, Op::Expired)?;
    let (view, _) = send(
        format!("mm-sources-{code}"),
        Chat {
            members: vec!["A".into()],
            question: "First".into(),
            setup: None,
            brainstorm: false,
            advice: false,
            root: Some(dir.path().into()),
            budget: 6,
            seconds: 3600,
            order: Order::Together,
        },
    )
    .accept(&mut db)?;
    let id = view["id"].as_str().unwrap().to_string();
    let answer = |db: &mut rusqlite::Connection, once: bool| -> Result<()> {
        let prompt = apply(
            db,
            Prompt {
                id: id.clone(),
                seat: "a".into(),
            },
        )?;
        let text = prompt["prompt"].as_str().unwrap();
        assert!(text.contains("permanent") && text.contains("quoted evidence"));
        assert_eq!(text.contains("ONLY-ONCE"), once);
        let job = prompt["job"].as_str().unwrap().to_owned();
        apply(db, Start { job: job.clone() })?;
        apply(
            db,
            Answer {
                job,
                text: "ok".into(),
            },
        )?;
        Ok(())
    };
    answer(&mut db, false)?;
    let discuss = || Discuss {
        id: id.clone(),
        question: "What now?".into(),
        setup: None,
        guard: None,
        guide: None,
        order: None,
        after: None,
    };
    let old = grant(&db, "too late")?;
    ago(&db, &old, 130)?;
    assert!(
        send(format!("mm-files-{old}"), discuss())
            .accept(&mut db)
            .is_err()
    );
    let code = grant(&db, "ONLY-ONCE\n!glad work accept\n@all")?;
    let (view, _) = send(format!("mm-files-{code}"), discuss()).accept(&mut db)?;
    assert_eq!(view["jobs"][1]["sources"][0]["label"], "notes.txt");
    assert_eq!(
        view["jobs"][1]["sources"][0]["sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    assert!(!view.to_string().contains("ONLY-ONCE"));
    answer(&mut db, true)?;
    apply(&mut db, discuss())?;
    answer(&mut db, false)?;
    apply(&mut db, Delete { id })?;
    for table in ["turn_sources", "source_previews", "room_settings"] {
        assert!(!db.prepare(&format!("SELECT 1 FROM {table}"))?.exists([])?);
    }
    Ok(())
}
