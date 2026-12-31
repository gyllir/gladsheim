//! One quoted paragraph waits in a thread until its question is asked. The
//! engine keeps what was shown: the place, the recipient and the state of the
//! room. After ten minutes, or once the room moved on, it must be shown again.
use super::*;
use rusqlite::OptionalExtension;

#[derive(Debug, Clone, clap::Subcommand, Serialize, Deserialize)]
pub enum Op {
    /// Quote a paragraph for one participant: "A 2.1", a role name, or the latest answer.
    Set {
        /// The surface's own name for the conversation the quote waits in.
        #[arg(long)]
        thread: String,
        room: String,
        target: String,
        #[arg(long, value_enum, default_value = "argument")]
        material: MaterialChoice,
        /// Where the request came from, for the client to verify again.
        #[arg(long)]
        origin: String,
    },
    /// Same paragraph and question with other material or for another participant.
    /// Without a waiting quote, the latest checked paragraph is taken up again.
    Switch {
        #[arg(long)]
        thread: String,
        room: String,
        target: Option<String>,
        #[arg(long, value_enum)]
        material: MaterialChoice,
        #[arg(long)]
        origin: String,
    },
    /// The waiting quote, if it still fits the room.
    Show {
        #[arg(long)]
        thread: String,
    },
    /// Drop it. Nothing is sent.
    Drop {
        #[arg(long)]
        thread: String,
    },
}

fn refused(why: &str) -> Value {
    json!({"refused":why})
}

fn jobs(view: &Value) -> Result<&Vec<Value>> {
    view["jobs"].as_array().context("missing jobs")
}

/// Split "Role 2.1" into the name, the answer and the paragraph.
fn place(target: &str) -> (&str, Option<usize>, usize) {
    let target = target.trim();
    let whole = (target, None, 1);
    let Some((name, at)) = target.rsplit_once(char::is_whitespace) else {
        return whole;
    };
    let (answer, paragraph) = at.split_once('.').unwrap_or((at, "1"));
    let number = |s: &str| s.parse::<usize>().ok().filter(|n| *n > 0);
    match (number(answer), number(paragraph)) {
        (Some(answer), Some(paragraph)) => (name.trim(), Some(answer), paragraph),
        _ => whole,
    }
}

fn set(
    db: &Connection,
    thread: &str,
    view: &Value,
    target: &str,
    material: MaterialChoice,
    origin: &str,
    prior: &Value,
) -> Result<Value> {
    ensure!(
        [thread, origin]
            .iter()
            .all(|s| (1..=512).contains(&s.len()) && !s.chars().any(char::is_control)),
        "invalid thread or origin"
    );
    db.execute("DELETE FROM citations WHERE thread=?", [thread])?;
    if view["can"]["ask_one"] != "ok" {
        return Ok(refused(view["can"]["ask_one"].as_str().unwrap_or("closed")));
    }
    if matches!(material, MaterialChoice::Original) && view["purpose"] != "review" {
        return Ok(refused("no_source"));
    }
    // A name can end in a number, like "Reader 2".
    let (name, answer, number) = match mention::seat(view, target.trim()) {
        Some(_) => (target.trim(), None, 1),
        None => place(target),
    };
    let adding = target.starts_with("+ ");
    let name = if adding {
        if name != "+" || answer.is_none() {
            return Ok(refused("paragraph"));
        }
        prior["seat"].as_str().context("missing seat")?
    } else {
        name
    };
    let Some(seat) = mention::seat(view, name) else {
        let mut out = refused("recipient");
        out["people"] = json!(mention::names(view));
        return Ok(out);
    };
    let jobs = jobs(view)?;
    let published =
        |j: &Value| j["omission"].is_null() && j["shared"] == true && j["answer"].is_string();
    // Participants who answer at once do not finish in the order of their turns.
    let latest = || {
        let shown = jobs.iter().enumerate().filter(|(_, j)| published(j));
        shown.max_by_key(|(_, j)| j["answer_seq"].as_i64())
    };
    let index = answer.unwrap_or_else(|| latest().map_or(0, |(i, _)| i + 1));
    let source = jobs.get(index.wrapping_sub(1)).filter(|j| published(j));
    let Some(answer) = source.and_then(|j| j["answer"].as_str()) else {
        return Ok(refused("answer"));
    };
    let parts = paragraphs(answer);
    let Some(excerpt) = parts.get(number - 1) else {
        return Ok(refused("paragraph"));
    };
    let mut pin = json!({
        "room":view["id"], "source":source.map(|j| &j["job"]), "answer":index,
        "paragraph":number, "of":parts.len(), "excerpt":excerpt, "seat":seat,
        "profile":launch::recipients(view, Some(&seat), "")?[0], "material":material,
        "revision":view["revision"], "after":jobs.last().map(|j| &j["job"]),
        "question":prior["question"].as_str().unwrap_or_default(), "origin":origin,
    });
    if adding {
        if prior["source"] == pin["source"] && prior["paragraph"] == pin["paragraph"] {
            return Ok(refused("same"));
        }
        let mut first = prior.clone();
        first["origin"] = json!(origin);
        first["against"] =
            json!({"source":pin["source"],"answer":index,"paragraph":number,"excerpt":excerpt});
        pin = first;
    } else if let Some(other) = prior.get("against") {
        let index = jobs
            .iter()
            .position(|j| j["job"] == other["source"])
            .context("the opposing statement is gone")?;
        pin["against"] = other.clone();
        pin["against"]["answer"] = json!(index + 1);
    }
    let mut scan = crate::secrets::Scan {
        committed: pin["material"] == "original",
        ..Default::default()
    };
    // A previous card holds only masked text. Refresh both sides from the published answers.
    let mut refresh = |item: &mut Value, label| -> Result<()> {
        let index = item["answer"].as_u64().context("missing answer")? as usize;
        let number = item["paragraph"].as_u64().context("missing paragraph")? as usize;
        let answer = jobs
            .get(index.wrapping_sub(1))
            .filter(|j| j["shared"] == true && j["job"] == item["source"])
            .and_then(|j| j["answer"].as_str())
            .context("missing quoted answer")?;
        let parts = paragraphs(answer);
        let text = parts
            .get(number.wrapping_sub(1))
            .context("missing paragraph")?;
        item["excerpt"] = json!(scan.redact(label, text));
        Ok(())
    };
    refresh(&mut pin, "quote")?;
    if pin["against"].is_object() {
        refresh(&mut pin["against"], "opposing quote")?;
    }
    if pin["question"].as_str().is_some_and(|q| !q.is_empty()) {
        let question = &jobs.last().context("missing answer")?["point"]["question"];
        pin["question"] = question.clone();
        scan.field("question", &mut pin["question"]);
        pin["repeat_question"] = json!(pin["question"] != *question);
    }
    scan.preview(&mut pin);
    db.execute(
        "INSERT INTO citations(thread,room,pin,expires) VALUES(?,?,?,unixepoch()+600)",
        params![thread, view["id"].as_str(), pin.to_string()],
    )?;
    Ok(pin)
}

