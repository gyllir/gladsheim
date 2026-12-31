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

/// Recorded before the VM starts, so a failure can name the right cause.
pub fn in_vm(db: &Connection, job: &str) -> Result<()> {
    record_problem(db, job, "vm")
}

/// A new reservation or claim starts another attempt on the same job.
pub fn ran_in_vm(db: &Connection, job: &str) -> Result<bool> {
    use rusqlite::OptionalExtension;
    Ok(db
        .prepare_cached(
            "SELECT kind='vm' FROM events WHERE job=? AND kind IN ('reserved','claimed','vm')
             ORDER BY seq DESC LIMIT 1",
        )?
        .query_row([job], |row| row.get(0))
        .optional()?
        .unwrap_or(false))
}

/// Whether an attempt in a VM got past creating it, also if the turn ran elsewhere later.
/// Any other end is no proof that the client never got its question: a login can fail
/// after it was read.
pub(super) fn used_vm(db: &Connection, job: &str) -> Result<bool> {
    Ok(db
        .prepare_cached(
            "SELECT 1 FROM events v WHERE job=?1 AND kind='vm' AND coalesce((SELECT kind FROM events
             WHERE job=?1 AND seq>v.seq AND kind IN ('reserved','claimed','vm','sandbox_failed')
             ORDER BY seq LIMIT 1),'')!='sandbox_failed'",
        )?
        .exists([job])?)
}

/// Whether this room's next turns run in a VM. Like the order, the latest event is the setting.
pub fn vm(db: &Connection, id: &str) -> Result<bool> {
    Ok(vm_setting(db, id)?.unwrap_or(false))
}

/// No setting yet is distinct from an explicit request to leave the VM off.
pub fn vm_setting(db: &Connection, id: &str) -> Result<Option<bool>> {
    use rusqlite::OptionalExtension;
    let kind: Option<String> = db
        .query_row(
            "SELECT kind FROM events WHERE review=? AND kind IN ('vm on','vm off') ORDER BY seq DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(kind.map(|k| k == "vm on"))
}

pub(super) fn switch_vm(db: &Connection, id: &str, on: bool) -> Result<()> {
    ensure!(
        db.prepare("SELECT 1 FROM reviews WHERE id=? AND phase IN ('blind','open')")?
            .exists([id])?,
        "review closed"
    );
    if vm_setting(db, id)? != Some(on) {
        event(db, id, if on { "vm on" } else { "vm off" }, None, "owner")?;
    }
    Ok(())
}

pub fn too_large(db: &Connection, job: &str) -> Result<()> {
    record_problem(db, job, "too_large")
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
    in_vm: bool,
    revision: String,
}

pub trait Adapter {
    fn name(&self) -> &str;
    fn in_vm(&self) -> bool {
        false
    }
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
        in_vm: adapter.in_vm(),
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

/// The same rule for a turn in a room's view. A session on the seat answers it instead.
pub fn startable(view: &Value, job: &Value) -> bool {
    let jobs = view["jobs"].as_array().map_or(&[][..], Vec::as_slice);
    let held = view["participants"].as_array().is_some_and(|people| {
        people
            .iter()
            .any(|p| p["seat"] == job["seat"] && p["session"] == true)
    });
    let mut earlier = true;
    !held
        && !jobs.iter().any(|o| {
            if o["job"] == job["job"] {
                earlier = false;
                return false;
            }
            o["seat"] == job["seat"]
                && match o["state"].as_str() {
                    Some("queued" | "reserved" | "uncertain") => true,
                    Some("ready" | "waiting") => {
                        earlier && (job["asked_by"].is_string() || !o["asked_by"].is_string())
                    }
                    _ => false,
                }
        })
}

fn reserve_inner(db: &mut Connection, t: &Ticket, profile: Option<(&str, &str)>) -> Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (id, phase, path): (String, String, String) = tx.query_row(
        "SELECT id,state,path FROM jobs JOIN job_inputs USING(job) JOIN reviews ON review=id WHERE job=? AND input_sha=?",
        params![t.job, t.revision],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    if phase != "ready" || (profile.is_some() && vm(&tx, &id)? != t.in_vm) {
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
    tx.execute("DELETE FROM turn_failures WHERE job=?", [&t.job])?;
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

pub(super) fn ended(db: &Connection, job: &str) -> Result<()> {
    ensure!(
        !db.prepare("SELECT 1 FROM local_workers WHERE job=? AND status!='finished'")?
            .exists([job])?,
        "Wait for the client to end. For an unknown client, verify it ended and run gladsheim recover {job} --ended."
    );
    Ok(())
}

pub(super) fn advance(tx: &Connection, job: &str) -> Result<()> {
    tx.execute("UPDATE jobs SET state='ready' WHERE state='waiting' AND job=(SELECT n.job FROM round_turns t JOIN round_turns n ON t.first_job=n.first_job AND n.position=t.position+1 WHERE t.job=?)",[job])?;
    Ok(())
}

fn release(tx: &rusqlite::Transaction<'_>, id: &str, job: &str) -> Result<()> {
    tx.execute("DELETE FROM native_runs WHERE job=?", [job])?;
    tx.execute("DELETE FROM deliveries WHERE job=?", [job])?;
    tx.execute("UPDATE jobs SET state='ready' WHERE job=?", [job])?;
    tx.execute("UPDATE reviews SET remaining=remaining+1 WHERE id=?", [id])?;
    event(tx, id, "released_before_start", Some(job), "engine")?;
    Ok(())
}

/// A definite client outcome. Other errors still require delivery recovery.
#[derive(Debug)]
pub enum Failure {
    NotSent,
    NoAnswer(&'static str, Option<String>),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotSent => "Prompt not sent",
            Self::NoAnswer(..) => "No answer received",
        })
    }
}

/// Called after the client exits. A stop or withdrawal can win the race.
pub fn failed(db: &mut Connection, job: &str, failure: &Failure) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (id, provider): (String, String) = tx.query_row(
        "SELECT review,provider FROM jobs JOIN native_runs USING(job) JOIN deliveries d USING(job)
         WHERE job=? AND jobs.state='reserved' AND d.state IN ('claimed','started')",
        [job],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let (reason, message) = match failure {
        Failure::NotSent => {
            let reason:String = tx.query_row(
                "SELECT coalesce((SELECT kind FROM events WHERE job=?1 AND kind IN ('login_required','sandbox_failed')
                 AND seq>(SELECT max(seq) FROM events WHERE job=?1 AND kind='claimed') ORDER BY seq DESC LIMIT 1),'start')",
                [job], |r| r.get(0))?;
            tx.execute("DELETE FROM local_workers WHERE job=?", [job])?;
            release(&tx, &id, job)?;
            (
                if reason == "sandbox_failed" {
                    "sandbox".into()
                } else {
                    reason
                },
                None,
            )
        }
        Failure::NoAnswer(reason, text) => {
            tx.execute(
                "UPDATE local_workers SET status='finished' WHERE job=?",
                [job],
            )?;
            tx.execute("UPDATE jobs SET state='done' WHERE job=?", [job])?;
            tx.execute("UPDATE deliveries SET state='done' WHERE job=?", [job])?;
            tx.execute("INSERT INTO omissions VALUES(?,'missing')", [job])?;
            advance(&tx, job)?;
            event(&tx, &id, "no answer", Some(job), "adapter")?;
            ((*reason).to_owned(), text.as_deref())
        }
    };
    tx.execute(
        "INSERT INTO turn_failures VALUES(?,?,?,?,?)",
        params![job, provider, capacity::hostname(), reason, message],
    )?;
    queue::withdraw(&tx, &id)?;
    tx.commit()?;
    Ok(())
}

