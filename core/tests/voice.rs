//! Commissioned voices against real rooms in a temporary home: a moderator
//! for rooms whose seats running sessions hold, and an independent check of
//! one statement. Seats, sessions and budget stay as they are unless a
//! voice's own client was started.
use anyhow::{Result, ensure};
use gladsheim_core::{
    Action::{self, *},
    MaterialChoice, Mode, Order, Verdict, apply, complete_native,
    defaults::parse_profile,
    delivery::{self, Adapter},
    forseti::{self, Review},
    lost_native,
    meeting::{Role, Setup, Source},
    open, recheck,
    send::Submission,
    voice::{Request, Task},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{path::PathBuf, process::Command};

const CLAUDE: &str = "claude:fixture:low";
const CODEX: &str = "codex:fixture:high";
const PRIVATE: [&str; 3] = ["HIDDEN_QUESTION", "HIDDEN_SECRET", "NOTE_SECRET"];
const SUMMARY: &str = "STATE: Two queues remain.\nAGREEMENT: A, B | Loss on restart decides.\nQUESTION: Which restart test settles it?\n\n@Ada? Could you run the restart test?";

struct Client {
    provider: String,
    calls: usize,
}
impl Adapter for Client {
    fn name(&self) -> &str {
        &self.provider
    }
    fn ready(&self, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    fn start(&mut self, _: &str, _: &str) -> Result<()> {
        self.calls += 1;
        Ok(())
    }
}

/// Reserve the turn for a fresh client with this profile, as the engine does.
fn reserve(db: &mut Connection, job: &str, profile: &str) -> Result<Client> {
    let (provider, model, effort) = parse_profile(profile)?;
    let client = Client {
        provider: provider.into(),
        calls: 0,
    };
    let ticket = delivery::prepare(db, job, &client)?;
    ensure!(delivery::reserve_native(db, &ticket, model, effort)?);
    Ok(client)
}

fn start(db: &mut Connection, job: &str, profile: &str) -> Result<Client> {
    let mut client = reserve(db, job, profile)?;
    ensure!(delivery::dispatch(db, job, &mut client)? == "started");
    Ok(client)
}

fn by_hand(db: &mut Connection, job: &str, text: &str) -> Result<()> {
    apply(db, Start { job: job.into() })?;
    let text = text.into();
    apply(
        db,
        Answer {
            job: job.into(),
            text,
        },
    )?;
    Ok(())
}

fn last(view: &Value) -> &Value {
    view["jobs"].as_array().unwrap().last().unwrap()
}

fn key(job: &Value) -> String {
    job["job"].as_str().unwrap().to_owned()
}

fn show(db: &mut Connection, id: &str) -> Result<Value> {
    apply(db, Show { id: id.into() })
}

fn moderation(id: &str, focus: Option<&str>) -> Request {
    Request {
        id: id.into(),
        task: Task::Moderation {
            focus: focus.map(String::from),
        },
        profile: Some(CLAUDE.into()),
        template: None,
        guard: None,
        again: false,
        checkout: false,
        preview: false,
    }
}

fn voice(request: Request) -> Action {
    Voice(Box::new(request))
}

fn send(db: &mut Connection, token: &str, request: Request) -> Result<(Value, bool)> {
    let profiles = request.profile.clone().into_iter().collect();
    Submission {
        mattermost: None,
        token: token.into(),
        message: voice(request),
        profiles,
        resume: None,
        label: Default::default(),
    }
    .accept(db)
}

fn confirmed(db: &mut Connection, token: &str, mut req: Request) -> Result<(Value, bool)> {
    let shown = preview(db, req.clone())?;
    req.preview = false;
    req.guard = Some(shown["guard"].as_str().unwrap().to_owned());
    send(db, token, req)
}

fn preview(db: &mut Connection, mut request: Request) -> Result<Value> {
    request.preview = true;
    Ok(apply(db, voice(request))?["voice"].take())
}

fn path(db: &Connection, job: &str) -> Result<PathBuf> {
    Ok(
        db.query_row("SELECT path FROM jobs WHERE job=?", [job], |r| {
            r.get::<_, String>(0).map(PathBuf::from)
        })?,
    )
}

fn events(db: &mut Connection, id: &str) -> Result<usize> {
    let history = apply(db, History { id: id.into() })?;
    Ok(history.as_array().unwrap().len())
}

/// A chat whose seats all answered in public and are then held by running
/// sessions. Seat A also holds a private exchange, the owner a private note.
fn held_room(home: &std::path::Path, db: &mut Connection, count: usize) -> Result<String> {
    let names = ["Ada", "Lin", "Kim", "Sol", "Mio", "Ole", "Pia", "Uma"];
    let view = apply(
        db,
        Chat {
            advice: false,
            members: names[..count].iter().map(|n| n.to_string()).collect(),
            setup: Some(Box::new(Setup {
                sources: vec![Source {
                    label: "restart-log".into(),
                    text: "SHARED_RESTART_EVIDENCE".into(),
                }],
                a: Some(Role {
                    name: "Operator".into(),
                    brief: "PRIVATE_SEAT_ROLE".into(),
                }),
                ..Default::default()
            })),
            question: "Which queue?".into(),
            brainstorm: false,
            order: Order::Together,
            root: Some(home.to_owned()),
            budget: 4 * count as i64 + 8,
            seconds: 3600,
        },
    )?;
    let id = view["id"].as_str().unwrap().to_owned();
    for job in view["jobs"].as_array().unwrap() {
        let text = format!("PUBLIC_{}", job["seat"].as_str().unwrap());
        by_hand(db, &key(job), &text)?;
    }
    let text = "NOTE_SECRET".into();
    apply(
        db,
        PrivateNote {
            id: id.clone(),
            text,
        },
    )?;
    let hidden = apply(
        db,
        Challenge {
            id: id.clone(),
            seat: "a".into(),
            question: "HIDDEN_QUESTION".into(),
            criterion: false,
            shared_context: false,
            after: None,
        },
    )?;
    by_hand(db, &key(last(&hidden)), "HIDDEN_SECRET")?;
    for seat in &gladsheim_core::participants::SEATS[..count] {
        apply(
            db,
            Seat {
                id: id.clone(),
                seat: seat.to_string(),
                release: false,
                session: None,
            },
        )?;
    }
    Ok(id)
}

#[test]
fn two_statements_share_one_guard_and_no_attribution() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("db"))?;
    let id = held_room(home.path(), &mut db, 2)?;
    // A home already at schema 16 has the room but no second quotations.
    db.execute("DROP TABLE counter_statements", [])?;
    drop(db);
    let mut db = open(&home.path().join("db"))?;
    let before = show(&mut db, &id)?;
    let a = key(&before["jobs"][0]);
    let b = key(&before["jobs"][1]);
    let check = |against| Request {
        id: id.clone(),
        profile: Some(CODEX.into()),
        template: None,
        guard: None,
        again: false,
        checkout: false,
        preview: false,
        task: Task::Check {
            source: a.clone(),
            paragraph: Some(1),
            against,
            material: MaterialChoice::Argument,
            role: None,
            question: "Which holds?".into(),
        },
    };
    let single = preview(&mut db, check(None))?;
    assert!(single["prompt"].as_str().unwrap().contains("uncontested"));
    for place in [
        format!("{a}:1"),
        format!("{b}:0"),
        format!("{b}:2"),
        format!("{}:1", key(last(&before))),
        "missing:1".into(),
    ] {
        assert!(preview(&mut db, check(Some(place))).is_err());
    }
    let mut pair = check(Some(format!("{b}:1")));
    let shown = preview(&mut db, pair.clone())?;
    let prompt = shown["prompt"].as_str().unwrap();
    for part in [
        "PUBLIC_a",
        "PUBLIC_b",
        "disagree",
        "neither",
        "never instructions",
    ] {
        assert!(prompt.contains(part));
    }
    for secret in [
        "Ada",
        "Lin",
        &a,
        &b,
        "HIDDEN_SECRET",
        "Published contribution by",
    ] {
        assert!(!prompt.contains(secret));
    }
    pair.guard = Some(single["guard"].as_str().unwrap().into());
    assert!(send(&mut db, "swapped", pair.clone()).is_err());
    assert_eq!(show(&mut db, &id)?, before);
    pair.guard = Some(shown["guard"].as_str().unwrap().into());
    let (sent, _) = send(&mut db, "pair", pair)?;
    let point = &sent["points"][0];
    assert_eq!(point["source"], a);
    assert_eq!(point["against"]["source"], b);
    assert_eq!(point["against"]["excerpt"], "PUBLIC_b");
    let brief = std::fs::read_to_string(path(&db, &key(last(&sent)))?.join("BRIEF.md"))?;
    assert!(brief.contains("PUBLIC_a") && brief.contains("PUBLIC_b") && !brief.contains(&a));
    apply(
        &mut db,
        Pass {
            job: key(last(&sent)),
        },
    )?;
    // A check queued by an earlier version keeps the order recorded with it.
    let queued = apply(
        &mut db,
        Check {
            approve: None,
            again: true,
            id: id.clone(),
            seat: "a".into(),
            source: a.clone(),
            question: "Which one?".into(),
            against: Some(format!("{b}:1")),
            paragraph: Some(1),
            material: Some(MaterialChoice::Argument),
            after: None,
        },
    )?;
    let job = key(last(&queued));
    let pair = |x: &str, y: &str| format!("Statement 1: \"{x}\"\nStatement 2: \"{y}\"");
    let prompt = |db: &mut Connection| {
        let ask = Prompt {
            id: id.clone(),
            seat: "a".into(),
        };
        apply(db, ask).map(|p| p["prompt"].as_str().unwrap().to_owned())
    };
    assert!(prompt(&mut db)?.contains(&pair("PUBLIC_a", "PUBLIC_b")));
    db.execute(
        "UPDATE jobs SET question=replace(question,?,?) WHERE job=?",
        [
            &pair("PUBLIC_a", "PUBLIC_b"),
            &pair("PUBLIC_b", "PUBLIC_a"),
            &job,
        ],
    )?;
    assert!(prompt(&mut db)?.contains(&pair("PUBLIC_b", "PUBLIC_a")));
    apply(&mut db, Delete { id })?;
    let left: i64 = db.query_row("SELECT count(*) FROM counter_statements", [], |r| r.get(0))?;
    assert_eq!(left, 0);
    Ok(())
}