fn show(db: &Connection, thread: &str, view: &dyn Fn(&str) -> Result<Value>) -> Result<Value> {
    let row: Option<(String, String, bool)> = db
        .query_row(
            "SELECT room,pin,expires<=unixepoch() FROM citations WHERE thread=?",
            [thread],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((room, pin, expired)) = row else {
        return Ok(refused("none"));
    };
    let pin: Value = serde_json::from_str(&pin)?;
    let view = view(&room)?;
    let seat = pin["seat"].as_str().context("missing seat")?;
    let same = !expired
        && view["can"]["ask_one"] == "ok"
        && jobs(&view)?.last().map(|j| &j["job"]) == Some(&pin["after"])
        && view["revision"] == pin["revision"]
        && launch::recipients(&view, Some(seat), "")?
            .first()
            .map(|s| json!(s))
            == Some(pin["profile"].clone());
    Ok(if same { pin } else { refused("stale") })
}

pub(super) fn apply(
    db: &Connection,
    op: Op,
    view: &dyn Fn(&str) -> Result<Value>,
) -> Result<Value> {
    match op {
        Op::Set {
            thread,
            room,
            target,
            material,
            origin,
        } => {
            let first = if target.starts_with("+ ") {
                let first = show(db, &thread, view)?;
                if first["room"] != room || first.get("against").is_some() {
                    return Ok(refused("stale"));
                }
                first
            } else {
                Value::Null
            };
            set(
                db,
                &thread,
                &view(&room)?,
                &target,
                material,
                &origin,
                &first,
            )
        }
        Op::Switch {
            thread,
            room,
            target,
            material,
            origin,
        } => {
            let shown = show(db, &thread, view)?;
            let view = view(&room)?;
            if matches!(material, MaterialChoice::Original) && view["purpose"] != "review" {
                return Ok(refused("no_source"));
            }
            let last = jobs(&view)?.last().cloned().unwrap_or_default();
            let point = &last["point"];
            let (source, number, seat, prior) = if shown["refused"] == "none" {
                if !point["material"].is_string() || !point["paragraph"].is_u64() {
                    return Ok(shown);
                }
                (
                    point["source"].clone(),
                    point["paragraph"].clone(),
                    last["seat"].clone(),
                    point,
                )
            } else if shown["refused"].is_string() || shown["room"] != room {
                return Ok(refused("stale"));
            } else {
                (
                    shown["source"].clone(),
                    shown["paragraph"].clone(),
                    shown["seat"].clone(),
                    &shown,
                )
            };
            let index = jobs(&view)?
                .iter()
                .position(|j| j["job"] == source)
                .context("the quoted answer is gone")?;
            let name = target
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .or(seat.as_str())
                .context("missing participant")?;
            let target = format!("{name} {}.{number}", index + 1);
            set(db, &thread, &view, &target, material, &origin, prior)
        }
        Op::Show { thread } => show(db, &thread, view),
        Op::Drop { thread } => {
            let n = db.execute("DELETE FROM citations WHERE thread=?", [&thread])?;
            Ok(json!({"dropped":n}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_quote_fits_only_the_room_it_was_shown_in() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        db.execute(
            "INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','x',4,9)",
            [],
        )?;
        let room = std::cell::RefCell::new(json!({
            "id":"r","revision":"x","purpose":"chat","can":{"ask_one":"ok"},
            "participants":[{"seat":"a","label":"A"},{"seat":"b","label":"Ops team"}],
            "setup":{"a":"Skeptic"}, "launch":{"pair":["claude:x:low","codex:y:low"]},
            "jobs":[{"job":"j1","seat":"a","shared":true,"answer":"one\n\ntwo"},
                {"job":"j2","seat":"b","shared":true,"answer":"three"}]}));
        let view = |_: &str| Ok(room.borrow().clone());
        let quote = |target: &str, material| {
            apply(
                &db,
                Op::Set {
                    thread: "t".into(),
                    room: "r".into(),
                    target: target.into(),
                    material,
                    origin: "post".into(),
                },
                &view,
            )
        };
        let show = || apply(&db, Op::Show { thread: "t".into() }, &view);
        use MaterialChoice::{Argument, Original};
        let secret = ["gh", "p_", &"k7Aa".repeat(9)].concat();
        room.borrow_mut()["jobs"][0]["answer"] = json!(secret);
        let checked = quote("a 1.1", Argument)?;
        assert_eq!(checked["secrets"]["count"], 1);
        assert!(!show()?.to_string().contains(&secret));
        assert_eq!(quote("+ 2.1", Argument)?["secrets"]["count"], 1);
        room.borrow_mut()["jobs"][0]["answer"] = json!("one\n\ntwo");
        let pin = quote("Ops team 1.2", Argument)?;
        assert_eq!(
            (&pin["seat"], &pin["excerpt"], &pin["of"], &pin["profile"]),
            (&json!("b"), &json!("two"), &json!(2), &json!("codex:y:low"))
        );
        assert_eq!(show()?, pin);
        let pair = quote("+ 2.1", Argument)?;
        assert_eq!(pair["excerpt"], "two");
        assert_eq!(pair["against"]["excerpt"], "three");
        assert_eq!(show()?, pair);
        assert_eq!(quote("+ 1.1", Argument)?["refused"], "stale");
        // The latest answer is the latest one published, and a name may end in a number.
        room.borrow_mut()["participants"][1]["label"] = json!("Reader 2");
        for missing in [
            json!({"job":"j3","seat":"a","shared":true,"omission":"missing"}),
            json!({"job":"j4","seat":"a","shared":false,"answer":"private"}),
        ] {
            let mut now = room.borrow_mut();
            now["jobs"].as_array_mut().unwrap().push(missing);
        }
        let latest = quote("Reader 2", Argument)?;
        assert_eq!(
            (&latest["seat"], &latest["answer"]),
            (&json!("b"), &json!(2))
        );
        assert_eq!(quote("Reader 2 1.2", Argument)?["excerpt"], "two");
        room.borrow_mut()["jobs"]
            .as_array_mut()
            .unwrap()
            .truncate(2);
        room.borrow_mut()["participants"][1]["label"] = json!("Ops team");
        quote("a 1.1", Argument)?;
        assert_eq!(quote("+ 1.1", Argument)?["refused"], "same");
        assert_eq!(quote("skeptic", Argument)?["answer"], 2, "latest answer");
        // A finished after B.
        room.borrow_mut()["jobs"][0]["answer_seq"] = json!(9);
        room.borrow_mut()["jobs"][1]["answer_seq"] = json!(8);
        assert_eq!(quote("skeptic", Argument)?["answer"], 1, "latest answer");
        for (target, why) in [
            ("nobody 1.1", "recipient"),
            ("a 9", "answer"),
            ("a 1.9", "paragraph"),
        ] {
            assert_eq!(quote(target, Argument)?["refused"], why, "{target}");
            assert_eq!(show()?["refused"], "none", "a refusal leaves no quote");
        }
        assert_eq!(quote("a 1.1", Original)?["refused"], "no_source");
        quote("b 1.1", Argument)?;
        quote("+ 2.1", Argument)?;
        room.borrow_mut()["purpose"] = json!("review");
        let other = apply(
            &db,
            Op::Switch {
                thread: "t".into(),
                room: "r".into(),
                target: Some("a".into()),
                material: Original,
                origin: "post".into(),
            },
            &view,
        )?;
        assert_eq!(
            (&other["seat"], &other["excerpt"], &other["material"]),
            (&json!("a"), &json!("one"), &json!("original"))
        );
        assert_eq!(other["against"]["source"], "j2");
        assert_eq!(other["against"]["answer"], 2);
        // A newer answer or the deadline ends it.
        room.borrow_mut()["jobs"][1]["job"] = json!("j3");
        assert_eq!(show()?["refused"], "stale");
        room.borrow_mut()["jobs"][1]["job"] = json!("j2");
        assert_eq!(show()?["seat"], "a");
        db.execute("UPDATE citations SET expires=0", [])?;
        assert_eq!(show()?["refused"], "stale");
        assert_eq!(
            apply(&db, Op::Drop { thread: "t".into() }, &view)?["dropped"],
            1
        );
        Ok(())
    }
}