fn pause(tx: &rusqlite::Transaction<'_>, id: &str) -> Result<()> {
    tx.execute("UPDATE reviews SET paused=1 WHERE id=?", [id])?;
    queue::withdraw(tx, id)
}

pub(super) fn testing(db: &Connection, id: &str) -> Result<bool> {
    Ok(db
        .prepare("SELECT 1 FROM review_tests WHERE review=? AND result->>'running'=1")?
        .exists([id])?)
}

// No client has started while the test runs. Give the owner back every pending turn.
pub(super) fn release_review(tx: &rusqlite::Transaction<'_>, id: &str) -> Result<()> {
    let jobs = tx
        .prepare(
            "SELECT job FROM jobs JOIN deliveries USING(job)
        WHERE review=? AND jobs.state='queued' AND deliveries.state='pending'",
        )?
        .query_map([id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for job in jobs {
        release(tx, id, &job)?;
    }
    Ok(())
}

fn finish_test(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    outcome: Option<(Option<bool>, String, String)>,
) -> Result<()> {
    if !testing(tx, id)? {
        return Ok(());
    }
    let test: Value = serde_json::from_str(&test_result(tx, id)?.context("missing project test")?)?;
    let stopped: bool = tx.query_row(
        "SELECT phase='stopped' FROM reviews WHERE id=?",
        [id],
        |r| r.get(0),
    )?;
    let mut result =
        if let Some((passed, summary, output)) = outcome.filter(|_| enabled(tx, id).is_ok()) {
            // Without a verdict the setup failed and the test never started.
            let step = if passed.is_some() {
                "project test finished"
            } else {
                "project setup failed"
            };
            event(tx, id, step, None, "engine")?;
            json!({"passed":passed,"summary":summary,"output":output})
        } else {
            release_review(tx, id)?;
            if !stopped {
                pause(tx, id)?;
            }
            event(tx, id, "Test did not finish", None, "engine")?;
            json!({"passed":false,"summary":"Test did not finish","output":"","interrupted":true})
        };
    tx.execute(
        "UPDATE reviews SET deadline=unixepoch()+? WHERE id=?",
        params![test["seconds"].as_i64(), id],
    )?;
    result["command"] = test["command"].clone();
    result["minutes"] = test["minutes"].clone();
    if test["setup"].is_array() {
        result["setup"] = test["setup"].clone();
    }
    tx.execute(
        "UPDATE review_tests SET result=? WHERE review=?",
        params![result.to_string(), id],
    )?;
    Ok(())
}

// Pause or stop may reach the room before the first worker does.
pub(super) fn cancel_unclaimed_test(tx: &rusqlite::Transaction<'_>, id: &str) -> Result<()> {
    if tx
        .prepare(
            "SELECT 1 FROM review_tests WHERE review=? AND result->>'running'=1
         AND result->>'claim' IS NULL",
        )?
        .exists([id])?
    {
        finish_test(tx, id, None)?;
    }
    Ok(())
}

/// A worker that cannot finish its test leaves the room paused, just as on restart.
pub fn abandon_test(db: &mut Connection, id: &str) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    finish_test(&tx, id, None)?;
    tx.commit()?;
    Ok(())
}

/// One worker claims the test. The others wait without a transaction.
pub fn review_test(
    db: &mut Connection,
    id: &str,
    job: &str,
    sources: &Path,
) -> Result<Option<String>> {
    ensure!(db.is_autocommit(), "A project test needs its own worker");
    if db.execute(
        "UPDATE review_tests SET result=json_set(result,'$.claim',?2)
        WHERE review=?1 AND result->>'running'=1 AND result->>'claim' IS NULL
        AND EXISTS(SELECT 1 FROM jobs WHERE review=?1 AND job=?2 AND state='queued')",
        params![id, job],
    )? == 1
    {
        let (path, sha, stamp): (String, String, String) = db.query_row(
            "SELECT path,revision,result->>'stamp' FROM jobs JOIN reviews ON jobs.review=id
             JOIN review_tests t ON t.review=id WHERE job=?",
            [job],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let path = Path::new(&path);
        let stop = || enabled(db, id).is_err();
        let run = || -> Result<(Option<bool>, String, String)> {
            let (_, dirs) = workspace::prepare(path, &sha, path.parent(), 1)?;
            // Asked before each command: the owner can withdraw it during a long setup.
            let approved = || match sources::test_preview(sources, db, &sha) {
                Ok(policy) if policy["stamp"] == stamp => Ok(policy),
                Ok(_) => Err("Project test permission changed"),
                Err(_) => Err("Project test permission withdrawn"),
            };
            let refused = |why: &str| Ok((Some(false), why.to_owned(), String::new()));
            let policy = match approved() {
                Ok(policy) => policy,
                Err(why) => return refused(why),
            };
            ensure!(!stop(), "Room paused or stopped");
            if let Some(mut failed) = workspace::setup(dirs[0].path(), &policy, &stop)? {
                let mut text = |key: &str| failed[key].take().as_str().map(String::from);
                return Ok((
                    None,
                    text("tests").unwrap_or_default(),
                    text("test_output").unwrap_or_default(),
                ));
            }
            if let Err(why) = approved() {
                return refused(why);
            }
            let (passed, summary, output) =
                workspace::project_test(dirs[0].path(), &policy, &stop)?;
            Ok((Some(passed), summary, output))
        };
        let outcome = run().unwrap_or_else(|e| {
            (
                Some(false),
                format!("Test could not run. {e}"),
                String::new(),
            )
        });
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        finish_test(&tx, id, Some(outcome))?;
        tx.commit()?;
    }
    while testing(db, id)? {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let result = test_result(db, id)?.context("missing project test")?;
    Ok(
        (serde_json::from_str::<Value>(&result)?["interrupted"] != true)
            .then(|| discussion::test_evidence(&result)),
    )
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
    ensure!(!testing(&tx, &id)?, "Project test running");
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

    let acknowledged = match adapter.start(job, &revision) {
        Ok(()) => true,
        Err(e) if e.is::<Failure>() => return Err(e),
        Err(_) => false,
    };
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
    let unfinished = tx
        .prepare("SELECT review FROM review_tests WHERE result->>'running'=1")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in unfinished {
        finish_test(&tx, &id, None)?;
    }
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
