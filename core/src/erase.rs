//! Deleting a conversation removes every row that belongs to it. Two things
//! stay: the send IDs, so an old message is never delivered again, and one
//! `deleted` event, so a late reply learns that the room is gone.
use super::*;

pub(super) fn room(tx: &Connection, id: &str) -> Result<Value> {
    let decided: bool = tx
        .query_row(
            "SELECT decision IS NOT NULL OR evidence IS NOT NULL FROM reviews WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .context("unknown room")?;
    ensure!(
        matches!(discussion::purpose(tx, id)?.as_str(), "chat" | "brainstorm"),
        "Only chats and brainstorms can be deleted. Archive a review instead."
    );
    let kept: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_orders WHERE review=?1)
            OR EXISTS(SELECT 1 FROM lineage WHERE review=?1 OR previous=?1)",
        [id],
        |r| r.get(0),
    )?;
    ensure!(
        !decided && !kept,
        "This room holds a decision or an assignment. Archive it instead."
    );
    let busy: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs j LEFT JOIN local_workers w USING(job)
            LEFT JOIN deliveries d USING(job) WHERE review=? AND
            (j.state NOT IN ('ready','waiting','done','cancelled') OR w.status!='finished'
             OR d.state NOT IN ('done','cancelled','manual_recovery')))",
        [id],
        |r| r.get(0),
    )?;
    ensure!(
        !busy,
        "An answer is still being written or delivery is unresolved. Check the turn before deleting."
    );
    let mut turns = tx.prepare("SELECT job,path FROM jobs WHERE review=?")?;
    let (jobs, mut folders): (Vec<String>, Vec<String>) = turns
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?
        .into_iter()
        .unzip();
    folders.sort();
    folders.dedup();
    let jobs = serde_json::to_string(&jobs)?;
    // References are checked once, at commit: a table this list misses fails the
    // whole deletion instead of leaving half a room behind.
    tx.pragma_update(None, "secure_delete", "ON")?;
    tx.execute_batch("PRAGMA defer_foreign_keys=ON")?;
    tx.execute("UPDATE sent_messages SET review=NULL WHERE review=?", [id])?;
    tx.execute(
        "DELETE FROM event_origins WHERE seq IN (SELECT seq FROM events WHERE review=?)",
        [id],
    )?;
    tx.execute("DELETE FROM events WHERE review=?", [id])?;
    tx.execute("DELETE FROM corrections WHERE room=?", [id])?;
    let mut names = tx.prepare(
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
    )?;
    let tables = names
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // Twice: a table may point at one that points at the room (room_replies).
    for _ in 0..2 {
        for table in &tables {
            let mut links = tx.prepare(&format!("PRAGMA foreign_key_list({table})"))?;
            let links = links
                .query_map([], |r| Ok((r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (target, column) in links {
                match target.as_str() {
                    "reviews" if table != "sent_messages" => {
                        tx.execute(&format!("DELETE FROM {table} WHERE {column}=?"), [id])?;
                    }
                    "jobs" | "direct_replies" => {
                        tx.execute(
                            &format!(
                                "DELETE FROM {table} WHERE {column} IN (SELECT value FROM json_each(?))"
                            ),
                            [&jobs],
                        )?;
                    }
                    _ => {}
                }
            }
        }
    }
    tx.execute("DELETE FROM reviews WHERE id=?", [id])?;
    tx.execute("INSERT INTO events(review,kind) VALUES(?,'deleted')", [id])?;
    tx.execute(
        "INSERT INTO event_origins(seq,actor,version) VALUES(?,'owner',1)",
        [tx.last_insert_rowid()],
    )?;
    Ok(json!({"deleted":id,"folders":folders}))
}

/// The room's private folders hold its opening text. Called after the commit.
/// ponytail: only folders that hold nothing but that text; a project checkout stays
/// for `gladsheim retire`.
pub(super) fn folders(db: &Connection, view: &Value) -> Result<()> {
    if let Some(id) = view["deleted"].as_str()
        && let Ok(room) = Uuid::parse_str(id)
        && let Some(home) = db.path().and_then(|p| Path::new(p).parent())
    {
        answers::remove(home, id)?;
        let root = home.join("codex");
        let path = root.join(room.to_string());
        if root.symlink_metadata().is_ok_and(|m| m.is_dir()) && path.try_exists()? {
            std::fs::remove_dir_all(path)
                .context("Room deleted. Check its private Codex sessions")?;
        }
    }

    for path in view["folders"].as_array().into_iter().flatten() {
        let Some(path) = path.as_str().filter(|p| !p.is_empty()) else {
            continue;
        };
        let plain = std::fs::read_dir(path).is_ok_and(|entries| {
            entries
                .flatten()
                .all(|e| matches!(e.file_name().to_str(), Some(".git" | "BRIEF.md")))
        });
        if plain {
            let _ = std::fs::remove_dir_all(path);
        }
    }
    Ok(())
}

/// The room a command is about, also inside a send.
pub(super) fn target(cmd: &Action) -> Option<String> {
    let v = serde_json::to_value(cmd).ok()?;
    let body = v.as_object()?.values().next()?;
    let body = body
        .get("message")
        .and_then(|m| m.as_object()?.values().next())
        .unwrap_or(body);
    let body = body
        .get("op")
        .and_then(|op| op.as_object()?.values().next())
        .unwrap_or(body);
    body.get("id")
        .or(body.get("room"))?
        .as_str()
        .map(String::from)
}

pub(super) fn gone(db: &Connection, id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM events WHERE review=? AND kind='deleted')",
        [id],
        |r| r.get(0),
    )?)
}
