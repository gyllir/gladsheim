//! Continue from a decision: a preview that starts nothing, one linked room per
//! approval, an untouched origin and nothing private or local leaving its place.
use anyhow::Result;
use gladsheim_core::{
    Action::*,
    MaterialChoice, Verdict, apply,
    meeting::{Role, Setup, Source},
    open,
    send::Submission,
    successor::{self, Op, Request, Take},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::Path;

const CHANNEL: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn answer(db: &mut Connection, job: &str, text: &str) -> Result<()> {
    apply(db, Start { job: job.into() })?;
    apply(
        db,
        Answer {
            job: job.into(),
            text: text.into(),
        },
    )?;
    Ok(())
}

/// A decided room with a role, a shared source, a point, a private note and a full record.
fn decided(db: &mut Connection, home: &Path, scope: Option<&str>, via: &str) -> Result<String> {
    let topic = Topic {
        question: "Which queue?".into(),
        brief: "proposal".into(),
        root: Some(home.into()),
        budget: 8,
        seconds: 3600,
        setup: Some(Box::new(Setup {
            a: Some(Role {
                name: "Design".into(),
                brief: "PRIVATE_ROLE".into(),
            }),
            sources: vec![Source {
                label: "notes".into(),
                text: "SHARED_SNAPSHOT".into(),
            }],
            ..Setup::default()
        })),
    };
    let view = match scope {
        Some(scope) => {
            Submission {
                mattermost: Some(scope.into()),
                token: format!("open-{scope}-{via}"),
                message: topic,
                profiles: vec![],
                resume: None,
                label: Default::default(),
            }
            .accept(db)?
            .0
        }
        None => apply(db, topic)?,
    };
    let id = view["id"].as_str().unwrap().to_owned();
    let jobs: Vec<String> = view["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["job"].as_str().unwrap().to_owned())
        .collect();
    answer(db, &jobs[0], "ANSWER_A")?;
    answer(db, &jobs[1], "ANSWER_B")?;
    apply(db, Reveal { id: id.clone() })?;
    let check = apply(
        db,
        Check {
            approve: None,
            again: false,
            id: id.clone(),
            source: jobs[1].clone(),
            seat: "a".into(),
            question: "Evidence?".into(),
            against: None,
            paragraph: None,
            material: Some(MaterialChoice::Argument),
            after: None,
        },
    )?;
    let job = check["jobs"].as_array().unwrap().last().unwrap()["job"]
        .as_str()
        .unwrap()
        .to_owned();
    answer(db, &job, "CHECK_REPLY")?;
    apply(
        db,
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
    apply(
        db,
        PrivateNote {
            id: id.clone(),
            text: "NOTE_SECRET".into(),
        },
    )?;
    apply(
        db,
        Decide {
            id: id.clone(),
            decision: "Keep one queue".into(),
            evidence: "Restart test passed [P1]".into(),
            record: serde_json::from_value(json!({
                "objection":"Mirroring unmeasured","follow_up":"Measure mirroring",
                "source":["docs/runbook.md"],"via":via}))?,
        },
    )?;
    Ok(id)
}

fn request(origin: &str, change: &str) -> Request {
    serde_json::from_value(json!({"origin":origin,"change":change})).unwrap()
}
fn preview(db: &mut Connection, request: &Request) -> Result<Value> {
    successor::apply(
        db,
        Op::Preview {
            request: Box::new(request.clone()),
            ttl: 600,
        },
    )
}
fn confirm(db: &mut Connection, code: &Value, request: &Request) -> Result<Value> {
    successor::apply(
        db,
        Op::Confirm {
            code: code.as_str().unwrap().into(),
            request: Box::new(request.clone()),
        },
    )
}
fn links(db: &mut Connection, id: &str, scope: Option<&str>) -> Result<Value> {
    successor::apply(
        db,
        Op::Links {
            id: id.into(),
            scope: scope.map(String::from),
        },
    )
}
fn count(db: &Connection, table: &str) -> i64 {
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
fn refused(result: Result<Value>, needle: &str) {
    let text = result.unwrap_err().to_string();
    assert!(text.contains(needle), "{text}");
}

#[test]
fn one_approval_opens_one_linked_room_and_leaves_the_decision_alone() -> Result<()> {
    let home = tempfile::tempdir()?;
    let path = home.path().join("test.db");
    let mut db = open(&path)?;
    let origin = decided(&mut db, home.path(), None, "terminal")?;
    let before = apply(&mut db, Show { id: origin.clone() })?;
    let rows =
        |db: &Connection| ["reviews", "jobs", "events", "room_settings"].map(|t| count(db, t));
    let untouched = rows(&db);
    let history = |db: &Connection| -> i64 {
        db.query_row(
            "SELECT count(*) FROM events WHERE review=?",
            [&origin],
            |r| r.get(0),
        )
        .unwrap()
    };
    let recorded = history(&db);

    let mut req = request(&origin, "The broker now mirrors. Still one queue?");
    req.root = Some(home.path().into());
    req.take = Take {
        evidence: true,
        objection: true,
        follow_up: true,
        revision: true,
        points: vec![1],
        sources: vec!["notes".into()],
    };
    let shown = preview(&mut db, &req)?;
    assert_eq!(rows(&db), untouched, "a preview opens and starts nothing");
    let labels: Vec<&str> = shown["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        [
            "Decision",
            "Evidence",
            "Remaining objection",
            "Follow-up",
            "Evidence basis",
            "Points",
            "notes"
        ]
    );
    assert_eq!(shown["destination"], "local");
    assert_eq!(shown["available"]["points"], json!([1]));
    assert!(
        shown["items"][4]["text"]
            .as_str()
            .unwrap()
            .contains("docs/runbook.md")
    );

    // Restart between preview and confirmation.
    drop(db);
    let mut db = open(&path)?;
    let opened = confirm(&mut db, &shown["code"], &req)?;
    assert_eq!(opened["fresh"], true);
    let room = &opened["room"];
    let id = room["id"].as_str().unwrap().to_owned();
    assert_ne!(id, origin);
    assert_eq!(room["purpose"], "chat");
    assert_eq!(room["question"], "The broker now mirrors. Still one queue?");
    assert!(room["mattermost"].is_null() && room["setup"]["a"].is_null());
    assert!(
        room["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|j| j["native"].is_null()
                && matches!(j["state"].as_str(), Some("ready" | "waiting")))
    );
    assert_eq!(
        room["setup"]["prior_context"],
        format!("Successor of decision {origin}")
    );
    assert_eq!(count(&db, "native_runs") + count(&db, "note_grants"), 0);
    let prompt = apply(
        &mut db,
        Prompt {
            id: id.clone(),
            seat: "a".into(),
        },
    )?;
    let text = prompt["prompt"].as_str().unwrap();
    for carried in [
        "Keep one queue",
        "Restart test passed",
        "Mirroring unmeasured",
        "Measure mirroring",
        "docs/runbook.md",
        "Unclear cost",
        "SHARED_SNAPSHOT",
    ] {
        assert!(text.contains(carried), "{carried}");
    }
    for private in ["NOTE_SECRET", "PRIVATE_ROLE", "ANSWER_A", "CHECK_REPLY"] {
        assert!(!text.contains(private), "{private}");
    }
    assert_eq!(apply(&mut db, Show { id: origin.clone() })?, before);
    assert_eq!(history(&db), recorded, "no event on the decision");

    // The same delivery again: the same room, nothing new.
    let opened_rows = rows(&db);
    let again = confirm(&mut db, &shown["code"], &req)?;
    assert_eq!(again["fresh"], false);
    assert_eq!(again["room"]["id"], id);
    assert_eq!(rows(&db), opened_rows);
    let mut other = req.clone();
    other.change = "Something else".into();
    refused(
        confirm(&mut db, &shown["code"], &other),
        "different request",
    );

    // A second successor; both directions survive a restart.
    let plain = request(&origin, "And with two regions?");
    let second = preview(&mut db, &plain)?;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    let second = confirm(&mut db, &second["code"], &plain)?["room"]["id"].clone();
    drop(db);
    let mut db = open(&path)?;
    let from_origin = links(&mut db, &origin, None)?;
    assert!(from_origin["origin"].is_null());
    let ids: Vec<&Value> = from_origin["successors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["id"])
        .collect();
    assert_eq!(ids, [&json!(id), &second]);
    assert_eq!(from_origin["successors"][0]["taken"][5]["label"], "Points");
    let back = links(&mut db, &id, None)?;
    assert_eq!(back["origin"]["id"], origin);
    assert_eq!(back["origin"]["phase"], "decided");
    assert_eq!(back["origin"]["stand"], shown["stand"]);

    // Deleting an unused successor removes its link, not the decision.
    apply(
        &mut db,
        Delete {
            id: second.as_str().unwrap().into(),
        },
    )?;
    assert_eq!(
        links(&mut db, &origin, None)?["successors"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(apply(&mut db, Show { id: origin })?, before);
    Ok(())
}

#[test]
fn wrong_changed_cancelled_or_expired_states_open_nothing() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let origin = decided(&mut db, home.path(), None, "terminal")?;
    let rooms = count(&db, "reviews");
    let req = request(&origin, "Next?");

    refused(
        preview(&mut db, &request("nope", "Next?")),
        "Unknown decision",
    );
    let open_room = apply(
        &mut db,
        Chat {
            advice: false,
            members: vec![],
            setup: None,
            question: "undecided".into(),
            brainstorm: false,
            order: gladsheim_core::Order::RoundRobin,
            root: Some(home.path().into()),
            budget: 4,
            seconds: 3600,
        },
    )?;
    let rooms = rooms + 1;
    refused(
        preview(
            &mut db,
            &request(open_room["id"].as_str().unwrap(), "Next?"),
        ),
        "decided room",
    );
    refused(preview(&mut db, &request(&origin, " ")), "bytes of text");
    let mut missing = req.clone();
    missing.take.points = vec![7];
    assert!(preview(&mut db, &missing).is_err());
    missing.take = Take {
        sources: vec!["absent".into()],
        ..Take::default()
    };
    refused(preview(&mut db, &missing), "no source named absent");
    let mut invalid = req.clone();
    invalid.profiles = vec!["invalid".into()];
    refused(preview(&mut db, &invalid), "Invalid profile");

    // Nothing gets an approval that no room could open with.
    invalid.profiles = vec![];
    invalid.budget = 1;
    refused(preview(&mut db, &invalid), "budget must cover");
    invalid.budget = 8;
    invalid.members = vec!["Ann".into(), "ann".into()];
    refused(preview(&mut db, &invalid), "distinct participant names");

    // Cancel, and a newer preview replacing an older one.
    let cancelled = preview(&mut db, &req)?;
    successor::apply(
        &mut db,
        Op::Withdraw {
            origin: origin.clone(),
            scope: None,
        },
    )?;
    refused(confirm(&mut db, &cancelled["code"], &req), "withdrawn");
    let older = preview(&mut db, &req)?;
    let newer = preview(&mut db, &req)?;
    refused(confirm(&mut db, &older["code"], &req), "withdrawn");

    // The approval covers what was shown, nothing else.
    let mut wider = req.clone();
    wider.take.evidence = true;
    refused(confirm(&mut db, &newer["code"], &wider), "Content changed");
    refused(
        confirm(&mut db, &json!("unknown1"), &req),
        "Unknown approval",
    );
    refused(
        confirm(&mut db, &json!("no code"), &req),
        "Unknown approval",
    );

    // The decision's record changed after the preview.
    db.execute(
        "UPDATE point_decisions SET evidence='Measured since' WHERE review=?",
        [&origin],
    )?;
    refused(confirm(&mut db, &newer["code"], &req), "Content changed");
    let late = preview(&mut db, &req)?;
    db.execute("UPDATE approvals SET expires=unixepoch()-1", [])?;
    refused(confirm(&mut db, &late["code"], &req), "expired");
    assert_eq!(count(&db, "reviews"), rooms);
    assert_eq!(count(&db, "successors"), 0);

    // Claimed, then the opening failed (here: no folder). Neither the deadline
    // nor a cancel is bypassed by repeating that delivery later.
    let mut stuck = req.clone();
    stuck.root = Some(home.path().join("never"));
    std::fs::write(home.path().join("never"), "")?;
    for cancel in [false, true] {
        let shown = preview(&mut db, &stuck)?;
        assert!(confirm(&mut db, &shown["code"], &stuck).is_err());
        assert_eq!(count(&db, "successors"), 1);
        if cancel {
            successor::apply(
                &mut db,
                Op::Withdraw {
                    origin: origin.clone(),
                    scope: None,
                },
            )?;
            assert_eq!(
                count(&db, "successors"),
                0,
                "the claim ends with the cancel"
            );
        } else {
            db.execute("UPDATE successors SET expires=unixepoch()-1", [])?;
        }
        std::fs::remove_file(home.path().join("never"))?;
        std::fs::create_dir(home.path().join("never"))?;
        refused(
            confirm(&mut db, &shown["code"], &stuck),
            if cancel { "already used" } else { "expired" },
        );
        assert_eq!(count(&db, "reviews"), rooms);
        std::fs::remove_dir(home.path().join("never"))?;
        std::fs::write(home.path().join("never"), "")?;
        db.execute("DELETE FROM successors", [])?;
    }

    // A newer preview also replaces an approval whose room failed to open.
    let shown = preview(&mut db, &stuck)?;
    assert!(confirm(&mut db, &shown["code"], &stuck).is_err());
    preview(&mut db, &req)?;
    std::fs::remove_file(home.path().join("never"))?;
    std::fs::create_dir(home.path().join("never"))?;
    refused(confirm(&mut db, &shown["code"], &stuck), "already used");
    assert_eq!(count(&db, "reviews"), rooms);

    // Within the deadline the same delivery continues once; the approval is
    // not spent on nothing.
    let mut stuck = req.clone();
    stuck.root = Some(home.path().join("later"));
    std::fs::write(home.path().join("later"), "")?;
    let shown = preview(&mut db, &stuck)?;
    assert!(confirm(&mut db, &shown["code"], &stuck).is_err());
    assert_eq!(
        (count(&db, "reviews"), count(&db, "successors")),
        (rooms, 1)
    );
    assert!(
        links(&mut db, &origin, None)?["successors"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    std::fs::remove_file(home.path().join("later"))?;
    std::fs::create_dir(home.path().join("later"))?;
    assert_eq!(confirm(&mut db, &shown["code"], &stuck)?["fresh"], true);
    assert_eq!(confirm(&mut db, &shown["code"], &stuck)?["fresh"], false);
    assert_eq!(
        (count(&db, "reviews"), count(&db, "successors")),
        (rooms + 1, 1)
    );

    // A decision from an older home has no record: what exists still travels.
    db.execute(
        "UPDATE attribution SET details=NULL WHERE review=?",
        [&origin],
    )?;
    let mut old = req.clone();
    old.take.objection = true;
    refused(preview(&mut db, &old), "no remaining objection");
    old.take = Take {
        evidence: true,
        ..Take::default()
    };
    let shown = preview(&mut db, &old)?;
    assert_eq!(shown["available"]["follow_up"], false);
    assert_eq!(confirm(&mut db, &shown["code"], &old)?["fresh"], true);
    Ok(())
}

#[test]
fn a_cancel_names_the_room_that_is_already_open() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let origin = decided(&mut db, home.path(), None, "terminal")?;
    let mut req = request(&origin, "Next?");
    req.root = Some(home.path().into());
    let cancel = |db: &mut Connection| -> Result<String> {
        let cancel =
            serde_json::from_value(json!({"Continue":{"id":origin.clone(),"cancel":true}}))?;
        let done = successor::command(db, cancel)?;
        Ok(done["text"].as_str().unwrap().to_owned())
    };
    preview(&mut db, &req)?;
    assert!(cancel(&mut db)?.contains("nothing was started"));
    let shown = preview(&mut db, &req)?;
    let room = confirm(&mut db, &shown["code"], &req)?["room"]["id"].clone();
    let text = cancel(&mut db)?;
    let stop = format!("gladsheim stop {}", room.as_str().unwrap());
    assert!(
        text.starts_with("No open preview") && text.contains(&stop),
        "{text}"
    );
    Ok(())
}

#[test]
fn both_statements_and_every_shared_source_can_be_taken_along() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let origin = decided(&mut db, home.path(), None, "terminal")?;
    let source: String = db.query_row("SELECT job FROM jobs WHERE answer='ANSWER_A'", [], |r| {
        r.get(0)
    })?;
    db.execute(
        "INSERT INTO counter_statements SELECT check_job,?,1,'OTHER_SIDE' FROM points",
        [&source],
    )?;
    let twins: Vec<_> = ["FIRST_TEXT", "SECOND_TEXT"]
        .map(|text| json!({"label":"Decision","text":text}))
        .into();
    db.execute(
        "UPDATE room_settings SET body=json_set(body,'$.sources',json(?))",
        [json!(twins).to_string()],
    )?;
    let mut req = request(&origin, "Next?");
    let offered = preview(&mut db, &req)?["available"]["sources"].clone();
    assert_eq!(offered, json!(["Decision", "Decision (2)"]));
    req.take.points = vec![1];
    // The numbers are those the checker was sent. Without them none are given.
    let excerpt: String = db.query_row("SELECT excerpt FROM points", [], |r| r.get(0))?;
    let mut ask = |first: &str, second: &str| -> Result<String> {
        db.execute(
            "UPDATE jobs SET question=? WHERE job=(SELECT check_job FROM points)",
            [format!(
                "Statement 1: {}\nStatement 2: {}",
                json!(first),
                json!(second)
            )],
        )?;
        Ok(successor::describe(&preview(&mut db, &req)?))
    };
    assert!(ask("OTHER_SIDE", &excerpt)?.contains("Statement 1: OTHER_SIDE"));
    assert!(ask("neither", "nor")?.contains("Opposing statement: OTHER_SIDE"));
    ask(&excerpt, "OTHER_SIDE")?;
    req.take.sources = vec!["Decision (2)".into(), "Decision".into()];
    for (seconds, limit) in [(900, "15 min"), (5400, "90 min"), (7200, "2 h")] {
        req.seconds = seconds;
        let shown = preview(&mut db, &req)?;
        let text = successor::describe(&shown);
        assert!(text.contains(&format!("within {limit}.")), "{text}");
        assert!(text.contains("Statement 2: OTHER_SIDE"), "{text}");
        let items: Vec<_> = shown["items"].as_array().unwrap()[2..]
            .iter()
            .map(|i| (i["label"].as_str().unwrap(), i["text"].as_str().unwrap()))
            .collect();
        assert_eq!(
            items,
            [
                ("Decision (2)", "SECOND_TEXT"),
                ("Decision (3)", "FIRST_TEXT")
            ]
        );
    }
    // A credential in a label stays out of the preview. The shown name selects it.
    db.execute(
        "UPDATE room_settings SET body=json_set(body,'$.sources[1].label','https://ana:Secret42@example.org/report')",
        [],
    )?;
    let shown = preview(&mut db, &request(&origin, "Next?"))?;
    assert!(!shown.to_string().contains("Secret42"));
    req.take.sources = vec![shown["available"]["sources"][1].as_str().unwrap().into()];
    let shown = preview(&mut db, &req)?;
    assert!(!shown.to_string().contains("Secret42"));
    assert_eq!(shown["items"][2]["text"], "SECOND_TEXT");
    // Labels that differ only in the credential stay apart, and a long one
    // is masked before it gets shorter for its number.
    let long = format!("{} https://ana:Secret42@a.b", "x".repeat(167));
    for labels in [
        ["https://ana:Secret42@a.b", "https://ana:Secret43@a.b"],
        [long.as_str(); 2],
    ] {
        for (i, label) in labels.iter().enumerate() {
            db.execute(
                "UPDATE room_settings SET body=json_set(body,'$.sources['||?||'].label',?)",
                (i as i64, label),
            )?;
        }
        let offered = preview(&mut db, &request(&origin, "Next?"))?["available"]["sources"].take();
        assert!(!offered.to_string().contains("Secret4"), "{offered}");
        req.take.sources = serde_json::from_value(offered)?;
        let shown = preview(&mut db, &req)?;
        assert!(!shown.to_string().contains("Secret4"));
        assert_eq!(shown["items"][2]["text"], "FIRST_TEXT");
        assert_eq!(shown["items"][3]["text"], "SECOND_TEXT");
    }
    db.execute(
        "UPDATE room_settings SET body=json_set(body,'$.sources[0].label','Decision','$.sources[1].label','Decision')",
        [],
    )?;
    // The longest label still has room for its number.
    db.execute(
        "UPDATE room_settings SET body=replace(body,'\"Decision\"',?)",
        [json!("ä".repeat(96)).to_string()],
    )?;
    let offered = preview(&mut db, &request(&origin, "Next?"))?["available"]["sources"].clone();
    req.take.sources = serde_json::from_value(offered)?;
    preview(&mut db, &req)?;
    Ok(())
}

#[test]
fn a_channel_continues_only_its_own_decisions_and_sees_only_its_own_rooms() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let local = decided(&mut db, home.path(), None, "terminal")?;
    let typed = decided(&mut db, home.path(), Some(CHANNEL), "terminal")?;
    let posted = decided(&mut db, home.path(), Some(CHANNEL), "mattermost")?;
    let rooms = count(&db, "reviews");
    let within = |origin: &str, scope: &str| {
        let mut r = request(origin, "Next?");
        r.scope = Some(scope.into());
        r.root = Some(home.path().into());
        r
    };

    // Refusals carry no content of the decision.
    for (origin, scope) in [(&local, CHANNEL), (&posted, OTHER)] {
        let text = preview(&mut db, &within(origin, scope))
            .unwrap_err()
            .to_string();
        assert!(
            text.contains("Nothing was shared") && !text.contains("queue"),
            "{text}"
        );
    }
    refused(
        preview(&mut db, &within(&typed, CHANNEL)),
        "recorded locally",
    );
    let mut point = within(&posted, CHANNEL);
    point.take.points = vec![1];
    refused(preview(&mut db, &point), "recorded locally");
    // The evidence basis names local commits, files and point material.
    let mut basis = within(&posted, CHANNEL);
    basis.take.revision = true;
    refused(preview(&mut db, &basis), "recorded locally");
    assert_eq!(count(&db, "approvals"), 0);

    // Unreleased, the channel preview offers no label, point or commit of the origin.
    let guarded = preview(&mut db, &within(&posted, CHANNEL))?;
    assert_eq!(guarded["available"]["sources"], json!([]));
    assert_eq!(guarded["available"]["points"], json!([]));
    assert_eq!(guarded["available"]["revision"], false);
    assert_eq!(guarded["available"]["objection"], true);
    let revision = apply(&mut db, Show { id: posted.clone() })?["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut seen = guarded.clone();
    seen["origin"] = Value::Null;
    let seen = seen.to_string();
    for local in [
        "\"notes\"",
        "runbook",
        "SHARED_SNAPSHOT",
        "P1",
        revision.as_str(),
    ] {
        assert!(!seen.contains(local), "{local} in {seen}");
    }
    let mut offer = within(&posted, CHANNEL);
    offer.release_local = true;
    let offer = preview(&mut db, &offer)?;
    assert_eq!(offer["available"]["sources"], json!(["notes"]));
    assert_eq!(offer["available"]["points"], json!([1]));
    assert_eq!(offer["available"]["revision"], true);
    successor::apply(
        &mut db,
        Op::Withdraw {
            origin: posted.clone(),
            scope: Some(CHANNEL.into()),
        },
    )?;

    // Released by the owner, or recorded in the channel to begin with.
    let mut released = within(&typed, CHANNEL);
    released.release_local = true;
    let shown = preview(&mut db, &released)?;
    let mut silent = released.clone();
    silent.release_local = false;
    assert!(confirm(&mut db, &shown["code"], &silent).is_err());
    assert_eq!(count(&db, "reviews"), rooms);
    let room = confirm(&mut db, &shown["code"], &released)?;
    assert_eq!(room["room"]["mattermost"], CHANNEL);
    let req = within(&posted, CHANNEL);
    let shown = preview(&mut db, &req)?;
    assert_eq!(shown["destination"], "channel");
    let in_channel = confirm(&mut db, &shown["code"], &req)?;
    assert_eq!(in_channel["room"]["mattermost"], CHANNEL);
    assert_eq!(confirm(&mut db, &shown["code"], &req)?["fresh"], false);
    // An approval from the terminal does not open a room in the channel.
    let mut at_desk = req.clone();
    at_desk.scope = None;
    let shown = preview(&mut db, &at_desk)?;
    refused(
        confirm(&mut db, &shown["code"], &req),
        "another conversation",
    );
    let private = confirm(&mut db, &shown["code"], &at_desk)?;
    assert!(private["room"]["mattermost"].is_null());

    // The channel finds its own rooms in both directions; local ones are only counted.
    let seen = links(&mut db, &posted, Some(CHANNEL))?;
    assert_eq!(seen["elsewhere"], 1);
    assert_eq!(seen["successors"].as_array().unwrap().len(), 1);
    assert_eq!(seen["successors"][0]["id"], in_channel["room"]["id"]);
    assert_eq!(
        links(
            &mut db,
            in_channel["room"]["id"].as_str().unwrap(),
            Some(CHANNEL)
        )?["origin"]["id"],
        posted
    );
    assert_eq!(
        links(&mut db, &posted, None)?["successors"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    refused(links(&mut db, &local, Some(CHANNEL)), "belongs elsewhere");
    refused(links(&mut db, &posted, Some(OTHER)), "belongs elsewhere");
    Ok(())
}

#[test]
fn two_deliveries_at_once_open_one_room_and_both_see_it() -> Result<()> {
    let home = tempfile::tempdir()?;
    let path = home.path().join("test.db");
    let mut db = open(&path)?;
    let origin = decided(&mut db, home.path(), None, "terminal")?;
    let rooms = count(&db, "reviews");
    for round in 0..4 {
        let mut req = request(&origin, &format!("Next {round}?"));
        req.root = Some(home.path().into());
        let code = preview(&mut db, &req)?["code"].clone();
        let gate = std::sync::Barrier::new(2);
        let deliver = || {
            let mut db = open(&path).unwrap();
            gate.wait();
            confirm(&mut db, &code, &req).map_err(|e| e.to_string())
        };
        let (first, second) = std::thread::scope(|s| {
            let other = s.spawn(deliver);
            (deliver(), other.join().unwrap())
        });
        let (first, second) = (first.unwrap(), second.unwrap());
        assert_eq!(first["room"]["id"], second["room"]["id"]);
        assert_ne!(
            first["fresh"], second["fresh"],
            "exactly one may start clients"
        );
        assert_eq!(count(&db, "reviews"), rooms + round + 1);
    }
    assert_eq!(
        links(&mut db, &origin, None)?["successors"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    Ok(())
}
