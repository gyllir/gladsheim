//! Review-local ordering is independent of interleaving with other reviews.
use super::*;
use rusqlite::OptionalExtension;

/// Whether the answers of this room were published, also if it was stopped later.
pub fn public(db: &Connection, id: &str) -> Result<bool> {
    db.query_row("SELECT phase IN ('open','decided','superseded')
        OR (phase='stopped' AND (EXISTS(SELECT 1 FROM events WHERE review=?1 AND kind IN ('reveal','partial reveal'))
        OR EXISTS(SELECT 1 FROM jobs JOIN round_turns USING(job) WHERE review=?1))) FROM reviews WHERE id=?1", [id], |r| r.get(0))
        .optional()?.context("unknown room")
}

pub(super) fn read(db: &Connection, id: &str) -> Result<Value> {
    let mut statement = db.prepare(
        "SELECT e.seq,e.kind,e.at,e.job,o.actor,o.version,a.state,
         CASE WHEN ?1 THEN a.text END FROM events e
         LEFT JOIN additions a ON a.seq=e.seq
         LEFT JOIN event_origins o ON o.seq=e.seq WHERE e.review=? ORDER BY e.seq",
    )?;
    let events = statement.query_map(params![public(db, id)?, id], |row| {
        let seq: i64 = row.get(0)?;
        let mut entry = json!({
            "event_id":format!("{id}/{seq}"),
            "review":id,
            "kind":row.get::<_,String>(1)?,
            "at":row.get::<_,i64>(2)?,
            "job":row.get::<_,Option<String>>(3)?,
            "actor":row.get::<_,Option<String>>(4)?.as_deref().unwrap_or("unknown"),
            "version":row.get::<_,Option<i64>>(5)?.unwrap_or(0),
        });
        if let Some(state) = row.get::<_, Option<String>>(6)? {
            entry["state"] = json!(state);
            if let Some(text) = row.get::<_, Option<String>>(7)? {
                entry["text"] = json!(text);
            }
        }
        Ok(entry)
    })?;
    let mut result = Vec::new();
    for row in events {
        let mut entry = row?;
        entry["position"] = json!(result.len() + 1);
        result.push(entry);
    }
    ensure!(!result.is_empty(), "no history for this review");
    Ok(Value::Array(result))
}
