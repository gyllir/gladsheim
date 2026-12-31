//! Owner-only, offline retention. Preserve routing IDs to avoid replay of old sends.
use super::*;
use gladsheim_core::forseti::choices;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(clap::Args)]
pub struct Request {
    /// Room, job, assignment ticket or implementation step.
    reference: String,
    /// Only list local references and external checks, even for an incomplete room.
    #[arg(long,conflicts_with_all=["approve","conversation_days","decision_days","evidence_days"])]
    inventory: bool,
    #[command(flatten)]
    days: Days,
    /// Apply exactly the deletion preview. No scheduling or external calls.
    #[arg(long)]
    approve: Option<String>,
}

#[derive(clap::Args, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
struct Days {
    /// Days to retain messages and private notes. Omit to keep.
    #[arg(long)]
    conversation_days: Option<u32>,
    /// Days to retain decisions and implementation instructions.
    #[arg(long)]
    decision_days: Option<u32>,
    /// Days to retain sources, checks, receipts and private Git copies.
    #[arg(long)]
    evidence_days: Option<u32>,
}

fn policy(home: &Path, days: Days) -> Result<Days> {
    let file = home.join("retention.toml");
    if !file.try_exists()? {
        return Ok(days);
    }
    ensure!(
        days == Days::default(),
        "this home uses retention.toml. No command-line overrides"
    );
    ensure!(
        file.symlink_metadata()?.is_file(),
        "expected regular retention.toml"
    );
    toml::from_str(&fs::read_to_string(file)?)
        .map_err(|_| anyhow::anyhow!("invalid retention.toml"))
}

fn list(db: &Connection, id: &str, sql: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare(sql)?
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Per-job notebook state files (nonce, note paths, digests) of this room (N15).
fn notebook_files(db: &Connection, home: &Path, id: &str) -> Result<Vec<PathBuf>> {
    Ok(list(db, id, "SELECT job FROM jobs WHERE review=?1")?
        .iter()
        .filter_map(|job| crate::knowledge::exchange::session_path(home, job).ok())
        .filter(|f| f.exists())
        .collect())
}

fn inventory(db: &Connection, home: &Path, id: &str) -> Result<Value> {
    let providers=list(db,id,"SELECT provider FROM native_runs JOIN jobs USING(job) WHERE review=?1
      UNION SELECT substr(profile,1,instr(profile,':')-1) FROM work_steps JOIN work_orders USING(ticket) WHERE review=?1")?;
    let mut dispatch = list(
        db,
        id,
        "SELECT j.job||' '||d.status FROM chat_dispatch d JOIN jobs j USING(job) WHERE review=? ORDER BY j.rowid",
    )?;
    // Read-only inventory can run before the first engine start after an upgrade.
    if db.table_exists(None, "work_dispatch")? {
        dispatch.extend(list(db,id,
            "SELECT d.notice||' '||d.status FROM work_dispatch d JOIN work_orders USING(ticket) WHERE review=? ORDER BY d.rowid")?);
    }
    let related = list(
        db,
        id,
        "SELECT review FROM lineage WHERE previous=?1 UNION SELECT previous FROM lineage WHERE review=?1
        UNION SELECT m.review FROM successors s JOIN sent_messages m USING(token) WHERE s.origin=?1 AND m.review IS NOT NULL
        UNION SELECT s.origin FROM successors s JOIN sent_messages m USING(token) WHERE m.review=?1",
    )?;
    let jobs = list(db, id, "SELECT job FROM jobs WHERE review=? ORDER BY rowid")?;
    let assignments = list(
        db,
        id,
        "SELECT ticket||' '||state FROM work_orders WHERE review=? ORDER BY rowid",
    )?;
    let work = list(
        db,
        id,
        "SELECT job||' '||outcome FROM work_steps JOIN work_orders USING(ticket) WHERE review=? ORDER BY work_steps.rowid",
    )?;
    let chat: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_origins WHERE review=?)",
        [id],
        |row| row.get(0),
    )?;
    let note:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM note_grants WHERE review=?1 UNION ALL SELECT 1 FROM note_changes JOIN jobs USING(job) WHERE review=?1)",[id],|row|row.get(0))?;
    let codex = native::codex::homes(home)?
        .iter()
        .filter(|dir| {
            dir.parent()
                .is_some_and(|p| p.file_name() == Some(id.as_ref()))
        })
        .count();
    Ok(
        json!({"codex_homes":codex,"recorded_clients":providers,"chat_binding":chat,"chat_delivery":dispatch,"jobs":jobs,
    "assignments":assignments,"steps":work,"note_activity":note || !notebook_files(db,home,id)?.is_empty(),"related_rooms":related,
    "external":"Unknown retention. Check clients, providers, chat, shared notes, exports and backups separately. See docs/data.md."}),
    )
}