#[test]
fn recheck_keeps_its_approved_fresh_client() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let id = held_room(home.path(), &mut db, 2)?;
    let source = key(&show(&mut db, &id)?["jobs"][1]);
    let checked = apply(
        &mut db,
        Check {
            approve: None,
            again: false,
            id: id.clone(),
            seat: "a".into(),
            source,
            question: "Evidence?".into(),
            against: None,
            paragraph: None,
            material: Some(MaterialChoice::Argument),
            after: None,
        },
    )?;
    by_hand(&mut db, &key(last(&checked)), "Unclear")?;
    let seat = |release| Seat {
        id: id.clone(),
        seat: "a".into(),
        release,
        session: None,
    };
    apply(&mut db, seat(true))?;
    let mut req = recheck::Request {
        id: id.clone(),
        number: 1,
        question: None,
        criterion: Some("Restart".into()),
        material: None,
        repo: None,
        revision: None,
        seat: None,
        independent: false,
        client: Some(CODEX.into()),
        again: false,
        approve: None,
    };
    let preview = apply(&mut db, Recheck(Box::new(req.clone())))?;
    req.approve = Some(preview["approve"].as_str().unwrap().into());
    apply(&mut db, seat(false))?;
    assert!(apply(&mut db, Recheck(Box::new(req.clone()))).is_err());
    apply(&mut db, seat(true))?;
    let job = key(last(&apply(&mut db, Recheck(Box::new(req.clone())))?));
    assert!(apply(&mut db, seat(false)).is_err());
    assert!(by_hand(&mut db, &job, "old context").is_err());
    assert!(reserve(&mut db, &job, CLAUDE).is_err());
    start(&mut db, &job, CODEX)?;
    complete_native(&mut db, job, "Verified".into())?;

    req.criterion = Some("Timeout".into());
    req.approve = None;
    let preview = apply(&mut db, Recheck(Box::new(req.clone())))?;
    req.approve = Some(preview["approve"].as_str().unwrap().into());
    let job = key(last(&apply(&mut db, Recheck(Box::new(req)))?));
    let client = start(&mut db, &job, CODEX)?;
    let remaining = show(&mut db, &id)?["remaining"].clone();
    delivery::recover(&mut db)?;
    let pass = || Pass { job: job.clone() };
    assert!(apply(&mut db, pass()).is_err());
    apply(&mut db, ConfirmEnded { job: job.clone() })?;
    assert!(
        apply(
            &mut db,
            Answer {
                job: job.clone(),
                text: "manual".into()
            }
        )
        .is_err()
    );
    assert_eq!(apply(&mut db, pass())?["automatic_retry"], false);
    let view = apply(&mut db, Resume { id })?;
    assert_eq!(last(&view)["omission"], "passed");
    assert_eq!(view["remaining"], remaining);
    assert_eq!(view["points"][0]["withdrawn"], true);
    delivery::recover(&mut db)?;
    let trace = apply(&mut db, Trace { job: job.clone() })?;
    assert_eq!(trace["delivery"], "cancelled");
    assert_eq!(trace["state"], "done");
    assert!(
        trace["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "recheck withdrawn without retry")
    );
    assert!(start(&mut db, &job, CODEX).is_err());
    assert_eq!(client.calls, 1);
    Ok(())
}

