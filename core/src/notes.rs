use super::*;
use rusqlite::OptionalExtension;

fn mode(db: &Connection, id: &str) -> Result<Mode> {
    let value: Option<String> = db
        .query_row("SELECT mode FROM modes WHERE review=?", [id], |r| r.get(0))
        .optional()?;
    Ok(match value {
        Some(s) => serde_json::from_str(&s)?,
        None => Mode::Off,
    })
}
pub(super) fn add(
    db: &Connection,
    id: &str,
    job: Option<&str>,
    kind: &str,
    text: &str,
) -> Result<Value> {
    valid(text)?;
    db.execute(
        "INSERT INTO notes(review,job,kind,body) VALUES(?,?,?,?)",
        params![id, job, kind, text],
    )?;
    Ok(json!({"saved":true,"kind":kind}))
}
pub(super) fn automatic(db: &Connection, id: &str, kind: &str) -> Result<()> {
    if matches!(mode(db, id)?, Mode::Automatic | Mode::Hybrid)
        && matches!(
            kind,
            "pause" | "uncertain" | "reveal" | "partial reveal" | "decision" | "stop"
        )
    {
        let v = state(db, id)?;
        let summary = json!({"at":kind,"phase":v["phase"],"basis":v["basis"],"remaining":v["remaining"],"commit":v["revision"],
          "completed":v["jobs"].as_array().unwrap().iter().filter(|j|j["state"]=="done" && j["omission"].is_null()).count()});
        add(db, id, None, "status", &summary.to_string())?;
    }
    Ok(())
}
pub(super) fn manual(db: &Connection, id: &str, text: &str) -> Result<Value> {
    ensure!(
        matches!(mode(db, id)?, Mode::Manual | Mode::Hybrid),
        "manual checkpoints disabled"
    );
    add(db, id, None, "manual", text)
}
pub(super) fn from_agent(
    db: &Connection,
    job: &str,
    cwd: &Path,
    text: &str,
    proposal: bool,
) -> Result<Value> {
    let (id,path,rev):(String,String,String)=db.query_row("SELECT review,path,input_sha FROM jobs JOIN job_inputs USING(job) JOIN reviews ON id=review WHERE job=? AND state='reserved'",[job],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    enabled(db, &id)?;
    ensure!(Path::new(&path) == cwd, "wrong checkout");
    workspace::verify(cwd, &rev)?;
    ensure!(
        proposal || matches!(mode(db, &id)?, Mode::Agent | Mode::Hybrid),
        "agent checkpoints disabled"
    );
    if proposal {
        // A lost response must not append the same evidence a second time.
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM notes WHERE job=? AND kind='proposal' AND body=?)",
            params![job, text],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(json!({"saved":true,"kind":"proposal","duplicate":true}));
        }
        event(db, &id, "proposal", Some(job), "adapter")?;
    }
    add(
        db,
        &id,
        Some(job),
        if proposal { "proposal" } else { "agent" },
        text,
    )
}
pub(super) fn list(db: &Connection, id: &str) -> Result<Value> {
    let public: bool = db.query_row(
        "SELECT phase IN ('open','decided','superseded') FROM reviews WHERE id=?",
        [id],
        |r| r.get(0),
    )?;
    let mut q = db.prepare(
        "SELECT job,kind,body,at FROM notes WHERE review=? AND (job IS NULL OR ?) ORDER BY seq",
    )?;
    let items=q.query_map(params![id,public],|r|Ok(json!({"job":r.get::<_,Option<String>>(0)?,"kind":r.get::<_,String>(1)?,"text":r.get::<_,String>(2)?,"at":r.get::<_,i64>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"mode":mode(db,id)?,"items":items}))
}

// Keep this projection independent of the number and size of prior messages.
// Receipts refer to local state, never to an external provider's billing.
pub(super) fn progress(db: &Connection, id: &str) -> Result<Value> {
    let mut result=db.query_row(
        "SELECT revision,phase,paused,remaining,deadline FROM reviews WHERE id=?", [id],|r| Ok(json!({
            "revision":r.get::<_,String>(0)?, "phase":r.get::<_,String>(1)?,
            "paused":r.get::<_,bool>(2)?, "remaining":r.get::<_,u64>(3)?, "deadline":r.get::<_,i64>(4)?
        })))?;
    let (seq, step): (i64, String) = db.query_row(
        "SELECT seq,kind FROM events WHERE review=? ORDER BY seq DESC LIMIT 1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // A short comparison handle. It is never accepted as authorization.
    use sha2::{Digest, Sha256};
    let hash = format!("{:x}", Sha256::digest(format!("{id}:{seq}")));
    result["checkpoint"] = json!(&hash[..12]);
    if delivery::testing(db, id)? {
        result["testing"] = json!(true);
        result["deadline"] = Value::Null;
    }
    result["step"] = if result["phase"] == "blind" && step == "proposal" {
        json!("review")
    } else {
        json!(step)
    };
    Ok(result)
}

pub(super) fn status(db: &Connection, job: &str, cwd: &Path) -> Result<Value> {
    let (id, path, state): (String, PathBuf, String) = db.query_row(
        "SELECT review,path,state FROM jobs WHERE job=?",
        [job],
        |r| Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?), r.get(2)?)),
    )?;
    ensure!(path == cwd, "wrong checkout");
    let mut value = progress(db, &id)?;
    // A reviewer can verify its own receipt. Keep other seats' activity private.
    value.as_object_mut().unwrap().remove("step");
    let receipts = db
        .prepare("SELECT body FROM notes WHERE job=? AND kind='proposal' ORDER BY seq")?
        .query_map([job], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    use sha2::{Digest, Sha256};
    value["proposal_sha256"] = json!(
        receipts
            .iter()
            .map(|s| format!("{:x}", Sha256::digest(s.as_bytes())))
            .collect::<Vec<_>>()
    );
    value["state"] = json!(state);
    value["job"] = json!(job);
    Ok(value)
}