fn files(db: &Connection, id: &str) -> Result<Vec<String>> {
    list(db,id,"SELECT path FROM jobs WHERE review=?1 AND path<>'' UNION
    SELECT path FROM work_steps JOIN work_orders USING(ticket) WHERE review=?1 AND path<>'' ORDER BY path")
}

// Count and verify private workspaces before offering deletion. In particular,
// a database path alone does not grant authority over an arbitrary directory.
fn inspect(db: &Connection, home: &Path, id: &str, path: &Path) -> Result<String> {
    let name = path.to_str().context("non UTF-8 path")?;
    let outside: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE path=?1 AND review!=?2 UNION ALL
        SELECT 1 FROM work_steps JOIN work_orders USING(ticket) WHERE path=?1 AND review!=?2)",
        params![name, id],
        |row| row.get(0),
    )?;
    let implementation: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_steps WHERE path=?)",
        [name],
        |row| row.get(0),
    )?;
    let owned = home.canonicalize()?;
    let root = if implementation {
        owned.join("implementations")
    } else if path.parent() == Some(&owned) {
        // Restored checkouts are in the home, and so are those of later checks.
        owned.clone()
    } else {
        PathBuf::from(
            env::var_os("GLADSHEIM_WORK")
                .context("set GLADSHEIM_WORK to the original workspace root")?,
        )
        .canonicalize()?
    };
    ensure!(
        !outside
            && path.parent() == Some(&root)
            && path.canonicalize()? == path
            && !owned.starts_with(path)
            && path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with("gladsheim-"),
        "shared, missing or unexpected checkout. Inspect the work directory"
    );
    let status = gladsheim_core::rescue_status(path)?;
    let expected:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM jobs JOIN job_inputs USING(job) WHERE path=?1 AND input_sha=?2 UNION ALL
        SELECT 1 FROM work_steps s JOIN work_orders w USING(ticket) WHERE path=?1 AND
        (CASE WHEN role='writer' THEN coalesce(json_extract(w.result,'$.revision'),base) ELSE base END)=?2)",params![name,status["head"].as_str()],|r|r.get(0))?;
    let head = status["head"].as_str().context("missing revision")?;
    ensure!(
        expected && gladsheim_core::verify_checkout(path, head).is_ok(),
        "changed checkout. Inspect and rescue it before deletion"
    );
    archive_tree(path, None)
}

