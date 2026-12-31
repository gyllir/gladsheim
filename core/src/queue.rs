//! One question may wait for the running round of a room. It belongs to that
//! round: a pause, an interruption, a correction or any other answer drops it.
//! The engine keeps the place, never the text. The surface that queued the
//! message reads it again from its origin before sending.
use super::*;
use rusqlite::OptionalExtension;

#[derive(Debug, Clone, clap::Subcommand, Serialize, Deserialize)]
pub enum Op {
    /// Hold the place behind the running round. Nothing is sent.
    Put {
        room: String,
        /// Where the message is, for the client to read and verify again.
        #[arg(long)]
        origin: String,
    },
    /// Check the waiting message without taking it.
    Peek { room: String },
    /// The waiting message once its round is over, given out exactly once.
    /// `ready` is false if it was dropped. `waiting` while the round still runs,
    /// null if nothing waits.
    Take {
        room: String,
        /// Only take the message checked by the client.
        #[arg(long)]
        origin: Option<String>,
    },
}

pub(super) fn withdraw(db: &Connection, room: &str) -> Result<()> {
    db.execute("UPDATE queued SET dropped=1 WHERE room=?", [room])?;
    Ok(())
}

/// The round's last turn. What participants ask each other belongs to it.
pub(super) fn last(view: &Value) -> &str {
    view["jobs"]
        .as_array()
        .and_then(|j| j.iter().rfind(|j| !j["asked_by"].is_string()))
        .and_then(|j| j["job"].as_str())
        .unwrap_or_default()
}

pub(super) fn apply(
    db: &Connection,
    op: Op,
    view: &dyn Fn(&str) -> Result<Value>,
) -> Result<Value> {
    match &op {
        Op::Put { room, origin } => {
            ensure!(
                (1..=512).contains(&origin.len()) && !origin.chars().any(char::is_control),
                "invalid origin"
            );
            let view = view(room)?;
            let refused = |why: &str| Ok(json!({"queued":false,"reason":why}));
            if view["can"]["queue"] != "ok" {
                return refused(view["can"]["queue"].as_str().unwrap_or("closed"));
            }
            let new = db.execute(
                "INSERT OR IGNORE INTO queued(room,origin,job) VALUES(?,?,?)",
                params![room, origin, last(&view)],
            )?;
            if new == 0 {
                return refused("taken");
            }
            Ok(json!({"queued":true}))
        }
        Op::Peek { room } | Op::Take { room, .. } => {
            let row: Option<(String, String, bool)> = db
                .query_row(
                    "SELECT origin,job,dropped FROM queued WHERE room=?",
                    [room],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((origin, job, dropped)) = row else {
                return Ok(Value::Null);
            };
            if let Op::Take {
                origin: Some(expected),
                ..
            } = &op
                && expected != &origin
            {
                return Ok(json!({"waiting":true}));
            }
            let view = view(room)?;
            let right = view["can"]["ask"].as_str().unwrap_or("closed");
            let unsure = view["jobs"]
                .as_array()
                .is_some_and(|jobs| jobs.iter().any(|j| j["state"] == "uncertain"));
            let current = !dropped && !unsure && last(&view) == job;
            if current && right == "busy" {
                return Ok(json!({"waiting":true}));
            }
            if matches!(op, Op::Take { .. }) {
                db.execute("DELETE FROM queued WHERE room=?", [room])?;
            }
            Ok(json!({"origin":origin,"ready":current && right == "ok"}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_waiting_question_belongs_to_its_round() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        db.execute(
            "INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','x',4,9)",
            [],
        )?;
        let now = std::cell::RefCell::new(("ok", "busy", "j1"));
        let view = |_: &str| -> Result<Value> {
            let (queue, ask, job) = *now.borrow();
            let state = if ask == "lost" { "uncertain" } else { "done" };
            Ok(json!({"can":{"queue":queue,"ask":ask},"jobs":[{"job":"j0"},
                {"job":job,"state":state},{"job":"note","asked_by":"a"}]}))
        };
        let put = |origin: &str| {
            apply(
                &db,
                Op::Put {
                    room: "r".into(),
                    origin: origin.into(),
                },
                &view,
            )
        };
        let take = || {
            apply(
                &db,
                Op::Take {
                    room: "r".into(),
                    origin: None,
                },
                &view,
            )
        };
        let peek = || apply(&db, Op::Peek { room: "r".into() }, &view);
        assert_eq!(take()?, Value::Null);
        assert_eq!(put("first")?["queued"], true);
        assert_eq!(put("second")?["reason"], "taken");
        assert_eq!(take()?, json!({"waiting":true}), "the round still runs");
        *now.borrow_mut() = ("ok", "ok", "j1");
        assert_eq!(peek()?, json!({"origin":"first","ready":true}));
        let other = Op::Take {
            room: "r".into(),
            origin: Some("second".into()),
        };
        assert_eq!(apply(&db, other, &view)?, json!({"waiting":true}));
        assert_eq!(take()?, json!({"origin":"first","ready":true}));
        assert_eq!(take()?, Value::Null, "given out once");
        // Another answer, a withdrawal or a closed room drops it.
        put("late")?;
        *now.borrow_mut() = ("ok", "busy", "j2");
        assert_eq!(take()?, json!({"origin":"late","ready":false}));
        put("paused")?;
        assert_eq!(peek()?, json!({"waiting":true}));
        withdraw(&db, "r")?;
        assert_eq!(take()?, json!({"origin":"paused","ready":false}));
        put("unsure")?;
        *now.borrow_mut() = ("ok", "lost", "j2");
        assert_eq!(take()?, json!({"origin":"unsure","ready":false}));
        *now.borrow_mut() = ("ok", "busy", "j2");
        put("closed")?;
        *now.borrow_mut() = ("budget", "budget", "j2");
        assert_eq!(take()?["ready"], false);
        assert_eq!(put("none left")?["reason"], "budget");
        assert!(put("").is_err());
        Ok(())
    }
}
