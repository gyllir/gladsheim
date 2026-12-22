//! A correction drafted while a round runs. It belongs to the room and to the
//! answer that was last started; once a newer answer exists it is stale.
use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

fn last_job(view: &Value) -> String {
    view["jobs"]
        .as_array()
        .and_then(|j| j.last())
        .and_then(|j| j["job"].as_str())
        .unwrap_or_default()
        .to_owned()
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
                params![room, text, last_job(&v), origin],
            )?;
            // The draft is the next question now, not the one that waited.
            crate::queue::withdraw(db, &room)?;
            Ok(json!({"room":room,"job":last_job(&v),"sent":false}))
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
            if job != last_job(&view(&room)?) {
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
        let view = |_: &str| -> Result<Value> {
            let (phase, job) = *last.borrow();
            Ok(json!({"phase":phase,"jobs":[{"job":"j0"},{"job":job}]}))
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
        let shown = apply(&db, Op::Show { room: "r".into() }, &view)?;
        assert_eq!(shown["text"], "use the staging data");
        assert_eq!(shown["origin"], "post:stamp");
        assert!(set(" ").is_err());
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