fn scrub(db: &Connection, id: &str, expired: &[&str]) -> Result<()> {
    let mut statements = vec![];
    if expired.contains(&"conversation") {
        statements.extend([
            "UPDATE reviews SET question='[conversation removed]' WHERE id=?",
            "UPDATE jobs SET question='[removed]',answer=CASE WHEN answer IS NOT NULL THEN '[removed]' END WHERE review=?",
            "UPDATE organization SET title=NULL WHERE review=?",
            "UPDATE participants SET label=upper(seat) WHERE review=?",
            "UPDATE attribution SET a='A',b='B' WHERE review=?",
            "UPDATE notes SET body='[removed]' WHERE review=?",
            "DELETE FROM turn_failures WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            // An unsent correction draft is conversation text too (M09).
            "DELETE FROM corrections WHERE room=?",
            "DELETE FROM additions WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "UPDATE voices SET role=NULL WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "UPDATE room_settings SET body=json_object('sources',json_extract(body,'$.sources'),'guide',json_array(),'step',0,'history_start',0) WHERE review=?",
            "UPDATE work_orders SET plan=json_set(plan,'$.instruction','[removed]') WHERE review=?",
        ]);
    }
    for category in ["decision", "evidence"] {
        if !expired.contains(&category) {
            continue;
        }
        let mut points = db.prepare("SELECT num,body FROM kept_points WHERE review=?")?;
        let mut rows = points.query([id])?;
        while let Some(row) = rows.next()? {
            let mut body: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
            // Only read: indexing would add the missing field as null.
            let past = body.get_mut("past").and_then(Value::as_array_mut);
            for record in past.into_iter().flatten() {
                for decision in record["decisions"].as_array_mut().into_iter().flatten() {
                    if category == "decision" {
                        *decision = json!({"verdict":"removed","evidence":decision["evidence"]});
                    } else {
                        decision["evidence"] = json!("[removed]");
                    }
                }
                if category == "evidence" {
                    *record = json!({"review":record["review"],"revision":record["revision"],
                        "version":record["version"],"decisions":record["decisions"]});
                }
            }
            if category == "evidence" {
                let past = body["past"].take();
                body = json!({"number":row.get::<_, i64>(0)?});
                if past.is_array() {
                    body["past"] = past;
                }
            }
            db.execute(
                "UPDATE kept_points SET body=? WHERE review=? AND num=?",
                params![body.to_string(), id, row.get::<_, i64>(0)?],
            )?;
        }
    }
    if expired.contains(&"decision") {
        statements.extend([
            "UPDATE events SET kind=substr(kind,1,instr(kind,' '))||'removed'
             WHERE review=? AND kind GLOB 'P[0-9]* *'
             AND substr(kind,instr(kind,' ')+1) IN ('confirmed','rejected','deferred','fixed')",
            "UPDATE reviews SET decision=NULL WHERE id=?",
            "UPDATE attribution SET details=NULL WHERE review=?",
            "UPDATE point_decisions SET verdict='removed',objection=NULL,revisit=NULL WHERE review=?",
            "DELETE FROM rejected_context WHERE review=?",
            "UPDATE work_orders SET plan=json_set(plan,'$.task','[removed]','$.choices',json_object(),'$.criteria','','$.scope',''),result=json_remove(result,'$.accepted','$.acceptance_reason','$.example.criterion'),state=CASE WHEN state='accepted' THEN 'retired' ELSE state END WHERE review=?",
        ]);
    }
    if expired.contains(&"evidence") {
        // A decision step also holds the owner's answers. Only its quotes are evidence.
        let mut steps =
            db.prepare("SELECT job,question FROM jobs WHERE review=? AND question IS NOT NULL")?;
        let mut rows = steps.query([id])?;
        while let Some(row) = rows.next()? {
            let (job, question): (String, String) = (row.get(0)?, row.get(1)?);
            if choices::is_step(&question) {
                db.execute(
                    "UPDATE jobs SET question=? WHERE job=?",
                    params![choices::past(question, &mut Some(vec![])), job],
                )?;
            }
        }
        statements.extend([
            "UPDATE reviews SET evidence=NULL WHERE id=?",
            "DELETE FROM review_sources WHERE review=?",
            "DELETE FROM review_tests WHERE review=?",
            "DELETE FROM rejected_context WHERE review=?",
            "DELETE FROM source_previews WHERE review=?",
            "DELETE FROM turn_sources WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "DELETE FROM citations WHERE room=?",
            // A turn asked again after a usage limit keeps the same prompt.
            "WITH checks AS (SELECT job,question FROM jobs WHERE review=?1 AND job IN (
                SELECT job FROM point_questions UNION ALL SELECT job FROM reassessments
                UNION ALL SELECT check_job FROM points UNION ALL SELECT job FROM check_material
                    WHERE job NOT IN (SELECT job FROM voices WHERE kind<>'check')))
             UPDATE jobs SET question='[removed]' WHERE review=?1 AND (job IN (SELECT job FROM checks)
                OR job IN (SELECT job FROM repeated) AND question IN (SELECT question FROM checks))",
            "DELETE FROM point_questions WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "DELETE FROM counter_statements WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "UPDATE participants SET owner='local-owner' WHERE review=? AND owner LIKE 'session:%'",
            "UPDATE jobs SET path='' WHERE review=?",
            "UPDATE points SET excerpt='[removed]',question='[removed]' WHERE review=?",
            "UPDATE point_decisions SET evidence='[removed]' WHERE review=?",
            "UPDATE reassessments SET body='{}' WHERE review=?",
            "DELETE FROM point_requests WHERE review=?",
            "UPDATE room_settings SET body=json_set(body,'$.sources',json_array()) WHERE review=?",
            "DELETE FROM note_grants WHERE review=?",
            "DELETE FROM note_changes WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "DELETE FROM note_sessions WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "DELETE FROM provider_limits WHERE review=?",
            "UPDATE native_runs SET session=NULL,usage=NULL WHERE job IN (SELECT job FROM jobs WHERE review=?)",
            "UPDATE work_steps SET path='',session=NULL,usage=NULL WHERE ticket IN (SELECT ticket FROM work_orders WHERE review=?)",
            "UPDATE work_orders SET result=json_set(json_remove(result,'$.checkout','$.history','$.base_test','$.setup','$.answer_stamp','$.awaiting_answer'),'$.message','[evidence removed]'),plan=json_remove(plan,'$.policy') WHERE review=?",
        ]);
    }
    for sql in statements {
        db.execute(sql, [id])?;
    }
    Ok(())
}