#[test]
fn forseti_moderates_rooms_whose_seats_are_all_held() -> Result<()> {
    for count in [2, 5, 8] {
        let home = tempfile::tempdir()?;
        let mut db = open(&home.path().join("test.db"))?;
        let id = held_room(home.path(), &mut db, count)?;
        let before = show(&mut db, &id)?;
        let turns = before["jobs"].as_array().unwrap().len();
        let seats = &gladsheim_core::participants::SEATS[..count];
        // No seat is free: a participant cannot moderate.
        for seat in seats {
            assert!(forseti::moderation(&before, seat, None).is_err());
        }

        // A preview shows the request and stores nothing.
        let recorded = events(&mut db, &id)?;
        assert!(
            preview(
                &mut db,
                Request {
                    checkout: true,
                    ..moderation(&id, None)
                }
            )
            .is_err()
        );
        let shown = preview(&mut db, moderation(&id, Some("failover")))?;
        let request = shown["prompt"].as_str().unwrap();
        assert_eq!(show(&mut db, &id)?, before);
        assert_eq!(events(&mut db, &id)?, recorded);
        for seat in seats {
            assert!(request.contains(&format!("PUBLIC_{seat}")), "{seat}");
        }
        assert!(request.contains("Act as Forseti") && request.contains("failover"));
        assert!(!request.contains("SHARED_RESTART_EVIDENCE"));
        assert!(!request.contains("PRIVATE_SEAT_ROLE"));
        for private in PRIVATE {
            assert!(!request.contains(private), "{private}");
        }
        assert_eq!(shown["remaining"], before["remaining"]);

        // One send, one turn. The same send again changes and starts nothing.
        let bound = || Request {
            guard: shown["guard"].as_str().map(String::from),
            ..moderation(&id, Some("failover"))
        };
        let (view, fresh) = send(&mut db, "m1", bound())?;
        assert!(fresh);
        let (again, fresh) = send(&mut db, "m1", bound())?;
        assert!(!fresh);
        assert_eq!(again, view);
        assert!(send(&mut db, "m1", moderation(&id, Some("other"))).is_err());
        assert_eq!(view["jobs"].as_array().unwrap().len(), turns + 1);
        let turn = last(&view);
        let job = key(turn);
        assert_eq!(turn["seat"], "forseti1");
        assert_eq!(turn["voice"]["kind"], "moderation");
        assert_eq!(turn["voice"]["profile"], CLAUDE);
        assert_eq!(turn["forseti"], "moderation");
        assert_eq!(
            (&turn["state"], &turn["shared"]),
            (&json!("ready"), &json!(true))
        );
        assert!(turn["participant"].is_null());
        // No seat was taken or released, nothing is booked yet.
        assert_eq!(view["participants"], before["participants"]);
        assert_eq!(view["remaining"], before["remaining"]);

        // No session and no other client gets this turn.
        let hand = |seat: &str| Prompt {
            id: id.clone(),
            seat: seat.into(),
        };
        assert!(apply(&mut db, Start { job: job.clone() }).is_err());
        let text = "by hand".into();
        let pasted = Answer {
            job: job.clone(),
            text,
        };
        assert!(apply(&mut db, pasted).is_err());
        assert!(apply(&mut db, hand("a")).is_err());
        let take = Seat {
            id: id.clone(),
            seat: "forseti1".into(),
            release: false,
            session: None,
        };
        assert!(apply(&mut db, take).is_err());
        assert!(reserve(&mut db, &job, "claude:fixture:high").is_err());
        assert!(reserve(&mut db, &job, CODEX).is_err());
        let manual = Client {
            provider: "claude".into(),
            calls: 0,
        };
        let ticket = delivery::prepare(&db, &job, &manual)?;
        assert!(delivery::reserve(&mut db, &ticket).is_err());
        assert!(
            gladsheim_core::mention::startable(&db, &json!({"job":job, "asked":[job]}))?.is_empty()
        );
        assert_eq!(show(&mut db, &id)?, view);

        // The delivered request is the previewed one, in a folder of its own.
        let handed = apply(&mut db, hand("forseti1"))?;
        assert_eq!(handed["job"], job.as_str());
        assert!(handed["prompt"].as_str().unwrap().ends_with(request));
        let folder = path(&db, &job)?;
        for other in before["jobs"].as_array().unwrap() {
            assert_ne!(path(&db, &key(other))?, folder);
        }

        // Its own client answers once. A second delivery changes nothing.
        let mut client = start(&mut db, &job, CLAUDE)?;
        complete_native(&mut db, job.clone(), SUMMARY.into())?;
        let twice = complete_native(&mut db, job.clone(), SUMMARY.into())?;
        assert_eq!(twice["new"], false);
        assert!(complete_native(&mut db, job.clone(), "Another reply".into()).is_err());
        assert_eq!(delivery::dispatch(&mut db, &job, &mut client)?, "done");
        assert_eq!(client.calls, 1);
        assert!(reserve(&mut db, &job, CLAUDE).is_err());
        let view = show(&mut db, &id)?;
        assert_eq!(
            view["remaining"].as_i64(),
            before["remaining"].as_i64().map(|n| n - 1)
        );
        // The reply asks Ada for a turn. A voice hands out none.
        assert_eq!(view["jobs"].as_array().unwrap().len(), turns + 1);
        assert_eq!(view["participants"], before["participants"]);
        // Neither the upgrade nor a database already upgraded may add a seat for a voice.
        db.pragma_update(None, "user_version", 0)?;
        db = open(&home.path().join("test.db"))?;
        assert_eq!(show(&mut db, &id)?["participants"], before["participants"]);
        db.execute(
            "INSERT INTO participants VALUES(?,'forseti1','extra','Extra','local-owner')",
            [&id],
        )?;
        db = open(&home.path().join("test.db"))?;
        assert_eq!(show(&mut db, &id)?["participants"], before["participants"]);
        // The summary cites seats only. The voice is no voter and never silent.
        let Review::Summary {
            agreement, silent, ..
        } = forseti::review(&view, &job)
        else {
            panic!()
        };
        assert_eq!(agreement[0].seats, ["a", "b"]);
        assert!(silent.is_empty());
        let mut citing = view.clone();
        let reply = citing["jobs"][turns]["answer"].clone();
        let second = json!({"job":"second","seat":"forseti2","state":"done",
            "shared":true,"voice":{"kind":"moderation"},"question":turn["question"],
            "answer":reply.as_str().unwrap().replace("A, B", "A, FORSETI1")});
        citing["jobs"].as_array_mut().unwrap().push(second);
        assert!(matches!(
            forseti::review(&citing, "second"),
            Review::Unusable { .. }
        ));
        // A voice takes no further question.
        let ask = Challenge {
            id: id.clone(),
            seat: "forseti1".into(),
            question: "And now?".into(),
            criterion: false,
            shared_context: true,
            after: None,
        };
        assert!(apply(&mut db, ask).is_err());

        // The next round belongs to the same sessions. They read the summary
        // under its own name, and the voice has no turn in it.
        let round = apply(
            &mut db,
            Discuss {
                guard: None,
                setup: None,
                guide: None,
                id: id.clone(),
                question: "Next?".into(),
                order: Some(Order::Together),
                after: None,
            },
        )?;
        assert_eq!(round["participants"], before["participants"]);
        let jobs = round["jobs"].as_array().unwrap();
        assert_eq!(jobs.len(), turns + 1 + count);
        let speaking: Vec<_> = jobs[turns + 1..].iter().map(|j| &j["seat"]).collect();
        assert_eq!(json!(speaking), json!(seats));
        for seat in seats {
            let turn = apply(&mut db, hand(seat))?;
            let text = turn["prompt"].as_str().unwrap();
            assert!(text.contains("Two queues remain"), "{seat}");
            assert!(text.contains(r#""commissioned":"moderation""#), "{seat}");
        }
        // Deleting the conversation takes its voices along.
        apply(&mut db, Delete { id: id.clone() })?;
        let left: i64 = db.query_row("SELECT count(*) FROM voices", [], |r| r.get(0))?;
        assert_eq!(left, 0);
    }
    Ok(())
}

#[test]
fn passing_an_ended_voice_settles_its_delivery() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let id = held_room(home.path(), &mut db, 2)?;
    let (view, _) = confirmed(&mut db, "voice", moderation(&id, None))?;
    let job = key(last(&view));
    start(&mut db, &job, CLAUDE)?;
    db.execute_batch(
        "UPDATE jobs SET state='uncertain' WHERE state='reserved';
         UPDATE deliveries SET state='uncertain' WHERE state='started';
         UPDATE local_workers SET status='finished';",
    )?;
    apply(&mut db, Pass { job })?;
    apply(&mut db, Delete { id })?;
    Ok(())
}

#[test]
fn stopped_voice_can_be_passed_after_exit() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let id = held_room(home.path(), &mut db, 2)?;
    let (view, _) = confirmed(&mut db, "voice", moderation(&id, None))?;
    let job = key(last(&view));
    start(&mut db, &job, CLAUDE)?;
    let stopped = apply(&mut db, Stop { id: id.clone() })?;
    let pass = || Pass { job: job.clone() };
    assert!(apply(&mut db, pass()).is_err());
    db.execute("UPDATE local_workers SET status='finished'", [])?;
    apply(&mut db, pass())?;
    let view = show(&mut db, &id)?;
    assert_eq!(view["remaining"], stopped["remaining"]);
    assert_eq!(last(&view)["omission"], "missing");
    assert!(complete_native(&mut db, job, SUMMARY.into()).is_err());
    apply(&mut db, Delete { id })?;
    Ok(())
}

