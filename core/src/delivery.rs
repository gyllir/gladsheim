//! Durable handoff for a single integrated adapter. No external I/O inside
//! the reservation transaction. A lost acknowledgement never authorizes a retry.
use super::*;

/// Only persist a known category. A provider diagnostic can contain private text.
pub fn login_required(db: &Connection, job: &str) -> Result<()> {
    record_problem(db, job, "login_required")
}

pub fn sandbox_failed(db: &Connection, job: &str) -> Result<()> {
    record_problem(db, job, "sandbox_failed")
}

pub fn empty_reply(db: &Connection, job: &str) -> Result<()> {
    record_problem(db, job, "empty_reply")
}

pub fn timed_out(db: &Connection, job: &str) -> Result<()> {
    record_problem(db, job, "timed_out")
}

fn record_problem(db: &Connection, job: &str, kind: &str) -> Result<()> {
    if job.starts_with("impl-") {
        return Ok(());
    }
    // Take the write lock first. A read that upgrades while another worker
    // writes fails at once, and the category would be lost.
    let tx = rusqlite::Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let id: String = tx.query_row("SELECT review FROM jobs WHERE job=?", [job], |r| r.get(0))?;
    event(&tx, &id, kind, Some(job), "adapter")?;
    tx.commit()?;
    Ok(())
}

pub struct Ticket {
    job: String,
    adapter: String,
    revision: String,
}

pub trait Adapter {
    fn name(&self) -> &str;
    /// Local capability checks only. Must not start a turn.
    fn ready(&self, job: &str, revision: &str) -> Result<()>;
    /// Return only after a matching start event.
    fn start(&mut self, job: &str, revision: &str) -> Result<()>;
}

pub fn prepare(db: &Connection, job: &str, adapter: &impl Adapter) -> Result<Ticket> {
    let (review,revision,path):(String,String,String)=db.query_row(
        "SELECT id,input_sha,path FROM reviews JOIN jobs ON id=review JOIN job_inputs USING(job) WHERE job=? AND state='ready' AND remaining>0",
        [job],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    enabled(db, &review)?;
    workspace::verify(Path::new(&path), &revision)?;
    adapter.ready(job, &revision)?;
    Ok(Ticket {
        job: job.into(),
        adapter: adapter.name().into(),
        revision,
    })
}

pub fn reserve(db: &mut Connection, t: &Ticket) -> Result<bool> {
    reserve_inner(db, t, None)
}

pub fn reserve_native(db: &mut Connection, t: &Ticket, model: &str, effort: &str) -> Result<bool> {
    reserve_inner(db, t, Some((model, effort)))
}

// One client per seat, and earlier turns first. Only the owner's own turn never waits
// for a question from a participant that nobody has started.
pub(super) fn available(db: &Connection, job: &str) -> Result<()> {
    let busy = db
        .prepare(&format!(
            "SELECT 1 FROM jobs j JOIN jobs o ON o.review=j.review AND o.seat=j.seat
         LEFT JOIN local_workers w ON w.job=o.job
         WHERE j.job=? AND o.job!=j.job AND (w.status IN ('active','unknown')
         OR o.state IN ('queued','reserved','uncertain')
         OR (o.rowid<j.rowid AND o.state IN ('ready','waiting') AND ({}
             OR NOT EXISTS(SELECT 1 FROM events e WHERE e.job=o.job AND e.kind LIKE 'asked by %'))))",
            mention::ASKED
        ))?
        .exists([job])?;
    ensure!(!busy, "Another turn for this seat must finish first.");
    Ok(())
}

fn reserve_inner(db: &mut Connection, t: &Ticket, profile: Option<(&str, &str)>) -> Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (id, phase, path): (String, String, String) = tx.query_row(
        "SELECT id,state,path FROM jobs JOIN job_inputs USING(job) JOIN reviews ON review=id WHERE job=? AND input_sha=?",
        params![t.job, t.revision],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if phase != "ready" {
        return Ok(false);
    }
    enabled(&tx, &id)?;
    if profile.is_some()
        && tx
            .prepare(
                "SELECT 1 FROM participants JOIN jobs USING(review,seat)
         WHERE job=? AND owner LIKE 'session:%'",
            )?
            .exists([&t.job])?
    {
        return Ok(false);
    }
    available(&tx, &t.job)?;
    voice::admit(&tx, &t.job, &t.adapter, profile)?;
    if let Some(expected) = recheck::recipient(&tx, &t.job)? {
        let expected = expected.context("This recheck was approved for a manual turn.")?;
        ensure!(
            profile.is_some_and(
                |(model, effort)| format!("{}:{model}:{effort}", t.adapter) == expected
            ),
            "This recheck needs a fresh client with profile {expected}."
        );
    }
    workspace::verify(Path::new(&path), &t.revision)?;
    ensure!(tx.execute("UPDATE reviews SET remaining=remaining-1 WHERE id=? AND remaining>0 AND deadline>unixepoch()",[&id])?==1,"no remaining budget or time");
    tx.execute("DELETE FROM round_profiles WHERE job=?", [&t.job])?;
    tx.execute("UPDATE jobs SET state='queued' WHERE job=?", [&t.job])?;
    tx.execute(
        "INSERT INTO deliveries VALUES(?,?,?,'pending')",
        params![t.job, t.adapter, t.revision],
    )?;
    if let Some((model, effort)) = profile {
        tx.execute(
            "INSERT INTO native_runs(job,provider,model,effort) VALUES(?,?,?,?)",
            params![t.job, t.adapter, model, effort],
        )?;
    }
    event(&tx, &id, "reserved", Some(&t.job), "engine")?;
    tx.commit()?;
    Ok(true)
}

fn release(tx: &rusqlite::Transaction<'_>, id: &str, job: &str) -> Result<()> {
    tx.execute("DELETE FROM native_runs WHERE job=?", [job])?;
    tx.execute("DELETE FROM deliveries WHERE job=?", [job])?;
    tx.execute("UPDATE jobs SET state='ready' WHERE job=?", [job])?;
    tx.execute("UPDATE reviews SET remaining=remaining+1 WHERE id=?", [id])?;
    event(tx, id, "released_before_start", Some(job), "engine")?;
    Ok(())
}

fn pause(tx: &rusqlite::Transaction<'_>, id: &str) -> Result<()> {
    tx.execute("UPDATE reviews SET paused=1 WHERE id=?", [id])?;
    queue::withdraw(tx, id)
}

/// Preparation was refused before any prompt was sent. The caller gets
/// the reason, so the room stays open.
pub fn release_pending(db: &mut Connection, job: &str) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id: String = tx.query_row(
        "SELECT review FROM jobs j JOIN deliveries d USING(job)
         WHERE job=? AND j.state='queued' AND d.state='pending'",
        [job],
        |r| r.get(0),
    )?;
    release(&tx, &id, job)?;
    tx.commit()?;
    Ok(())
}

