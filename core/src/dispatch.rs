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
    let mut q = db.prepare(
        "SELECT j.review,j.job FROM chat_dispatch d JOIN jobs j USING(job)
        JOIN chat_origins o USING(review) JOIN reviews r ON j.review=r.id
        WHERE o.scope=? AND d.status='queued' AND (j.state='done' OR r.phase='stopped')
        ORDER BY j.rowid LIMIT 50",
    )?;
    let jobs = q
        .query_map([scope], |r| {
            Ok(json!({"room":r.get::<_,String>(0)?,"job":r.get::<_,String>(1)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!(jobs))
}
pub(super) fn finish(db: &Connection, scope: &str, job: &str, status: &str) -> Result<Value> {
    ensure!(
        matches!(status, "sent" | "held" | "uncertain"),
        "unknown chat status"
    );
    ensure!(
        db.execute(
            "UPDATE chat_dispatch SET status=? WHERE job=? AND status='queued'
       AND EXISTS(SELECT 1 FROM jobs JOIN chat_origins USING(review) WHERE job=? AND scope=?)",
            params![status, job, job, scope]
        )? == 1,
        "no pending delivery for this bridge"
    );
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
