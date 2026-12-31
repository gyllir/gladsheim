//! Owner additions to running turns and drafts for the next round.
use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Select and record the recipients under the same write lock as stop.
pub(super) fn add(db: &Connection, id: &str, seat: Option<&str>, text: &str) -> Result<Vec<i64>> {
    super::valid(text)?;
    let seat = seat.map(str::to_ascii_lowercase);
    if let Some(s) = &seat {
        ensure!(
            crate::participants::SEATS.contains(&s.as_str()),
            "Choose a seat from A to H."
        );
    }
    ensure!(
        !db.prepare("SELECT 1 FROM work_orders WHERE review=? AND state='running'")?
            .exists([id])?,
        "An assignment uses approved text. Prepare a correction after it finishes."
    );
    let (phase, paused, expired): (String, bool, bool) = db.query_row(
        "SELECT phase,paused,deadline<=unixepoch() FROM reviews WHERE id=?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    ensure!(
        matches!(phase.as_str(), "open" | "blind"),
        "This room is closed. Ask in a new room."
    );
    ensure!(
        !paused,
        "This room is paused. Resume it before adding text."
    );
    ensure!(
        !expired,
        "Time is up. Extend the room and ask a new question."
    );
    let mut turns = db.prepare(
        "SELECT j.job,coalesce(p.owner LIKE 'session:%',0),m.job IS NOT NULL,
                j.state='reserved' AND n.job IS NOT NULL AND d.state IS 'started' AND w.status IS 'active',
                j.state='reserved' AND n.job IS NULL
         FROM jobs j LEFT JOIN participants p USING(review,seat)
         LEFT JOIN check_material m USING(job) LEFT JOIN native_runs n USING(job)
         LEFT JOIN deliveries d USING(job) LEFT JOIN local_workers w USING(job)
         WHERE j.review=?1 AND (?2 IS NULL OR j.seat=?2) AND j.state!='done' ORDER BY j.rowid")?;
    let mut rows = turns.query(params![id, seat])?;
    let mut added = Vec::new();
    let mut reason = "No fresh client is running. Send the text as the next question.";
    while let Some(row) = rows.next()? {
        if row.get::<_, bool>(1)? {
            reason = "A running session holds this seat. Address it in the next round.";
        } else if row.get::<_, bool>(2)? {
            reason = "This check uses approved material. Prepare a new check with the change.";
        } else if row.get::<_, bool>(3)? {
            let job: String = row.get(0)?;
            crate::event(db, id, "addition", Some(&job), "owner")?;
            db.execute(
                "INSERT INTO additions(seq,job,text) SELECT max(seq),?,? FROM events",
                params![job, text],
            )?;
            added.push(db.last_insert_rowid());
        } else if row.get::<_, bool>(4)? {
            reason = "This is a manual turn. Send the text as the next question.";
        }
    }
    ensure!(!added.is_empty(), "{reason}");
    Ok(added)
}

pub(super) fn record(job: &Value, turn: usize) -> String {
    let mut out = String::new();
    for a in job["additions"].as_array().into_iter().flatten() {
        out += &format!(
            "Owner addition · Turn {turn} · {} · {}\n\n{}\n",
            job["seat"].as_str().unwrap_or_default().to_uppercase(),
            a["state"].as_str().unwrap_or_default(),
            crate::block(&a["text"])
        );
    }
    out
}

#[derive(Debug, Clone, clap::Subcommand, Serialize, Deserialize)]
pub enum Op {
    /// Keep TEXT as the next question of an open room. Nothing is sent.
    Set {
        room: String,
        /// Where the draft came from, for the client to verify (e.g. post id and stamp).
        #[arg(long, default_value = "")]
        origin: String,
        #[arg(last = true)]
        text: String,
    },
    /// The current draft, or an error if it belongs to an earlier answer.
    Show { room: String },
    /// Drop the draft.
    Discard { room: String },
}

pub fn apply(db: &Connection, op: Op, view: &dyn Fn(&str) -> Result<Value>) -> Result<Value> {
    match op {
        Op::Set { room, origin, text } => {
            let v = view(&room)?;
            ensure!(
                matches!(v["phase"].as_str(), Some("open" | "blind")),
                "Corrections are kept only for an open conversation"
            );
            ensure!(
                !text.trim().is_empty() && text.len() <= 8192 && origin.len() <= 512,
                "Write a correction of at most 8192 bytes"
            );
            db.execute(
                "INSERT OR REPLACE INTO corrections(room,text,job,origin) VALUES(?,?,?,?)",
                params![room, text, crate::queue::last(&v), origin],
            )?;
            // The draft is the next question now, not the one that waited.
            crate::queue::withdraw(db, &room)?;
            Ok(json!({"room":room,"job":crate::queue::last(&v),"sent":false}))
        }
        Op::Show { room } => {
            let row: Option<(String, String, String)> = db
                .query_row(
                    "SELECT text,job,origin FROM corrections WHERE room=?",
                    [&room],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((text, job, origin)) = row else {
                return Ok(Value::Null);
            };
            let v = view(&room)?;
            let last = crate::queue::last(&v);
            // An older draft can name a participant's turn after the owner's last one.
            let mut jobs = v["jobs"].as_array().into_iter().flatten().rev();
            let found = jobs.find(|j| j["job"] == job || j["job"] == last);
            if found.is_some_and(|j| j["job"] != job) {
                bail!("The correction belongs to an earlier answer. Write it again");
            }
            Ok(json!({"text":text,"origin":origin}))
        }
        Op::Discard { room } => {
            let n = db.execute("DELETE FROM corrections WHERE room=?", [&room])?;
            Ok(json!({"discarded":n}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_draft_belongs_to_the_last_answer() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        let last = std::cell::RefCell::new(("open", "j1"));
        let asked = std::cell::Cell::new(false);
        let view = |_: &str| -> Result<Value> {
            let (phase, job) = *last.borrow();
            let mut jobs = vec![json!({"job":"j0"}), json!({"job":job})];
            if asked.get() {
                jobs.push(json!({"job":"j9","asked_by":"a"}));
            }
            Ok(json!({"phase":phase,"jobs":jobs}))
        };
        let set = |text: &str| {
            apply(
                &db,
                Op::Set {
                    room: "r".into(),
                    origin: "post:stamp".into(),
                    text: text.into(),
                },
                &view,
            )
        };
        assert_eq!(
            apply(&db, Op::Show { room: "r".into() }, &view)?,
            Value::Null
        );
        set("use the staging data")?;
        // Questions among participants belong to the same round.
        asked.set(true);
        let shown = apply(&db, Op::Show { room: "r".into() }, &view)?;
        assert_eq!(shown["text"], "use the staging data");
        assert_eq!(shown["origin"], "post:stamp");
        // Earlier versions stored the participant's turn.
        db.execute("UPDATE corrections SET job='j9'", [])?;
        let shown = apply(&db, Op::Show { room: "r".into() }, &view)?;
        assert_eq!(shown["text"], "use the staging data");
        assert!(set(" ").is_err());
        db.execute("UPDATE corrections SET job='j1'", [])?;
        *last.borrow_mut() = ("open", "j2");
        assert!(
            apply(&db, Op::Show { room: "r".into() }, &view)
                .unwrap_err()
                .to_string()
                .contains("earlier answer")
        );
        set("again")?;
        apply(&db, Op::Discard { room: "r".into() }, &view)?;
        assert_eq!(
            apply(&db, Op::Show { room: "r".into() }, &view)?,
            Value::Null
        );
        *last.borrow_mut() = ("decided", "j2");
        assert!(set("late").is_err());
        Ok(())
    }
}