#[test]
fn rejected_context_and_dates_expire() -> Result<()> {
    for category in ["evidence", "decision"] {
        let dir = tempfile::tempdir()?;
        let db = gladsheim_core::open(&dir.path().join("state.sqlite3"))?;
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','abc',0,0);
            INSERT INTO jobs(job,review,seat,question) VALUES('j','r','a','text');
            INSERT INTO point_questions VALUES('j',1,1);
            INSERT INTO rejected_context VALUES('r','old claim');
            INSERT INTO attribution VALUES('r','a','b',json_object('revisit','2099-01-15'));
            INSERT INTO point_decisions(review,num,verdict,evidence,revisit) VALUES('r',1,'deferred','reason','2099-02-01');")?;
        scrub(&db, "r", &[category])?;
        assert!(!db.prepare("SELECT 1 FROM rejected_context")?.exists([])?);
        if category == "evidence" {
            assert!(!db.prepare("SELECT 1 FROM point_questions UNION ALL SELECT 1 FROM jobs WHERE question='text'")?.exists([])?);
        }
        if category == "decision" {
            assert!(!db.prepare("SELECT 1 FROM point_decisions WHERE revisit IS NOT NULL UNION ALL SELECT 1 FROM attribution WHERE details IS NOT NULL")?.exists([])?);
        }
    }
    Ok(())
}

#[test]
fn review_tests_expire_with_evidence_and_acceptance_reasons_with_decisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = gladsheim_core::open(&dir.path().join("state.sqlite3"))?;
    db.execute_batch(
        r#"INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','abc',0,0);
           INSERT INTO jobs(job,review) VALUES('j','r');
           INSERT INTO turn_sources VALUES('j','[]');
           INSERT INTO approvals(code,scope,binding,expires) VALUES('c','mm','hash',1);
           INSERT INTO source_previews VALUES('c','r','[]');
           INSERT INTO review_tests VALUES('r','{"output":"test log"}');
           INSERT INTO work_orders(ticket,review,state,plan,stamp,result)
           VALUES('t','r','accepted','{}','s','{"accepted":"def","acceptance_reason":"covered","base_test":{"test_output":"log"},"setup":{"test_output":"log"},"history":[{"answer":"ok"}]}');"#,
    )?;
    let reason = || {
        db.query_row(
            "SELECT result->>'acceptance_reason' FROM work_orders",
            [],
            |row| row.get::<_, Option<String>>(0),
        )
    };
    scrub(&db, "r", &["evidence"])?;
    assert!(
        !db.prepare("SELECT 1 FROM turn_sources UNION SELECT 1 FROM source_previews")?
            .exists([])?
    );
    assert!(!db.prepare("SELECT 1 FROM review_tests")?.exists([])?);
    assert!(!db.prepare("SELECT 1 FROM work_orders WHERE result->'base_test' IS NOT NULL OR result->'setup' IS NOT NULL OR result->'history' IS NOT NULL")?.exists([])?);
    assert_eq!(reason()?.as_deref(), Some("covered"));
    scrub(&db, "r", &["decision"])?;
    assert_eq!(reason()?, None);
    Ok(())
}

