use anyhow::Result;
use gladsheim_core::{Action::*, Order, apply, open, progress, work};

#[test]
fn unfinished_text_stays_in_owner_views() -> Result<()> {
    for blind in [false, true] {
        let dir = tempfile::tempdir()?;
        let mut db = open(&dir.path().join("db"))?;
        let root = Some(dir.path().into());
        let question = "Which?".into();
        let view = apply(
            &mut db,
            if blind {
                Topic {
                    question,
                    brief: "proposal".into(),
                    root,
                    budget: 4,
                    seconds: 60,
                    setup: None,
                }
            } else {
                Chat {
                    question,
                    root,
                    budget: 4,
                    seconds: 60,
                    setup: None,
                    advice: false,
                    members: vec![],
                    brainstorm: false,
                    order: Order::Together,
                }
            },
        )?;
        let id = view["id"].as_str().unwrap().to_owned();
        let job = view["jobs"][0]["job"].as_str().unwrap().to_owned();
        apply(&mut db, Start { job: job.clone() })?;
        progress::step(&job, "Writing");
        progress::partial(&job, "item", "unfinished marker", false);
        for action in [
            Show { id: id.clone() },
            Round {
                id: id.clone(),
                jobs: vec![job.clone()],
            },
        ] {
            let view = apply(&mut db, action)?;
            let seen = &view["jobs"][0]["progress"];
            assert_eq!(seen["steps"], 1);
            assert_eq!(seen.get("last").is_none(), blind);
            assert_eq!(seen.get("partial").is_none(), blind);
            assert_eq!(view.to_string().contains("unfinished marker"), !blind);
            assert!(view["jobs"][0]["answer"].is_null());
        }
        for action in [
            Hear {
                id: id.clone(),
                seat: "b".into(),
            },
            Prompt {
                id: id.clone(),
                seat: "b".into(),
            },
            History { id: id.clone() },
            Progress { id: id.clone() },
        ] {
            assert!(
                !apply(&mut db, action)?
                    .to_string()
                    .contains("unfinished marker")
            );
        }
        if blind {
            apply(&mut db, Stop { id: id.clone() })?;
            assert!(
                !apply(&mut db, Show { id })?
                    .to_string()
                    .contains("unfinished marker")
            );
        } else {
            apply(
                &mut db,
                Answer {
                    job: job.clone(),
                    text: "Final answer".into(),
                },
            )?;
            let other = view["jobs"][1]["job"].as_str().unwrap().to_owned();
            let prompt = apply(
                &mut db,
                Prompt {
                    id: id.clone(),
                    seat: "b".into(),
                },
            )?;
            assert!(!prompt.to_string().contains("unfinished marker"));
            apply(&mut db, Start { job: other.clone() })?;
            apply(
                &mut db,
                Answer {
                    job: other.clone(),
                    text: "Which option?".into(),
                },
            )?;
            let round = apply(
                &mut db,
                Round {
                    id: id.clone(),
                    jobs: vec![job.clone(), other],
                },
            )?;
            assert_eq!(round["round"]["waiting"]["kind"], "question");
            assert!(!round.to_string().contains("unfinished marker"));
            apply(
                &mut db,
                Decide {
                    id: id.clone(),
                    decision: "First".into(),
                    evidence: "Tested".into(),
                    record: Default::default(),
                },
            )?;
            let export = apply(&mut db, Export { id })?.to_string();
            assert!(export.contains("Final answer"));
            assert!(!export.contains("unfinished marker"));
        }
        progress::end(&job);
    }
    Ok(())
}

#[test]
fn assignment_progress_uses_the_same_visibility() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("db"))?;
    db.execute_batch(
        r#"INSERT INTO reviews(id,question,revision,phase,remaining,deadline)
        VALUES('r','q','x','open',1,unixepoch()+60);
        INSERT INTO jobs(job,review,seat,state,question) VALUES('j','r','a','done','q');
        INSERT INTO work_orders(ticket,review,state,plan,stamp)
        VALUES('t','r','running','{"choices":{},"delegated":true,"ticket":"t"}','s');
        INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome)
        VALUES('impl-test','t',1,'writer','fixture','','',unixepoch()+60,'running');"#,
    )?;
    progress::partial("impl-test", "item", "unfinished marker", false);
    for phase in ["open", "blind"] {
        db.execute("UPDATE reviews SET phase=?", [phase])?;
        let view = apply(&mut db, Show { id: "r".into() })?;
        let status = work::apply(&db, "r", work::Command::Status, None)?;
        assert_eq!(view["implementation"]["ticket"], "t");
        let seen = &view["implementation"]["progress"];
        assert_eq!(*seen, status["progress"]);
        assert_eq!(seen["steps"], 1);
        assert_eq!(seen.get("last").is_some(), phase == "open");
        assert_eq!(seen.get("partial").is_some(), phase == "open");
    }
    db.execute("UPDATE reviews SET phase='open'", [])?;
    for state in ["draft", "complete"] {
        db.execute("UPDATE work_orders SET state=?", [state])?;
        let view = apply(
            &mut db,
            Round {
                id: "r".into(),
                jobs: vec!["j".into()],
            },
        )?;
        assert_eq!(view["round"]["waiting"]["kind"], "assignment");
        assert_eq!(view["round"]["waiting"]["status"], state);
    }
    progress::end("impl-test");
    Ok(())
}

#[test]
fn only_complete_blind_reviews_wait_for_reveal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("db"))?;
    let view = apply(
        &mut db,
        Topic {
            question: "Which?".into(),
            brief: "proposal".into(),
            root: Some(dir.path().into()),
            budget: 4,
            seconds: 60,
            setup: None,
        },
    )?;
    let id = view["id"].as_str().unwrap().to_owned();
    let waiting = || Waiting {
        id: Some(id.clone()),
        after: 0,
    };
    for turn in view["jobs"].as_array().unwrap() {
        let job = turn["job"].as_str().unwrap().to_owned();
        apply(&mut db, Start { job: job.clone() })?;
        assert_eq!(apply(&mut db, waiting())?["items"], serde_json::json!([]));
        apply(
            &mut db,
            Answer {
                job,
                text: "hidden answer".into(),
            },
        )?;
    }
    db.execute("UPDATE events SET at=unixepoch()-90 WHERE kind='done'", [])?;
    let list = apply(&mut db, waiting())?;
    assert_eq!(list["items"][0]["kind"], "reveal");
    assert_eq!(list["items"][0]["room"], "Which?");
    assert!(list["items"][0]["age"].as_i64().unwrap() >= 90);
    assert!(!list.to_string().contains("hidden answer"));
    apply(&mut db, Reveal { id: id.clone() })?;
    assert_eq!(apply(&mut db, waiting())?["items"], serde_json::json!([]));
    Ok(())
}