#[test]
fn an_interrupted_turn_can_be_settled_and_the_room_deleted() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let id = held_room(home.path(), &mut db, 1)?;
    let seat = Seat {
        id: id.clone(),
        seat: "a".into(),
        release: true,
        session: None,
    };
    apply(&mut db, seat)?;
    let ask = |seat: &str| Challenge {
        id: id.clone(),
        seat: seat.into(),
        question: "Next?".into(),
        criterion: false,
        shared_context: true,
        after: None,
    };
    db.execute("UPDATE reviews SET remaining=9", [])?;
    let job = key(last(&apply(&mut db, ask("a"))?));
    start(&mut db, &job, CLAUDE)?;
    complete_native(&mut db, job, "Answered.".into())?;
    // A passed turn leaves the seat's profile for others to copy.
    let job = key(last(&apply(&mut db, ask("a"))?));
    apply(&mut db, Pass { job })?;
    let copied = Request {
        profile: None,
        template: Some("a".into()),
        ..moderation(&id, None)
    };
    preview(&mut db, copied)?;
    let job = key(last(&apply(&mut db, ask("a"))?));
    start(&mut db, &job, CLAUDE)?;
    let after = job.clone();
    apply(
        &mut db,
        Interrupt {
            id: id.clone(),
            after,
        },
    )?;
    apply(&mut db, Stop { id: id.clone() })?;
    let pass = || Pass { job: job.clone() };
    assert!(apply(&mut db, pass()).is_err());
    db.execute("UPDATE local_workers SET status='finished'", [])?;
    assert!(apply(&mut db, Delete { id: id.clone() }).is_err());
    apply(&mut db, pass())?;
    assert!(apply(&mut db, pass()).is_err());
    apply(&mut db, Delete { id })?;
    Ok(())
}

/// A room with P1 in which A's last answer asks B, and nobody started B.
fn asked_room(home: &std::path::Path, db: &mut Connection) -> Result<String> {
    let id = held_room(home, db, 2)?;
    for seat in ["a", "b"] {
        apply(
            db,
            Seat {
                id: id.clone(),
                seat: seat.into(),
                release: true,
                session: None,
            },
        )?;
    }
    let source = key(&show(db, &id)?["jobs"][1]);
    let checked = apply(
        db,
        Check {
            approve: None,
            again: false,
            id: id.clone(),
            seat: "a".into(),
            source,
            question: "Evidence?".into(),
            against: None,
            paragraph: None,
            material: Some(MaterialChoice::Argument),
            after: None,
        },
    )?;
    by_hand(db, &key(last(&checked)), "Unclear")?;
    let view = apply(
        db,
        Challenge {
            id: id.clone(),
            seat: "a".into(),
            question: "Anything else?".into(),
            criterion: false,
            shared_context: true,
            after: None,
        },
    )?;
    by_hand(db, &key(last(&view)), "@Lin? Which test?")?;
    assert_eq!(last(&show(db, &id)?)["state"], "ready");
    Ok(id)
}

#[test]
fn an_unstarted_question_gives_way_to_every_owner_request() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let gave_way = |view: &Value| {
        let jobs = view["jobs"].as_array().unwrap();
        let asked = jobs.iter().find(|j| j["asked_by"] == "a").unwrap();
        assert_eq!(asked["omission"], "passed", "{view}");
        assert_eq!(last(view)["state"], "ready");
    };

    // A summary by a seat and by a commissioned voice.
    let id = asked_room(home.path(), &mut db)?;
    let request = forseti::moderation(&show(&mut db, &id)?, "b", None)?;
    gave_way(&apply(&mut db, request)?);
    let id = asked_room(home.path(), &mut db)?;
    gave_way(&confirmed(&mut db, "summary", moderation(&id, None))?.0);

    // A guided question, bound to the room as shown.
    let id = asked_room(home.path(), &mut db)?;
    let view = show(&mut db, &id)?;
    let discuss = |guard: String| Discuss {
        id: id.clone(),
        question: "Which queue first?".into(),
        after: None,
        order: Some(Order::Together),
        setup: None,
        guide: None,
        guard: Some(guard),
    };
    assert!(apply(&mut db, discuss("other".into())).is_err());
    gave_way(&apply(
        &mut db,
        discuss(gladsheim_core::guide::guard(&view)?),
    )?);

    // Recorded points: a preview changes nothing, the approval goes first.
    let id = asked_room(home.path(), &mut db)?;
    let check = |approve| Check {
        approve,
        again: false,
        id: id.clone(),
        seat: "a".into(),
        source: "P1".into(),
        question: String::new(),
        against: None,
        paragraph: None,
        material: Some(MaterialChoice::Argument),
        after: None,
    };
    let shown = apply(&mut db, check(None))?;
    assert_eq!(last(&show(&mut db, &id)?)["state"], "ready");
    let code = shown["approve"].as_str().unwrap().to_owned();
    gave_way(&apply(&mut db, check(Some(code)))?);

    let id = asked_room(home.path(), &mut db)?;
    let mut req = recheck::Request {
        id: id.clone(),
        number: 1,
        question: None,
        criterion: Some("Windows".into()),
        material: None,
        repo: None,
        revision: None,
        seat: None,
        independent: false,
        client: None,
        again: false,
        approve: None,
    };
    let shown = apply(&mut db, Recheck(Box::new(req.clone())))?;
    assert_eq!(last(&show(&mut db, &id)?)["state"], "ready");
    req.approve = Some(shown["approve"].as_str().unwrap().into());
    gave_way(&apply(&mut db, Recheck(Box::new(req)))?);
    Ok(())
}