#[test]
fn a_retired_assignment_allows_a_new_one() -> Result<()> {
    use gladsheim_core::work::{Command, apply};
    let dir = tempfile::tempdir()?;
    let db = gladsheim_core::open(&dir.path().join("state.sqlite3"))?;
    db.execute_batch(
        r#"INSERT INTO reviews(id,question,revision,remaining,deadline,phase,decision) VALUES('r','q','abc',0,0,'decided','Ship');
           INSERT INTO jobs(job,review,seat,state,question,answer) VALUES('a','r','a','done','q','Fine'),('b','r','b','done','q','Fine');
           INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('t','r','accepted','{}','s','{"accepted":"def"}');"#,
    )?;
    scrub(&db, "r", &["decision"])?;
    let plan = Command::Plan {
        instruction: "Fix it".into(),
        template: None,
        criteria: None,
        direct: true,
        red_green: false,
    };
    assert_eq!(apply(&db, "r", plan, None)?["state"], "draft");
    Ok(())
}

fn resolve(db: &Connection, reference: &str) -> Result<String> {
    let rooms=list(db,reference,"SELECT id FROM reviews WHERE id=?1 UNION SELECT review FROM jobs WHERE job=?1
        UNION SELECT review FROM work_orders WHERE ticket=?1 UNION SELECT review FROM work_steps JOIN work_orders USING(ticket) WHERE job=?1")?;
    let [id] = rooms.as_slice() else {
        bail!("expected one known room, job or assignment")
    };
    Ok(id.clone())
}

/// Display the engine's exact selection. The presentation never computes eligibility.
pub fn show_preview(report: &Value) {
    println!("Retention preview · nothing deleted");
    println!("Room {} · {}", report["room"], report["phase"]);
    if report["outstanding"] == true {
        println!("On hold · unfinished assignment or queued chat delivery.");
    } else if report["eligible"] != true {
        println!("On hold · the room is still open.");
    }
    let delete = report["delete"].as_array().expect("preview categories");
    println!("Periods count from the last recorded activity. No automatic deletion.");
    for (name, label) in [
        ("conversation", "messages and private notes"),
        ("decision", "decisions and instructions"),
        ("evidence", "sources, checks and registered Git copies"),
    ] {
        let action = if delete.iter().any(|item| item == name) {
            "DELETE"
        } else {
            "KEEP"
        };
        let days = match report["policy"][format!("{name}_days")].as_u64() {
            None => "no expiry".to_owned(),
            Some(0) => "immediate".to_owned(),
            Some(1) => "1 day".to_owned(),
            Some(n) => format!("{n} days"),
        };
        println!("{action:6}  {name:12}  {days:12}  {label}");
    }
    if let Some(n) = report["systems"]["codex_homes"].as_u64().filter(|n| *n > 0) {
        let action = if delete.is_empty() { "KEEP" } else { "DELETE" };
        println!("{action} {n} private Codex homes. Sessions can contain all three categories.");
    }
    let removing = delete.iter().any(|item| item == "evidence");
    if removing {
        println!("These copies may contain the only copy of unmerged work.");
    }
    for path in report["checkouts"].as_array().into_iter().flatten() {
        println!(
            "{} checkout {path}",
            if removing { "DELETE" } else { "KEEP" }
        );
    }
    for (kind, key) in [
        ("Related room", "related_rooms"),
        ("Delivery", "chat_delivery"),
        ("Assignment", "assignments"),
    ] {
        for entry in report["systems"][key].as_array().into_iter().flatten() {
            println!("{kind}  {entry}");
        }
    }
    println!(
        "External copies and backups are unaffected. Use --inventory for IDs and related systems."
    );
    if let Some(hash) = report["approve"].as_str() {
        println!(
            "Check holds and backups first. Only to delete the marked data, repeat the same command with\n--approve {hash}"
        );
    } else {
        println!("Nothing eligible for deletion.");
    }
}

impl Request {
    pub fn run(self, home: &Path) -> Result<Value> {
        let _lock = exclusive(home)?;
        let policy = policy(home, self.days)?;
        let file = home.join("state.sqlite3");
        ensure!(
            file.symlink_metadata()?.is_file(),
            "expected local database"
        );
        if self.inventory {
            let db =
                Connection::open_with_flags(&file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let id = resolve(&db, &self.reference)?;
            return Ok(
                json!({"room":id,"systems":inventory(&db,home,&id)?,"checkouts":files(&db,&id)?}),
            );
        }
        let mut db = open(&file)?;
        validate(&db)?;
        steps(&db)?;
        db.pragma_update(None, "secure_delete", "ON")?;
        let busy: i64 = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        ensure!(busy == 0, "database busy");
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let id = &resolve(&tx, &self.reference)?;
        let (phase,last,now):(String,Option<i64>,i64)=tx.query_row("SELECT phase,(SELECT max(t) FROM
        (SELECT max(at) AS t FROM events WHERE review=?1 UNION SELECT max(at) FROM notes WHERE review=?1 UNION SELECT max(changed) FROM work_orders WHERE review=?1)),unixepoch() FROM reviews WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let outstanding:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM work_orders WHERE review=?1 AND state NOT IN ('cancelled','accepted','rehearsed','retired') UNION ALL
        SELECT 1 FROM chat_dispatch JOIN jobs USING(job) WHERE review=?1 AND status='queued')",[id],|r|r.get(0))?;
        let closed = matches!(phase.as_str(), "decided" | "superseded" | "stopped") && !outstanding;
        let mut expired = vec![];
        for (name, days) in [
            ("conversation", policy.conversation_days),
            ("decision", policy.decision_days),
            ("evidence", policy.evidence_days),
        ] {
            if closed
                && let (Some(last), Some(days)) = (last, days)
                && last <= now - i64::from(days) * 86400
            {
                expired.push(name);
            }
        }
        let paths = files(&tx, id)?;
        let mut report = json!({"room":id,"phase":phase,"eligible":closed,"outstanding":outstanding,
            "last_activity":last,"policy":policy,"delete":expired,"checkouts":paths,"systems":inventory(&tx,home,id)?});
        if expired.is_empty() {
            ensure!(
                self.approve.is_none(),
                "nothing eligible, check holds and deadlines"
            );
            return Ok(report);
        }
        let mut trees = vec![];
        if expired.contains(&"evidence") {
            for path in &paths {
                trees.push((
                    PathBuf::from(path),
                    inspect(&tx, home, id, Path::new(path))?,
                ));
            }
        }
        let mut h = Sha256::new();
        io::copy(&mut fs::File::open(&file)?, &mut h)?;
        let token = rounds::digest(&json!([
            home,
            &report,
            &trees,
            format!("{:x}", h.finalize())
        ]))?;
        let Some(approval) = self.approve else {
            report["approve"] = json!(token);
            return Ok(report);
        };
        ensure!(approval == token, "changed data or policy. Preview again");
        let notebooks = if expired.contains(&"evidence") {
            notebook_files(&tx, home, id)?
        } else {
            vec![]
        };
        // A session can contain conversation, decision and evidence together.
        let codex = if report["systems"]["codex_homes"] != 0 {
            Some(
                home.join("codex")
                    .join(uuid::Uuid::parse_str(id)?.to_string()),
            )
        } else {
            None
        };
        scrub(&tx, id, &expired)?;
        let mut moved = Vec::new();
        for (path, digest) in &trees {
            let tmp = path.with_file_name(format!(
                ".expire-{}",
                path.file_name().unwrap().to_string_lossy()
            ));
            ensure!(
                !tmp.try_exists()? && archive_tree(path, None)? == *digest,
                "checkout changed or unfinished removal. Check .expire- directories"
            );
            fs::rename(path, &tmp).context("check .expire- directories before retrying")?;
            moved.push(tmp);
        }
        tx.commit()
            .context("check .expire- directories and database before retrying")?;
        if expired.contains(&"conversation") {
            gladsheim_core::answers::remove(home, id)?;
        }
        if let Some(path) = codex {
            fs::remove_dir_all(&path)
                .with_context(|| format!("database cleared. Inspect {}", path.display()))?;
        }
        for file in notebooks {
            fs::remove_file(&file)
                .with_context(|| format!("database cleared. Remove {}", file.display()))?;
        }
        for path in moved {
            fs::remove_dir_all(&path)
                .with_context(|| format!("database cleared. Inspect {}", path.display()))?;
        }
        db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
            .context("local deletion committed. Check SQLite sidecars")?;
        Ok(
            json!({"room":id,"removed":expired,"checkouts_removed":trees.len(),"external":"not affected"}),
        )
    }
}

#[test]
fn earlier_decisions_outlive_their_evidence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = gladsheim_core::open(&dir.path().join("db"))?;
    db.execute_batch(r#"INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','abc',0,0);
        INSERT INTO kept_points(review,num,body) VALUES('r',1,'{"number":1,"excerpt":"quote",
            "past":[{"review":"old","revision":"def","version":1,"excerpt":"quote","question":"private",
            "decisions":[{"verdict":"deferred","objection":"legal","revisit":"2099-01-15","evidence":"private"}]}]}');"#)?;
    let body = || -> Result<Value> {
        let text: String = db.query_row("SELECT body FROM kept_points", [], |r| r.get(0))?;
        Ok(serde_json::from_str(&text)?)
    };
    scrub(&db, "r", &["evidence"])?;
    assert_eq!(
        body()?,
        json!({"number":1,"past":[{"review":"old","revision":"def","version":1,"decisions":[
            {"verdict":"deferred","objection":"legal","revisit":"2099-01-15","evidence":"[removed]"}]}]})
    );
    scrub(&db, "r", &["decision"])?;
    assert_eq!(
        body()?["past"][0]["decisions"],
        json!([{"verdict":"removed","evidence":"[removed]"}])
    );
    // A point that was never carried has no history. Its room must stay readable.
    db.execute(
        "UPDATE kept_points SET body='{\"number\":1,\"excerpt\":\"quote\"}'",
        [],
    )?;
    scrub(&db, "r", &["decision"])?;
    assert_eq!(body()?, json!({"number":1,"excerpt":"quote"}));
    Ok(())
}

#[test]
fn a_decision_dialogue_outlives_its_evidence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = gladsheim_core::open(&dir.path().join("db"))?;
    let Action::Chat { question, .. } = choices::open("Which date?", 4, None)? else {
        unreachable!()
    };
    let (brief, _) = question.rsplit_once('\n').context("brief")?;
    let step = format!(
        "{brief}\n{}",
        json!({"trail":[{"question":"When?","answer":"In May"}],"sources":[],
            "known":[{"ref":"P1","verdict":"confirmed","question":"private","quote":"private"}]})
    );
    db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','abc',0,0);
        INSERT INTO jobs(job,review,seat,question) VALUES('step','r','Forseti',''),
            ('moderation','r','Forseti 2','Owner focus'),('check','r','Reviewer','private');
        INSERT INTO voices(job,kind,profile) VALUES('step','step','p'),('moderation','moderation','p'),('check','check','p');
        INSERT INTO check_material VALUES('step','argument','x'),('moderation','argument','x'),('check','argument','x');")?;
    db.execute("UPDATE jobs SET question=? WHERE job='step'", [step])?;
    let question = |job: &str| {
        db.query_row("SELECT question FROM jobs WHERE job=?", [job], |r| {
            r.get::<_, String>(0)
        })
    };
    scrub(&db, "r", &["evidence"])?;
    assert!(question("step")?.contains("In May") && !question("step")?.contains("private"));
    assert_eq!(question("moderation")?, "Owner focus");
    assert_eq!(question("check")?, "[removed]");
    scrub(&db, "r", &["conversation"])?;
    assert_eq!(question("step")?, "[removed]");
    Ok(())
}

#[test]
fn recheck_prompt_expires_with_evidence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = gladsheim_core::open(&dir.path().join("db"))?;
    db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','abc',0,0);
        INSERT INTO jobs(job,review,seat,question) VALUES('j','r','a','private'),('k','r','b','conversation'),
            ('first','r','a','private'),('check','r','b','private'),('again','r','b','conversation');
        INSERT INTO repeated VALUES('first'),('again');
        INSERT INTO points VALUES('r',1,'k',NULL,'x','x','check');
        INSERT INTO reassessments VALUES('j','r',1,1,0,'{}');")?;
    scrub(&db, "r", &["evidence"])?;
    assert!(
        !db.prepare("SELECT 1 FROM jobs WHERE question='private'")?
            .exists([])?
    );
    let kept: i64 = db.query_row(
        "SELECT count(*) FROM jobs WHERE question='conversation'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(kept, 2);
    Ok(())
}