pub fn dispatch(db: &mut Connection, job: &str, adapter: &mut impl Adapter) -> Result<String> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (id, revision, status, path): (String, String, String, String) = tx.query_row(
        "SELECT review,d.revision,d.state,path FROM deliveries d JOIN jobs j USING(job)
        JOIN job_inputs USING(job) JOIN reviews r ON j.review=r.id AND d.revision=input_sha WHERE job=? AND adapter=?",
        params![job, adapter.name()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    if status != "pending" {
        return Ok(status);
    }
    if tx
        .prepare(
            "SELECT 1 FROM jobs JOIN native_runs USING(job) JOIN participants USING(review,seat)
         WHERE job=? AND state='queued' AND owner LIKE 'session:%'",
        )?
        .exists([job])?
    {
        release(&tx, &id, job)?;
        tx.commit()?;
        return Ok("released_before_start".into());
    }
    if let Err(error) =
        workspace::verify(Path::new(&path), &revision).and_then(|_| enabled(&tx, &id))
    {
        // The worker still owns this pending handoff. No claim has been
        // committed and no harness call is possible while we hold the lock.
        let local:bool=tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs JOIN native_runs USING(job)
             WHERE job=? AND state='queued' AND provider IN ('claude','codex') AND session IS NULL)",
            [job],|r|r.get(0))?;
        if !local {
            return Err(error);
        }
        release(&tx, &id, job)?;
        pause(&tx, &id)?;
        tx.commit()?;
        return Ok("released_before_start".into());
    }
    ensure!(
        tx.execute(
            "UPDATE jobs SET state='reserved' WHERE job=? AND state='queued'",
            [job]
        )? == 1,
        "invalid dispatch state"
    );
    tx.execute("UPDATE deliveries SET state='claimed' WHERE job=?", [job])?;
    tx.execute(
        "INSERT INTO local_workers(job,status) SELECT job,'active' FROM native_runs WHERE job=?",
        [job],
    )?;
    event(&tx, &id, "claimed", Some(job), "adapter")?;
    tx.commit()?;

    let acknowledged = adapter.start(job, &revision).is_ok();
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let next = if acknowledged { "started" } else { "uncertain" };
    let changed = tx.execute(
        "UPDATE deliveries SET state=? WHERE job=? AND state='claimed'",
        params![next, job],
    )?;
    if changed == 0 {
        return Ok(
            tx.query_row("SELECT state FROM deliveries WHERE job=?", [job], |r| {
                r.get(0)
            })?,
        );
    }
    if !acknowledged {
        tx.execute(
            "UPDATE jobs SET state='uncertain' WHERE job=? AND state='reserved'",
            [job],
        )?;
        pause(&tx, &id)?;
    }
    event(&tx, &id, next, Some(job), "adapter")?;
    tx.commit()?;
    Ok(next.into())
}

/// Call only under the engine's exclusive startup lock. An adapter may
/// already have handed off work to an independent external process.
pub fn recover(db: &mut Connection) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE local_workers SET status=CASE WHEN job IN
         (SELECT job FROM jobs j JOIN deliveries d USING(job)
          WHERE j.state='done' AND j.answer IS NOT NULL AND d.state='done')
         THEN 'finished' ELSE 'unknown' END WHERE status!='finished'",
        [],
    )?;
    // A local worker cannot have called the harness before committing its claim.
    // After exclusive restart there is no worker left for these reservations.
    let pending=tx.prepare(
        "SELECT review,job FROM jobs JOIN deliveries USING(job) LEFT JOIN native_runs USING(job)
         WHERE deliveries.state='pending' AND jobs.state='queued'
         AND adapter IN ('claude','codex') AND native_runs.session IS NULL")?
        .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, job) in pending {
        release(&tx, &id, &job)?;
        pause(&tx, &id)?;
    }
    let affected=tx.prepare("SELECT review,job FROM jobs JOIN deliveries USING(job) WHERE deliveries.state IN ('claimed','started') AND jobs.state='reserved'")?.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, job) in affected {
        tx.execute("UPDATE jobs SET state='uncertain' WHERE job=?", [&job])?;
        tx.execute(
            "UPDATE deliveries SET state='uncertain' WHERE job=?",
            [&job],
        )?;
        pause(&tx, &id)?;
        event(&tx, &id, "uncertain", Some(&job), "engine")?;
    }
    tx.commit()?;
    Ok(())
}