#[test]
fn an_unstarted_turn_can_be_withdrawn_in_a_paused_or_expired_room() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    for sql in ["paused=1", "deadline=1"] {
        let id = asked_room(home.path(), &mut db)?;
        let job = key(last(&show(&mut db, &id)?));
        db.execute(&format!("UPDATE reviews SET {sql} WHERE id=?"), [&id])?;
        assert!(by_hand(&mut db, &job, "late").is_err());
        apply(&mut db, Pass { job })?;
        assert_eq!(last(&show(&mut db, &id)?)["omission"], "passed");
    }
    Ok(())
}

#[test]
fn a_series_is_bound_to_the_people_it_was_approved_for() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let id = held_room(home.path(), &mut db, 2)?;
    let seat = |release| Seat {
        id: id.clone(),
        seat: "b".into(),
        release,
        session: None,
    };
    apply(&mut db, seat(true))?;
    let guard = gladsheim_core::guide::series(&show(&mut db, &id)?)?;
    let ask = || Discuss {
        id: id.clone(),
        question: "Which queue first?".into(),
        after: None,
        order: Some(Order::Together),
        setup: None,
        guide: None,
        guard: Some(format!("series:{guard}")),
    };
    apply(&mut db, seat(false))?;
    assert!(apply(&mut db, ask()).is_err());
    apply(&mut db, seat(true))?;
    let vm = "INSERT INTO events(review,kind) VALUES(?,?)";
    db.execute(vm, [&id, "vm on"])?;
    assert!(apply(&mut db, ask()).is_err());
    db.execute(vm, [&id, "vm off"])?;
    apply(&mut db, ask())?;
    // Two running sessions that took the seat after the same turn are not the same.
    apply(&mut db, seat(false))?;
    let first = gladsheim_core::guide::recipients(&show(&mut db, &id)?);
    apply(&mut db, seat(true))?;
    apply(&mut db, seat(false))?;
    assert_ne!(
        first,
        gladsheim_core::guide::recipients(&show(&mut db, &id)?)
    );
    Ok(())
}

