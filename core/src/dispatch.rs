//! A desktop send can only go back to the original, pinned private bridge.
//! A bookmark is not consent. Enqueue only new turns, in their send transaction.
use super::*;
use rusqlite::OptionalExtension;

pub(super) fn origin(db: &Connection, id: &str) -> Result<Option<String>> {
    Ok(db
        .query_row("SELECT scope FROM chat_origins WHERE review=?", [id], |r| {
            r.get(0)
        })
        .optional()?)
}
// A reconnect can acknowledge an existing binding, never create one.
pub(super) fn link_origin(db: &Connection, id: &str, scope: &str) -> Result<Value> {
    ensure!(
        origin(db, id)?.as_deref() == Some(scope),
        "This room has no matching origin. Share from a revealed local preview."
    );
    Ok(json!({"id":id}))
}
pub(super) fn bind(db: &Connection, id: &str, scope: &str) -> Result<Value> {
    ensure!(
        scope.len() == 64 && scope.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid bridge"
    );
    db.execute(
        "INSERT OR IGNORE INTO chat_origins VALUES(?,?)",
        params![id, scope],
    )?;
    ensure!(
        origin(db, id)?.as_deref() == Some(scope),
        "room belongs to another bridge"
    );
    Ok(json!({"id":id}))
}
pub(super) fn enqueue(db: &Connection, id: &str, scope: &str, count: usize) -> Result<()> {
    ensure!(
        origin(db, id)?.as_deref() == Some(scope),
        "chat destination changed"
    );
    let changes=db.execute("INSERT INTO chat_dispatch(job) SELECT job FROM jobs WHERE review=? AND state IN ('ready','waiting') ORDER BY rowid DESC LIMIT ?",params![id,count as i64])?;
    ensure!(changes == count, "missing new chat turns");
    Ok(())
}
pub(super) fn pending(db: &Connection, scope: &str) -> Result<Value> {
    // An older engine also queued private questions.
    db.execute(
        "UPDATE chat_dispatch AS d SET status='held' WHERE status='queued'
         AND NOT EXISTS(SELECT 1 FROM shared_turns WHERE job=d.job)",
        [],
    )?;
    let mut q = db.prepare(
        "SELECT j.review,j.job FROM chat_dispatch d JOIN jobs j USING(job)
        JOIN chat_origins o USING(review) JOIN reviews r ON j.review=r.id
        WHERE o.scope=? AND d.status='queued' AND (j.state='done' OR r.phase='stopped')
        ORDER BY j.rowid LIMIT 50",
    )?;
    let mut jobs = q
        .query_map([scope], |r| {
            Ok(json!({"room":r.get::<_,String>(0)?,"job":r.get::<_,String>(1)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut q = db.prepare(
        "SELECT w.review,d.notice,w.state,o.scope,w.plan,coalesce(w.result,'{}') FROM work_dispatch d
         JOIN work_orders w USING(ticket) LEFT JOIN chat_origins o USING(review)
         WHERE d.scope=? AND d.status='queued' AND w.changed>=unixepoch()-86400
         AND (o.scope=d.scope OR (o.scope IS NULL AND json_extract(w.plan,'$.delegated')=1
              AND json_extract(w.plan,'$.notice_scope')=d.scope))
         ORDER BY w.changed LIMIT 50",
    )?;
    let mut rows = q.query([scope])?;
    while let Some(row) = rows.next()? {
        let room: String = row.get(0)?;
        let notice: String = row.get(1)?;
        let state: String = row.get(2)?;
        let mut item = json!({"notice":notice,"state":state});
        if row.get::<_, Option<String>>(3)?.is_some() {
            let plan = serde_json::from_str(&row.get::<_, String>(4)?)?;
            let result = serde_json::from_str(&row.get::<_, String>(5)?)?;
            item["room"] = json!(room);
            item["assignment"] = work::notice(&plan, &result);
        } else {
            item["local"] = json!(room.chars().take(8).collect::<String>());
        }
        jobs.push(item);
    }
    Ok(json!(jobs))
}
pub(super) fn finish(db: &Connection, scope: &str, job: &str, status: &str) -> Result<Value> {
    ensure!(
        matches!(status, "sent" | "held" | "uncertain" | "queued"),
        "unknown chat status"
    );
    // Reserve a notice as uncertain before posting. Only a confirmed post can clear it,
    // or a refusal by the chat server that proves there is none.
    let changed = if job.starts_with("work-") {
        db.execute(
            // The owner may have settled the assignment meanwhile. Then nothing is left to say.
            "UPDATE work_dispatch SET status=CASE WHEN ?1='queued' AND NOT EXISTS(
                SELECT 1 FROM work_orders w WHERE w.ticket=work_dispatch.ticket
                AND w.state IN ('complete','held','uncertain')) THEN 'held' ELSE ?1 END WHERE notice=?2 AND scope=?3 AND
             ((status='uncertain' AND ?1 IN ('sent','queued')) OR
              (status='queued' AND ?1!='sent' AND EXISTS(
                SELECT 1 FROM work_orders w LEFT JOIN chat_origins o USING(review)
                WHERE w.ticket=work_dispatch.ticket AND changed>=unixepoch()-86400
                AND (o.scope IS NULL OR o.scope=?3))))",
            params![status, job, scope],
        )?
    } else {
        db.execute(
            "UPDATE chat_dispatch SET status=? WHERE job=? AND status='queued'
       AND EXISTS(SELECT 1 FROM jobs JOIN chat_origins USING(review) WHERE job=? AND scope=?)",
            params![status, job, job, scope],
        )?
    };
    ensure!(changed == 1, "no pending delivery for this bridge");
    Ok(json!({"status":status}))
}
pub(super) fn annotate(
    db: &Connection,
    id: &str,
    view: &mut Value,
    jobs: &mut [Value],
) -> Result<()> {
    if let Some(scope) = origin(db, id)? {
        view["mattermost"] = json!(scope);
        let mut q = db.prepare("SELECT status FROM chat_dispatch WHERE job=?")?;
        for j in jobs {
            if let Some(status) = q
                .query_row([j["job"].as_str().context("missing job")?], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
            {
                j["delivery_status"] = json!(status);
            }
        }
    }
    Ok(())
}
