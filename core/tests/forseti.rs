//! Forseti against a real room in a temporary home: one call, one turn,
//! nothing private in the request and nothing decided by a reply.
use anyhow::Result;
use gladsheim_core::{
    Action::*,
    Order, apply,
    forseti::{self, Next, Opening, Review},
    meeting::{Role, Setup},
    open,
};
use serde_json::Value;

const ASK: &str = "@Ada? Could you run the restart test?";

fn last_job(view: &Value) -> String {
    let last = view["jobs"].as_array().unwrap().last().unwrap();
    last["job"].as_str().unwrap().to_owned()
}

fn answer(db: &mut rusqlite::Connection, job: &str, text: &str) -> Result<()> {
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

#[test]
fn five_voices_one_moderation_turn_and_the_owner_decides() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let members = ["Ada", "Lin", "Kim", "Sol", "Mio"].map(String::from);
    let view = apply(
        &mut db,
        Chat {
            advice: false,
            members: members.to_vec(),
            setup: None,
            question: "Which queue?".into(),
            brainstorm: false,
            order: Order::Together,
            root: Some(home.path().to_owned()),
            budget: 12,
            seconds: 3600,
        },
    )?;
    let id = view["id"].as_str().unwrap().to_owned();
    // Nothing is published yet, so there is nothing to moderate.
    assert!(forseti::moderation(&view, "a", None).is_err());
    for job in view["jobs"].as_array().unwrap() {
        let text = format!("PUBLIC_{}", job["seat"].as_str().unwrap());
        answer(&mut db, job["job"].as_str().unwrap(), &text)?;
    }
    apply(
        &mut db,
        PrivateNote {
            id: id.clone(),
            text: "NOTE_SECRET".into(),
        },
    )?;
    let hidden = apply(
        &mut db,
        Challenge {
            id: id.clone(),
            seat: "c".into(),
            question: "HIDDEN_QUESTION".into(),
            criterion: false,
            shared_context: false,
            after: None,
        },
    )?;
    answer(&mut db, &last_job(&hidden), "HIDDEN_SECRET")?;

    // A running session keeps its own memory: it cannot moderate, by contract or by hand.
    let seated = |seat: &str, release| Seat {
        id: id.clone(),
        seat: seat.into(),
        release,
        session: None,
    };
    let held = apply(&mut db, seated("c", false))?;
    assert!(forseti::moderation(&held, "c", None).is_err());
    let Challenge { question, .. } = forseti::moderation(&held, "b", None)? else {
        panic!()
    };
    let by_hand = Challenge {
        id: id.clone(),
        seat: "c".into(),
        question,
        criterion: false,
        shared_context: true,
        after: None,
    };
    assert!(apply(&mut db, by_hand).is_err());
    let view = apply(&mut db, seated("c", true))?;
    let request = forseti::moderation(&view, "b", Some("failover"))?;
    let view = apply(&mut db, request)?;
    assert_eq!(view["jobs"].as_array().unwrap().len(), 7);
    assert!(apply(&mut db, seated("b", false)).is_err());
    let turn = last_job(&view);
    let pending = forseti::review(&view, &turn);
    assert!(matches!(pending, Review::Unusable { .. }));

    // The moderator reads the five published replies. The private exchange
    // and the owner's note stay out of its request.
    let prompt = apply(
        &mut db,
        Prompt {
            id: id.clone(),
            seat: "b".into(),
        },
    )?;
    let text = prompt["prompt"].as_str().unwrap();
    for seat in ["a", "b", "c", "d", "e"] {
        assert!(text.contains(&format!("PUBLIC_{seat}")), "{seat}");
    }
    assert!(text.contains("Act as Forseti") && text.contains("failover"));
    for private in ["HIDDEN_QUESTION", "HIDDEN_SECRET", "NOTE_SECRET"] {
        assert!(!text.contains(private), "{private}");
    }

    let summary = "STATE: Two queues remain.\n\
        AGREEMENT: A, C, E | Loss on restart decides.\n\
        DISAGREEMENT: B, D | Whether mirroring is enough.\n\
        GAP: Nobody ran a restart test.\n\
        PROPOSAL: A, C, E | Defer until a restart test ran.\n\
        UNCERTAIN: Mirroring was never measured.";
    answer(&mut db, &turn, &format!("{summary}\n\n{ASK}"))?;
    let view = apply(&mut db, Show { id: id.clone() })?;
    let Review::Summary {
        agreement,
        next,
        silent,
        ..
    } = forseti::review(&view, &turn)
    else {
        panic!()
    };
    assert_eq!(agreement[0].seats, ["a", "c", "e"]);
    assert!(silent.is_empty());
    assert!(matches!(next, Next::Proposal { uncertain, .. } if uncertain.len() == 1));

    // One call, one turn: the reply hands Ada no turn, sends nothing and decides nothing.
    assert_eq!(view["jobs"].as_array().unwrap().len(), 7);
    assert_eq!(view["remaining"], 5);
    assert_eq!(view["phase"], "open");
    assert!(view["decision"].is_null());
    assert!(!view.to_string().contains("unasked"));

    // Other participants keep their exchanges: the same line from a
    // participant who is not moderating still gives Ada a turn.
    let asked = apply(
        &mut db,
        Challenge {
            id: id.clone(),
            seat: "d".into(),
            question: "Anything to add?".into(),
            criterion: false,
            shared_context: true,
            after: None,
        },
    )?;
    answer(&mut db, &last_job(&asked), ASK)?;
    let view = apply(&mut db, Show { id })?;
    let jobs = view["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 9);
    assert_eq!(jobs[8]["seat"], "a");
    assert_eq!(jobs[8]["asked_by"], "d");
    Ok(())
}

#[test]
fn an_opening_starts_one_thread_and_no_conversation() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut db = open(&home.path().join("test.db"))?;
    let roles: Vec<Role> = ["Architect", "Operations", "Skeptic"]
        .iter()
        .map(|name| Role {
            name: name.to_string(),
            brief: format!("MANDATE_{name}"),
        })
        .collect();
    let request = forseti::opening_request(
        "Maybe a queue\nbetween the two services?",
        None,
        5,
        &roles,
        Some(home.path().to_owned()),
    )?;
    let view = apply(&mut db, request)?;
    let id = view["id"].as_str().unwrap().to_owned();
    assert_eq!(view["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(view["remaining"], 1);
    let prompt = apply(
        &mut db,
        Prompt {
            id: id.clone(),
            seat: "a".into(),
        },
    )?;
    let text = prompt["prompt"].as_str().unwrap();
    assert!(text.contains("between the two services") && !text.contains("MANDATE"));

    let reply = "PROCEDURE: round-robin | Each view builds on the one before.\n\
        ROLE: Architect | Simplest design first.\n\
        ROLE: Operations | Recovery and on-call.\n\
        ROLE: Skeptic | Tests the need for a queue at all.\n\
        ROLE: Operations | Second look at failure modes.\n\
        ROLE: Skeptic | Cost and lock-in.\n\
        QUESTION: What breaks today without a queue?";
    answer(&mut db, &last_job(&view), reply)?;
    let view = apply(&mut db, Show { id })?;
    let Opening::Plan(plan) = forseti::opening(&view, &roles) else {
        panic!()
    };
    assert!(matches!(plan.order, Order::RoundRobin));
    let mut draft = Setup::default();
    plan.apply(&mut draft, &roles)?;
    assert_eq!(draft.e.unwrap().brief, "MANDATE_Skeptic");
    assert!(draft.f.is_none());

    // The plan is a draft. Only the advice thread exists and its budget is spent.
    assert_eq!(apply(&mut db, List)?.as_array().unwrap().len(), 1);
    assert_eq!(view["remaining"], 0);
    Ok(())
}