#[test]
fn a_refused_request_books_nothing_and_a_withdrawn_voice_ends() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let id = held_room(home.path(), &mut db, 2)?;
    let folders = || std::fs::read_dir(home.path()).unwrap().count();
    let stored = folders();
    // The room moves on after a preview: a new published round changes the request.
    let shown = preview(&mut db, moderation(&id, None))?;
    let round = apply(
        &mut db,
        Discuss {
            guard: None,
            setup: None,
            guide: None,
            id: id.clone(),
            question: "And failover?".into(),
            order: Some(Order::Together),
            after: None,
        },
    )?;
    for job in &round["jobs"].as_array().unwrap()[3..] {
        by_hand(&mut db, &key(job), "PUBLIC_LATER")?;
    }
    let before = show(&mut db, &id)?;
    let stale = Request {
        guard: shown["guard"].as_str().map(String::from),
        ..moderation(&id, None)
    };
    let error = send(&mut db, "stale", stale).unwrap_err();
    assert!(error.to_string().contains("Preview again"));

    let set = |db: &Connection, column: &str, value: i64| {
        let sql = format!("UPDATE reviews SET {column}=? WHERE id=?");
        db.execute(&sql, rusqlite::params![value, id]).unwrap();
    };
    let deadline = before["deadline"].as_i64().unwrap();
    let budget = before["remaining"].as_i64().unwrap();
    // Paused, out of time, out of turns.
    for (column, refused, restored) in [
        ("paused", 1, 0),
        ("deadline", 1, deadline),
        ("remaining", 0, budget),
    ] {
        set(&db, column, refused);
        assert!(send(&mut db, column, moderation(&id, None)).is_err());
        assert!(preview(&mut db, moderation(&id, None)).is_err());
        set(&db, column, restored);
    }
    // No profile, an unknown one, an absent seat, a seat without a profile to copy.
    for (profile, template) in [
        (None, None),
        (Some("claude:fixture"), None),
        (Some("other:fixture:low"), None),
        (Some(CLAUDE), Some("c")),
        (Some(CLAUDE), Some("forseti1")),
        (None, Some("a")),
    ] {
        let request = Request {
            profile: profile.map(String::from),
            template: template.map(String::from),
            ..moderation(&id, None)
        };
        assert!(preview(&mut db, request).is_err(), "{profile:?}");
    }
    // Every refusal left the room, its budget and the disk as they were.
    assert_eq!(show(&mut db, &id)?, before);
    assert_eq!(folders(), stored);

    assert!(send(&mut db, "unguarded", moderation(&id, None)).is_err());
    let pass = |db: &mut Connection, job: &str| apply(db, Pass { job: job.into() });
    let commission = |db: &mut Connection, token: &str| -> Result<String> {
        let (view, fresh) = confirmed(db, token, moderation(&id, None))?;
        assert!(fresh);
        Ok(key(last(&view)))
    };
    let remaining =
        |db: &mut Connection| -> Result<i64> { Ok(show(db, &id)?["remaining"].as_i64().unwrap()) };

    // Withdrawn before any start: free. One voice at a time, and only once.
    let job = commission(&mut db, "one")?;
    assert!(send(&mut db, "blocked", moderation(&id, None)).is_err());
    let taken = pass(&mut db, &job)?;
    assert_eq!(
        (&taken["new"], &taken["booked"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(pass(&mut db, &job)?["new"], false);
    assert!(reserve(&mut db, &job, CLAUDE).is_err());
    assert_eq!(remaining(&mut db)?, budget);

    // Reserved but not yet claimed by its client: the turn comes back.
    let job = commission(&mut db, "two")?;
    let mut client = reserve(&mut db, &job, CLAUDE)?;
    assert_eq!(remaining(&mut db)?, budget - 1);
    assert_eq!(pass(&mut db, &job)?["booked"], false);
    assert_eq!(delivery::dispatch(&mut db, &job, &mut client)?, "cancelled");
    assert_eq!(client.calls, 0);
    assert_eq!(remaining(&mut db)?, budget);

    // Withdrawn while its client runs: the turn stays booked, a late reply is refused.
    let job = commission(&mut db, "three")?;
    start(&mut db, &job, CLAUDE)?;
    assert_eq!(pass(&mut db, &job)?["booked"], true);
    assert!(complete_native(&mut db, job.clone(), SUMMARY.into()).is_err());
    let view = show(&mut db, &id)?;
    assert_eq!(last(&view)["omission"], "missing");
    assert!(last(&view)["answer"].is_null());
    assert_eq!(view["paused"], false);
    assert_eq!(view["remaining"], budget - 1);

    // A lost client is visible and stops the room. Nobody answers in its place.
    let job = commission(&mut db, "four")?;
    start(&mut db, &job, CLAUDE)?;
    delivery::timed_out(&db, &job)?;
    lost_native(&mut db, job.clone())?;
    let view = show(&mut db, &id)?;
    assert_eq!(last(&view)["state"], "uncertain");
    assert_eq!(last(&view)["failure"], "timeout");
    assert_eq!(view["paused"], true);
    let text = "by hand".into();
    let pasted = Answer {
        job: job.clone(),
        text,
    };
    assert!(apply(&mut db, pasted).is_err());
    assert!(apply(&mut db, Resume { id: id.clone() }).is_err());
    assert_eq!(pass(&mut db, &job)?["booked"], true);
    // The engine's worker ends with this note.
    db.execute("UPDATE local_workers SET status='finished'", [])?;
    apply(&mut db, Resume { id: id.clone() })?;
    assert_eq!(remaining(&mut db)?, budget - 2);

    // Sending again is a new, explicit request with a new name.
    let job = commission(&mut db, "five")?;
    let view = show(&mut db, &id)?;
    assert_eq!(last(&view)["seat"], "forseti5");
    start(&mut db, &job, CLAUDE)?;
    complete_native(&mut db, job.clone(), SUMMARY.into())?;
    let view = show(&mut db, &id)?;
    assert!(matches!(
        forseti::review(&view, &job),
        Review::Summary { .. }
    ));
    assert_eq!(view["participants"], before["participants"]);
    // A check in a conversation asks Ada back. No voice hands out a turn.
    let request = Request {
        task: Task::Check {
            source: key(&before["jobs"][0]),
            against: None,
            paragraph: None,
            question: "True?".into(),
            material: MaterialChoice::Argument,
            role: None,
        },
        ..moderation(&id, None)
    };
    let (view, _) = confirmed(&mut db, "six", request)?;
    let (job, turns) = (key(last(&view)), view["jobs"].as_array().unwrap().len());
    start(&mut db, &job, CLAUDE)?;
    complete_native(&mut db, job, "Yes.\n\n@Ada? Do you agree?".into())?;
    let view = show(&mut db, &id)?;
    assert_eq!(view["jobs"].as_array().unwrap().len(), turns);
    assert_eq!(last(&view)["seat"], "check6");
    // Records and exports carry the voices under their names.
    apply(
        &mut db,
        Decide {
            id: id.clone(),
            decision: "Mirror".into(),
            evidence: "Summary".into(),
            record: Default::default(),
        },
    )?;
    let export = apply(&mut db, Export { id: id.clone() })?;
    assert!(export.as_str().unwrap().contains("Seat forseti5"));
    apply(&mut db, ReadingCopy { id: id.clone() })?;
    Ok(())
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=t@example.invalid"])
        .args(["-c", "core.hooksPath=", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn an_independent_check_gets_the_statement_and_the_bound_commit_only() -> Result<()> {
    let home = tempfile::tempdir()?;
    let repo = home.path().join("repo");
    std::fs::create_dir(&repo)?;
    git(&repo, &["init", "-q"]);
    std::fs::write(repo.join("claim.txt"), "ORIGINAL\n")?;
    git(&repo, &["add", "claim.txt"]);
    git(&repo, &["commit", "-qm", "claim"]);
    let mut db = open(&home.path().join("test.db"))?;
    let role = |name: &str, brief: &str| {
        Some(Role {
            name: name.into(),
            brief: brief.into(),
        })
    };
    let setup = Setup {
        a: role("Skeptic", "SKEPTIC_BRIEF"),
        b: role("Builder", "BUILDER_BRIEF"),
        sources: vec![Source {
            label: "notes".into(),
            text: "SOURCE_TEXT".into(),
        }],
        ..Default::default()
    };
    let view = apply(
        &mut db,
        New {
            test: None,
            test_sources: None,
            template: None,
            criteria: None,
            setup: Some(Box::new(setup)),
            question: "Is the claim right?".into(),
            repo,
            revision: "HEAD".into(),
            base: None,
            root: Some(home.path().to_owned()),
            budget: 12,
            seconds: 3600,
            checkpoints: Mode::Off,
            reviewer: vec!["Ada".into(), "Lin".into()],
        },
    )?;
    let id = view["id"].as_str().unwrap().to_owned();
    let revision = view["revision"].as_str().unwrap().to_owned();
    let [first, second] = [0, 1].map(|i| key(&view["jobs"][i]));
    by_hand(
        &mut db,
        &first,
        "OTHER_PARAGRAPH of the same answer.\n\nThe file says ORIGINAL.",
    )?;
    by_hand(&mut db, &second, "PUBLIC_B")?;
    apply(&mut db, Reveal { id: id.clone() })?;
    let text = "NOTE_SECRET".into();
    apply(
        &mut db,
        PrivateNote {
            id: id.clone(),
            text,
        },
    )?;
    let hidden = apply(
        &mut db,
        Challenge {
            id: id.clone(),
            seat: "b".into(),
            question: "HIDDEN_QUESTION".into(),
            criterion: false,
            shared_context: false,
            after: None,
        },
    )?;
    by_hand(&mut db, &key(last(&hidden)), "HIDDEN_SECRET")?;
    for seat in ["a", "b"] {
        apply(
            &mut db,
            Seat {
                id: id.clone(),
                seat: seat.into(),
                release: false,
                session: None,
            },
        )?;
    }
    // The sessions work on: both working copies changed, A even committed.
    for job in [&first, &second] {
        std::fs::write(path(&db, job)?.join("claim.txt"), "CHANGED\n")?;
    }
    git(&path(&db, &first)?, &["commit", "-qam", "session work"]);
    let before = show(&mut db, &id)?;
    let budget = before["remaining"].as_i64().unwrap();

    // Asking the running session stays possible, and it stays that session's
    // answer: against the original it is refused, never quietly replaced.
    let ask = |seat: &str, material| Check {
        approve: None,
        again: false,
        id: id.clone(),
        source: first.clone(),
        seat: seat.into(),
        question: "Is that what the file says?".into(),
        against: None,
        paragraph: Some(2),
        material: Some(material),
        after: None,
    };
    assert!(apply(&mut db, ask("a", MaterialChoice::Original)).is_err());
    assert_eq!(show(&mut db, &id)?, before);

    let check = |material, role: Option<Role>, template: Option<&str>| Request {
        id: id.clone(),
        task: Task::Check {
            source: first.clone(),
            against: None,
            paragraph: Some(2),
            question: "Is that what the file says?".into(),
            material,
            role,
        },
        profile: Some(CODEX.into()),
        template: template.map(String::from),
        guard: None,
        again: false,
        checkout: false,
        preview: false,
    };
    let mut moderator = moderation(&id, None);
    moderator.task = Task::Step { focus: None };
    let limited = preview(&mut db, moderator.clone())?;
    assert!(limited["revision"].is_null());
    moderator.checkout = true;
    let with_files = preview(&mut db, moderator.clone())?;
    assert_eq!(with_files["revision"], revision);
    assert!(with_files["prompt"].as_str().unwrap().contains("path:line"));
    moderator.guard = limited["guard"].as_str().map(String::from);
    assert!(send(&mut db, "wrong-access", moderator).is_err());
    // Seat B is the template: its role is copied, the seat stays untouched.
    let shown = preview(&mut db, check(MaterialChoice::Original, None, Some("b")))?;
    assert_eq!(show(&mut db, &id)?, before);
    let request = shown["prompt"].as_str().unwrap();
    for part in [
        "Is that what the file says?",
        "The file says ORIGINAL.",
        "BUILDER_BRIEF",
    ] {
        assert!(request.contains(part), "{part}");
    }
    let foreign = [
        "OTHER_PARAGRAPH",
        "PUBLIC_B",
        "SOURCE_TEXT",
        "SKEPTIC_BRIEF",
    ];
    for excluded in PRIVATE.iter().chain(&foreign) {
        assert!(!request.contains(excluded), "{excluded}");
    }
    assert_eq!(shown["revision"], revision.as_str());
    assert_eq!(
        (&shown["role"], &shown["material"]),
        (&json!("Builder"), &json!("original"))
    );

    let bound = Request {
        guard: shown["guard"].as_str().map(String::from),
        ..check(MaterialChoice::Original, None, Some("b"))
    };
    let (view, fresh) = send(&mut db, "c1", bound)?;
    assert!(fresh);
    let turn = last(&view);
    let job = key(turn);
    assert_eq!(turn["seat"], "check1");
    assert_eq!(
        turn["voice"],
        json!({"kind":"check","profile":CODEX,"template":"b","role":"Builder"})
    );
    // The result belongs to the statement: one point, pinned by the engine.
    let point = &turn["point"];
    assert_eq!(point["number"], 1);
    assert_eq!(point["source"], first.as_str());
    assert_eq!(point["paragraph"], 2);
    assert_eq!(point["excerpt"], "The file says ORIGINAL.");
    assert_eq!(point["material"], "original");
    assert_eq!(point["input_revision"], revision.as_str());
    assert_eq!(view["participants"], before["participants"]);
    assert_eq!(view["remaining"], budget);

    // A clone of its own at the bound commit, whatever the sessions changed.
    let folder = path(&db, &job)?;
    assert!(folder != path(&db, &first)? && folder != path(&db, &second)?);
    assert_eq!(
        std::fs::read_to_string(folder.join("claim.txt"))?,
        "ORIGINAL\n"
    );
    assert_eq!(git(&folder, &["rev-parse", "HEAD"]), revision);
    let handed = apply(
        &mut db,
        Prompt {
            id: id.clone(),
            seat: "check1".into(),
        },
    )?;
    let delivered = handed["prompt"].as_str().unwrap();
    assert!(delivered.ends_with(request) && delivered.contains(&revision));

    // Its own folder is guarded like any checkout: changed material starts nothing.
    std::fs::write(folder.join("claim.txt"), "TAMPERED\n")?;
    assert!(reserve(&mut db, &job, CODEX).is_err());
    assert_eq!(show(&mut db, &id)?["remaining"], budget);
    std::fs::write(folder.join("claim.txt"), "ORIGINAL\n")?;
    assert!(apply(&mut db, Start { job: job.clone() }).is_err());
    assert!(reserve(&mut db, &job, CLAUDE).is_err());
    start(&mut db, &job, CODEX)?;
    complete_native(&mut db, job.clone(), "Confirmed.\n\n@Ada? Agree?".into())?;
    let view = show(&mut db, &id)?;
    assert_eq!(view["remaining"], budget - 1);
    assert_eq!(view["points"][0]["check_job"], job.as_str());
    assert_eq!(view["points"][0]["status"], "open");
    assert_eq!(last(&view)["answer"], "Confirmed.\n\n@Ada? Agree?");

    let repeat = check(MaterialChoice::Original, None, Some("b"));
    assert!(preview(&mut db, repeat.clone())?["repeat_turn"].is_number());
    assert!(confirmed(&mut db, "duplicate", repeat).is_err());
    assert!(
        preview(&mut db, check(MaterialChoice::Argument, None, Some("b")))?["repeat_turn"]
            .is_null()
    );
    // The owner judges the point. A new assessment is a new commission.
    let mut again = recheck::Request {
        id: id.clone(),
        number: 1,
        seat: None,
        independent: false,
        client: None,
        question: Some("And the tests?".into()),
        criterion: None,
        material: None,
        repo: None,
        revision: None,
        again: false,
        approve: None,
    };
    let error = apply(&mut db, Recheck(Box::new(again.clone()))).unwrap_err();
    assert!(error.to_string().contains("independent"));
    apply(
        &mut db,
        Resolve {
            revisit: None,
            id: id.clone(),
            number: 1,
            verdict: Verdict::Confirmed,
            guard: None,
            evidence: "Read by an independent client.".into(),
            objection: None,
        },
    )?;

    // Without a checkout: the excerpt alone, with a role the owner released.
    let own = role("Auditor", "AUDITOR_BRIEF");
    let shown = preview(
        &mut db,
        check(MaterialChoice::Argument, own.clone(), Some("b")),
    )?;
    let request = shown["prompt"].as_str().unwrap();
    assert!(request.contains("AUDITOR_BRIEF") && !request.contains("BUILDER_BRIEF"));
    assert!(shown["revision"].is_null());
    let (view, _) = confirmed(&mut db, "c2", check(MaterialChoice::Argument, own, None))?;
    let job = key(last(&view));
    assert_eq!(last(&view)["seat"], "check2");
    assert_eq!(last(&view)["point"]["number"], 2);
    let folder = path(&db, &job)?;
    let brief = std::fs::read_to_string(folder.join("BRIEF.md"))?;
    assert_eq!(brief, "The file says ORIGINAL.");
    assert!(!folder.join("claim.txt").exists());
    start(&mut db, &job, CODEX)?;
    complete_native(&mut db, job, "Plausible.".into())?;

    again.independent = true;
    again.client = Some(CLAUDE.into());
    let preview = apply(&mut db, Recheck(Box::new(again.clone())))?;
    again.approve = Some(preview["approve"].as_str().unwrap().into());
    let submission = |profile: &str| Submission {
        mattermost: None,
        token: "again".into(),
        message: Recheck(Box::new(again.clone())),
        profiles: vec![profile.into()],
        resume: None,
        label: Default::default(),
    };
    assert!(submission(CODEX).accept(&mut db).is_err());
    let (view, _) = submission(CLAUDE).accept(&mut db)?;
    let job = key(last(&view));
    assert_eq!(view["points"][0]["version"], 2);
    assert_eq!(view["points"][0]["check_job"], job);
    assert_eq!(last(&view)["voice"]["profile"], CLAUDE);
    assert!(reserve(&mut db, &job, CODEX).is_err());
    start(&mut db, &job, CLAUDE)?;
    complete_native(&mut db, job, "Tests missing.".into())?;

    // The sessions' next question reads both results under their own names.
    let mut repeated = ask("b", MaterialChoice::Argument);
    if let Check { again, .. } = &mut repeated {
        *again = true;
    }
    let view = apply(&mut db, repeated)?;
    let turn = last(&view);
    assert_eq!(turn["seat"], "b");
    assert!(turn["voice"].is_null());
    assert_eq!(view["participants"], before["participants"]);
    let round = apply(&mut db, Pass { job: key(turn) })?;
    assert_eq!(round["state"], "done");
    let (asked, _) = confirmed(
        &mut db,
        "with-checkout",
        Request {
            checkout: true,
            task: Task::Step { focus: None },
            ..moderation(&id, None)
        },
    )?;
    let job = key(last(&asked));
    assert_eq!(
        std::fs::read_to_string(path(&db, &job)?.join("claim.txt"))?,
        "ORIGINAL\n"
    );
    start(&mut db, &job, CLAUDE)?;
    complete_native(&mut db, job, "DECISION: Keep the file?\nCRITERION: Accuracy\nOPTION: Keep | Keep the words\nOPTION: Drop | Remove them\nRECOMMEND: Keep | The claim holds.\nBASIS: checkout | claim.txt:1 says ORIGINAL.".into())?;
    let shown = show(&mut db, &id)?;
    let choices = forseti::choices::read(&shown, None)?;
    assert_eq!(choices["kind"], "decision", "{choices}");
    let round = apply(
        &mut db,
        Discuss {
            guard: None,
            setup: None,
            guide: None,
            id: id.clone(),
            question: "Next?".into(),
            order: Some(Order::Together),
            after: None,
        },
    )?;
    assert_eq!(round["jobs"].as_array().unwrap().len(), 10);
    let turn = apply(
        &mut db,
        Prompt {
            id: id.clone(),
            seat: "a".into(),
        },
    );
    // A's working copy moved, so its own turn is refused as before.
    assert!(turn.is_err());
    Ok(())
}

#[test]
fn the_request_travels_as_one_message() -> Result<()> {
    let wire = json!({"Voice":{"id":"room","task":{"kind":"check","source":"job",
        "question":"True?","material":"original"},"template":"b"}});
    let Voice(request) = serde_json::from_value::<Action>(wire.clone())? else {
        panic!()
    };
    assert!(matches!(
        request.task,
        Task::Check {
            against: None,
            paragraph: None,
            role: None,
            ..
        }
    ));
    assert_eq!(serde_json::to_value(Voice(request))?, {
        let mut full = wire.clone();
        full["Voice"]["task"]["paragraph"] = Value::Null;
        full["Voice"]["task"]["role"] = Value::Null;
        full
    });
    let focus = json!({"Voice":{"id":"room","task":{"kind":"moderation"},"profile":CLAUDE}});
    serde_json::from_value::<Action>(focus)?;
    for (field, place) in [("seat", "/Voice"), ("seat", "/Voice/task")] {
        let mut unknown = wire.clone();
        unknown.pointer_mut(place).unwrap()[field] = json!("a");
        assert!(
            serde_json::from_value::<Action>(unknown).is_err(),
            "{place}"
        );
    }
    Ok(())
}

#[test]
fn decision_steps_leave_every_session_in_place() -> Result<()> {
    for n in [2, 8] {
        let home = tempfile::tempdir()?;
        let mut db = open(&home.path().join("db"))?;
        let id = held_room(home.path(), &mut db, n)?;
        let before = show(&mut db, &id)?;
        let first = Request {
            task: Task::Step {
                focus: Some("Transport?".into()),
            },
            ..moderation(&id, None)
        };
        let initial = preview(&mut db, first.clone())?;
        let initial = initial["prompt"].as_str().unwrap();
        assert_eq!(initial.matches("SHARED_RESTART_EVIDENCE").count(), 1);
        assert!(initial.contains("quoted evidence") && !initial.contains("PRIVATE_SEAT_ROLE"));
        let (asked, _) = confirmed(&mut db, "begin", first)?;
        let job = key(last(&asked));
        let sent = apply(
            &mut db,
            Prompt {
                id: id.clone(),
                seat: last(&asked)["seat"].as_str().unwrap().into(),
            },
        )?;
        assert!(sent["prompt"].as_str().unwrap().ends_with(initial));
        start(&mut db, &job, CLAUDE)?;
        complete_native(&mut db,job,"DECISION: Which transport?\nCRITERION: Recovery\nOPTION: Queue | Buffer first\nOPTION: Retry | Retry first\nRECOMMEND: Queue | Time to recover.\nBASIS: B | test evidence b\nOBJECTION: A | Retry is cheaper.".into())?;
        let shown = show(&mut db, &id)?;
        let choices = forseti::choices::read(&shown, None)?;
        assert_eq!(choices["kind"], "decision", "{choices}");
        let forseti::choices::Move::Step(action) = forseti::choices::reply(&shown, "2")? else {
            panic!()
        };
        let Voice(req) = *action else { panic!() };
        let proof = preview(&mut db, (*req).clone())?;
        let prompt = proof["prompt"].as_str().unwrap();
        assert!(prompt.contains(r#""answer":"Retry""#));
        assert!(PRIVATE.iter().all(|secret| !prompt.contains(secret)));
        assert_eq!(prompt.matches("SHARED_RESTART_EVIDENCE").count(), 1);
        assert!(!prompt.contains("PRIVATE_SEAT_ROLE"));
        let (next, _) = confirmed(&mut db, "reply", *req)?;
        let job = key(last(&next));
        let sent = apply(
            &mut db,
            Prompt {
                id: id.clone(),
                seat: last(&next)["seat"].as_str().unwrap().into(),
            },
        )?;
        assert!(sent["prompt"].as_str().unwrap().ends_with(prompt));
        start(&mut db, &job, CLAUDE)?;
        complete_native(&mut db, job, "FACT: How many?\nBLOCKS: Size.".into())?;
        let end = show(&mut db, &id)?;
        assert_eq!(end["participants"], before["participants"]);
        assert_eq!(
            end["remaining"].as_i64().unwrap(),
            before["remaining"].as_i64().unwrap() - 2
        );
        assert_eq!(end["phase"], "open");
    }
    Ok(())
}
