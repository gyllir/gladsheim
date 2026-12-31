//! One owner request per room. Consume it before handing anything to a client.
use super::*;
use rusqlite::OptionalExtension;

#[derive(Debug, Default, clap::Args, Serialize, Deserialize)]
pub struct Options {
    /// Spend one more turn a minute after the reported usage limit resets.
    #[arg(long, conflicts_with = "cancel")]
    pub at_reset: bool,
    /// Cancel the scheduled continuation.
    #[arg(long)]
    pub cancel: bool,
}

impl Options {
    pub fn requested(&self) -> bool {
        self.at_reset || self.cancel
    }
}

pub fn request(cmd: &Action) -> Option<(&str, bool, &Options)> {
    let (id, assignment, options) = match cmd {
        Action::ResumeWith { id, reset } => (id, false, reset),
        Action::Work {
            id,
            command: work::Command::ResumeWith(options),
        } => (id, true, options),
        _ => return None,
    };
    options.requested().then_some((id, assignment, options))
}

pub(super) fn annotate(db: &Connection, id: &str, view: &mut Value) -> Result<()> {
    if let Some((raw,local,utc))=db.query_row("SELECT details,datetime(due,'unixepoch','localtime'),datetime(due,'unixepoch') FROM continuations WHERE review=?",
        [id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).optional()? {
        let mut info:Value=serde_json::from_str(&raw)?;
        info.as_object_mut().context("Invalid continuation")?.remove("binding");
        info["local"]=json!(local);
        info["utc"]=json!(utc);
        view["continuation"]=info;
    } else if let Some(kind)=db.query_row("SELECT kind FROM events WHERE review=? AND kind LIKE 'continuation %' ORDER BY seq DESC LIMIT 1",[id],|r|r.get::<_,String>(0)).optional()?
        && let Some(reason)=kind.strip_prefix("continuation dropped: ") {
        view["continuation_reason"]=json!(reason);
    }
    Ok(())
}

pub fn dropped(db: &Connection, id: &str, reason: &str) -> Result<()> {
    event(
        db,
        id,
        &format!("continuation dropped: {reason}"),
        None,
        "engine",
    )
}

pub(super) fn cancel(db: &Connection, id: &str, reason: &str) -> Result<()> {
    if db.execute("DELETE FROM continuations WHERE review=?", [id])? != 0 {
        dropped(db, id, reason)?;
    }
    Ok(())
}

/// Each refused turn of a room with the turn that took its place, oldest first.
/// Before the event existed, a repeat was the next turn for its seat with the same question.
/// A participant can ask that too, after the refused turn began. Its own request tells it apart.
pub(super) fn repeats(db: &Connection, id: &str) -> Result<Vec<(String, String)>> {
    let mut q = db.prepare(
        "SELECT job,next FROM (SELECT j.job AS job,j.rowid AS at,coalesce(
            (SELECT job FROM events WHERE review=j.review AND kind='repeats '||j.job),
            (SELECT n.job FROM jobs n WHERE n.review=j.review AND n.seat=j.seat
                AND n.question=j.question AND n.rowid>j.rowid
             ORDER BY EXISTS(SELECT 1 FROM events e WHERE e.job=n.job AND e.kind LIKE 'asked by %'
                AND e.seq>(SELECT max(seq) FROM events WHERE job=j.job AND kind='reserved')),n.rowid
             LIMIT 1)) AS next
         FROM jobs j JOIN repeated USING(job) WHERE j.review=?) WHERE next IS NOT NULL ORDER BY at",
    )?;
    let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Where a turn in a room's view was first asked: itself, or the refused turn it took over from.
pub(super) fn origin(jobs: &[Value], mut at: usize) -> usize {
    while let Some(old) = jobs[..at]
        .iter()
        .position(|j| j["repeated_by"].is_string() && j["repeated_by"] == jobs[at]["job"])
    {
        at = old;
    }
    at
}

/// The one turn since `start` that a usage limit refused.
fn refused(jobs: &[Value], start: usize) -> Result<&Value> {
    // A later turn on the same seat supersedes its earlier refusal.
    let mut seen = std::collections::BTreeSet::new();
    // A question from a participant that nobody started supersedes nothing.
    let unstarted = |j: &Value| j["state"] == "ready" && j["asked_by"].is_string();
    let mut rejected = jobs[start..]
        .iter()
        .rev()
        .filter(|j| !unstarted(j))
        .filter(|j| seen.insert(j["seat"].as_str()) && j["failure"] == "usage_limit");
    let job = rejected
        .next()
        .context("No current turn rejected by a usage limit")?;
    ensure!(
        rejected.next().is_none(),
        "More than one seat reached a usage limit"
    );
    ensure!(
        job["asked_by"].is_null()
            || !jobs
                .iter()
                .any(|o| o["seat"] == job["seat"] && unstarted(o)),
        "Another question waits for this seat. Start or pass it first"
    );
    Ok(job)
}

/// Whether the owner can schedule a turn, judged from the room's view. `change`
/// checks again.
pub fn possible(view: &Value) -> bool {
    let jobs = view["jobs"].as_array().map_or(&[][..], Vec::as_slice);
    let seats = view["participants"].as_array().map_or(0, Vec::len);
    matches!(view["phase"].as_str(), Some("open" | "blind"))
        && view["paused"] != true
        && view["remaining"].as_i64().is_some_and(|n| n > 0)
        && refused(jobs, limits::round_start(jobs, seats)).is_ok_and(|job| {
            job["limits"].as_array().is_some_and(|limits| {
                limits
                    .iter()
                    .any(|l| l["status"] == "rejected" && l["resets_at"].is_number())
            })
        })
}

fn target(
    db: &Connection,
    id: &str,
    assignment: bool,
    policy: impl Fn(&str) -> Result<Option<Value>>,
) -> Result<(Value, i64)> {
    let view = state(db, id)?;
    ensure!(view["paused"] != true, "Room paused");
    match view["phase"].as_str() {
        Some("open" | "blind") => (),
        Some("decided") if assignment => (),
        Some("decided") => anyhow::bail!("Room decided"),
        _ => anyhow::bail!("Room stopped"),
    }
    let (mut info, profile, deadline, scope) = if assignment {
        let order = work::apply(db, id, work::Command::Status, None)?;
        // The status masks secrets. Compare with the plan as approved.
        let p: Value = serde_json::from_str(&db.query_row(
            "SELECT plan FROM work_orders WHERE ticket=?",
            [order["plan"]["ticket"].as_str()],
            |r| r.get::<_, String>(0),
        )?)?;
        let p = &p;
        let r = &order["result"];
        let job = r["limit_job"]
            .as_str()
            .context("No step held by a usage limit")?;
        ensure!(order["state"] == "held", "Assignment changed");
        let (role,profile,seq):(String,String,i64)=db.query_row(
            "SELECT role,profile,seq FROM work_steps WHERE job=? AND ticket=? AND outcome='held' AND seq=?",
            params![job,p["ticket"].as_str(),r["started"].as_i64()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))
            .context("Assignment changed")?;
        ensure!(
            policy(work::review_base(p).as_str().context("Missing base")?)
                .ok()
                .flatten()
                .as_ref()
                == Some(&p["policy"]),
            "Work permission changed"
        );
        work::verify_state(db, p, order["stamp"].as_str().context("Missing approval")?)?;
        let step = work::next(p, r)
            .context("Assignment budget or step changed")?
            .context("Assignment finished")?;
        ensure!(
            step["profile"] == profile && step["role"] == role && r["next"] == role,
            "Step or profile changed"
        );
        (
            json!({"job":job,"role":role,"step":seq}),
            profile,
            r["deadline"].as_i64(),
            json!([order["stamp"], r]),
        )
    } else {
        let jobs = view["jobs"].as_array().context("Missing turns")?;
        let start = limits::round_start(jobs, participants::count(db, id)?);
        let j = refused(jobs, start)?;
        let job = j["job"].as_str().context("Missing job")?;
        if j["question"].as_str().is_some_and(forseti::turn) {
            forseti::open_seat(db, id, j["seat"].as_str().unwrap_or_default())?;
        }
        // The owner approved the history a commissioned moderator gets. The repeat would read on.
        ensure!(
            !matches!(j["voice"]["kind"].as_str(), Some("moderation" | "step"))
                || !jobs
                    .iter()
                    .rev()
                    .take_while(|later| later["job"] != j["job"])
                    .any(|later| later["shared"] == true && later["answer"].is_string())
                    && !db
                        .prepare(
                            "SELECT 1 FROM events e JOIN jobs s USING(job) WHERE e.review=?1 AND kind='share reply' AND seq>
                             (SELECT max(seq) FROM events WHERE job=?2 AND kind='reserved')
                             AND ?3<=(SELECT count(*) FROM jobs o WHERE o.review=?1 AND o.rowid<s.rowid)",
                        )?
                        .exists(params![id, job, meeting::latest(db, id)?.history_start])?,
            "New replies arrived. Preview the request to the moderator again"
        );
        // An independent second opinion never sees the answer recorded after its start.
        ensure!(
            !discussion::second_review(db, id, job)?
                || !db
                    .prepare(
                        "SELECT 1 FROM jobs a JOIN events own ON own.job=a.job
                         JOIN events started ON started.job=?2
                         WHERE a.review=?1 AND a.answer IS NOT NULL AND a.job<>?2
                         AND own.kind IN ('done','manual_recovery')
                         AND started.kind='reserved' AND started.seq<own.seq",
                    )?
                    .exists([id, job])?,
            "The other agent would read your answer. Ask for a fresh independent opinion in a new room"
        );
        // A blind room hides answers in its view. Check the receipt directly.
        let (revision, unanswered): (String, bool) = db
            .query_row(
                "SELECT input_sha,answer IS NULL FROM jobs JOIN job_inputs USING(job)
             JOIN deliveries d USING(job) WHERE job=? AND input_sha=d.revision AND d.state='done'",
                [job],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .context("Commit changed")?;
        ensure!(
            unanswered && j["state"] == "done" && j["omission"] == "missing",
            "Turn answered or passed"
        );
        ensure!(
            view["remaining"].as_i64().is_some_and(|n| n > 0),
            "No turn budget left. Use extend"
        );
        let setup = meeting::latest(db, id)?;
        let round: Vec<_> = jobs[start..]
            .iter()
            .map(|t| json!([t["job"], t["state"], t["question"], t["omission"]]))
            .collect();
        let scope = json!([
            revision,
            setup,
            round,
            view["launch"]["pair"],
            view["vm"],
            participants::roster(db, id)?,
            j["sources"]
        ]);
        (
            json!({"job":job,"seat":j["seat"]}),
            channel::profile_spec(&j["native"]),
            view["deadline"].as_i64(),
            scope,
        )
    };
    let (provider, model, _) = defaults::parse_profile(&profile)?;
    info["provider"] = json!(provider);
    info["model"] = json!(model);
    info["profile"] = json!(profile);
    info["binding"] = json!(work::digest(&json!([
        view["revision"],
        view["question"],
        view["phase"],
        scope
    ]))?);
    Ok((info, deadline.context("Missing deadline")?))
}

fn check_time(now: i64, due: i64, deadline: i64) -> Result<()> {
    ensure!(
        deadline > due.max(now),
        "Deadline too early. Use extend before scheduling"
    );
    ensure!(now <= due + 6 * 3600, "More than six hours late");
    Ok(())
}

pub fn change(
    db: &mut Connection,
    id: &str,
    assignment: bool,
    options: &Options,
    native: bool,
    policy: impl Fn(&Connection, &str) -> Result<Option<Value>>,
) -> Result<Value> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let armed = tx
        .prepare("SELECT 1 FROM continuations WHERE review=?")?
        .exists([id])?;
    if options.cancel {
        ensure!(armed, "No scheduled continuation");
        cancel(&tx, id, "Cancelled by owner")?;
    } else {
        ensure!(native && options.at_reset, "Native execution disabled");
        ensure!(!armed, "Continuation already scheduled");
        let (info, deadline) = target(&tx, id, assignment, |base| policy(&tx, base))?;
        let (now, due): (i64, Option<i64>) = tx.query_row(
            "SELECT unixepoch(),max(resets_at)+60 FROM provider_limits
             WHERE review=? AND job=? AND status='rejected'",
            params![id, info["job"].as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let due = due.context("No reset time reported")?;
        check_time(now, due, deadline)?;
        tx.execute(
            "INSERT INTO continuations VALUES(?,?,?)",
            params![id, due, info.to_string()],
        )?;
        event(
            &tx,
            id,
            "continuation scheduled",
            info["job"].as_str(),
            "owner",
        )?;
    }
    let mut out = json!({"id":id});
    annotate(&tx, id, &mut out)?;
    tx.commit()?;
    Ok(out)
}

fn repeat(db: &Connection, old: &str) -> Result<String> {
    let job = fresh();
    let args = params![job, old];
    let id: String = db.query_row("SELECT review FROM jobs WHERE job=?", [old], |r| r.get(0))?;
    let asker = mention::asked_by(db, old)?;
    // The owner's turn comes back, and a waiting question gives way to it as to any other.
    if asker.is_none() {
        mention::give_way(db, &id)?;
    }
    db.execute("INSERT INTO jobs(job,review,seat,path,question) SELECT ?,review,seat,path,question FROM jobs WHERE job=?",args)?;
    // Preserve the original audience, material and any recipient restriction.
    for sql in [
        "INSERT INTO direct_replies SELECT ? FROM direct_replies WHERE job=?",
        "INSERT INTO room_replies SELECT ? FROM room_replies WHERE job=?",
        // An opening answer has no record of its own. It is shared as the first turn of
        // its seat, which the repeat no longer is.
        // A private challenge has no record either and stays private.
        "INSERT INTO repeats SELECT ?1 FROM shared_turns WHERE job=?2
            AND NOT EXISTS(SELECT 1 FROM room_replies WHERE job=?2)
            AND NOT EXISTS(SELECT 1 FROM round_turns WHERE job=?2)",
        "INSERT INTO repeated VALUES(?2)",
        "INSERT INTO turn_sources SELECT ?,body FROM turn_sources WHERE job=?",
        "INSERT INTO voices SELECT ?,kind,profile,template,role FROM voices WHERE job=?",
        "INSERT INTO check_material SELECT ?,kind,sha FROM check_material WHERE job=?",
        "INSERT INTO counter_statements SELECT ?,source,paragraph,excerpt FROM counter_statements WHERE job=?",
        "UPDATE points SET check_job=? WHERE check_job=?",
        "UPDATE point_questions SET job=? WHERE job=?",
        "UPDATE amendments SET job=? WHERE job=?",
        "UPDATE reassessments SET job=? WHERE job=?",
        "UPDATE round_turns SET job=? WHERE job=?",
        "INSERT INTO chat_dispatch(job) SELECT ? FROM chat_dispatch WHERE job=?",
    ] {
        db.execute(sql, args)?;
    }
    event(db, &id, &format!("repeats {old}"), Some(&job), "engine")?;
    if let Some(seat) = asker {
        event(db, &id, &format!("asked by {seat}"), Some(&job), "engine")?;
    }
    Ok(job)
}

/// Validate and consume under the same lock as the new turn or queued step.
pub fn check(
    db: &mut Connection,
    id: &str,
    policy: impl Fn(&Connection, &str) -> Result<Option<Value>>,
) -> Result<Option<(String, String)>> {
    let mut tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some((raw, due, now)) = tx
        .query_row(
            "SELECT details,due,unixepoch() FROM continuations WHERE review=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let saved: Value = serde_json::from_str(&raw)?;
    let assignment = saved["step"].is_number();
    let validation =
        target(&tx, id, assignment, |base| policy(&tx, base)).and_then(|(current, deadline)| {
            ensure!(saved["profile"] == current["profile"], "Profile changed");
            ensure!(
                saved == current,
                "Question, commit, profile or turn changed"
            );
            check_time(now, due, deadline)
        });
    let mut launch = None;
    if let Err(e) = validation {
        cancel(&tx, id, &e.to_string())?;
    } else if now >= due {
        tx.execute("DELETE FROM continuations WHERE review=?", [id])?;
        let old = saved["job"].as_str().context("Missing turn")?;
        event(&tx, id, "continuation started", Some(old), "engine")?;
        // Roll back a failed preparation without restoring the owner's request.
        let start = (|| -> Result<_> {
            let step = tx.savepoint()?;
            let run = if assignment {
                // Release just this hold into the normal paused handover.
                ensure!(step.execute("UPDATE work_orders SET state='paused',result=json_remove(result,'$.limit_job')
                    WHERE review=? AND state='held' AND result->>'limit_job'=?",params![id,old])?==1,"Assignment changed");
                work::apply(&step, id, work::Command::Resume, None)?;
                None
            } else {
                Some((
                    repeat(&step, old)?,
                    saved["profile"].as_str().context("Missing profile")?.into(),
                ))
            };
            step.commit()?;
            Ok(run)
        })();
        match start {
            Ok(run) => launch = run,
            Err(e) => dropped(&tx, id, &format!("Could not start: {e}"))?,
        }
    }
    tx.commit()?;
    Ok(launch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limited() -> Result<Connection> {
        let db = open(Path::new(":memory:"))?;
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase)
            VALUES('r','q','v',1,unixepoch()+600,'open');
            INSERT INTO jobs(job,review,seat,path,question,state) VALUES('j','r','a','','q','done');
            INSERT INTO participants VALUES('r','a','seat','A','local-owner');
            INSERT INTO omissions VALUES('j','missing');
            INSERT INTO deliveries VALUES('j','claude','v','done');
            INSERT INTO native_runs(job,provider,model,effort) VALUES('j','claude','fixture','low');
            INSERT INTO turn_failures VALUES('j','claude','here','usage_limit',NULL);
            INSERT INTO provider_limits VALUES('r','j','claude','seven_day','rejected',unixepoch()+200);")?;
        Ok(db)
    }

    fn arm(db: &mut Connection) -> Result<Value> {
        change(
            db,
            "r",
            false,
            &Options {
                at_reset: true,
                cancel: false,
            },
            true,
            |_, _| Ok(None),
        )
    }

    #[test]
    fn changes_drop_the_continuation_before_start() -> Result<()> {
        for (sql, reason) in [
            ("UPDATE reviews SET paused=1", "paused"),
            ("UPDATE reviews SET phase='stopped'", "stopped"),
            ("UPDATE reviews SET phase='decided'", "decided"),
            ("UPDATE reviews SET revision='other'", "Commit"),
            ("UPDATE native_runs SET model='other'", "Profile"),
            ("UPDATE reviews SET question='other'", "Question"),
            ("UPDATE jobs SET question='other'", "Question"),
            ("UPDATE jobs SET answer='answer'", "answered"),
            ("UPDATE omissions SET reason='passed'", "passed"),
            ("UPDATE reviews SET remaining=0", "budget"),
            ("UPDATE reviews SET deadline=unixepoch()+30", "extend"),
            (
                "UPDATE continuations SET due=unixepoch()-21601",
                "six hours",
            ),
        ] {
            let mut db = limited()?;
            arm(&mut db)?;
            db.execute(sql, [])?;
            assert!(check(&mut db, "r", |_, _| Ok(None))?.is_none());
            let view = state(&db, "r")?;
            assert!(view["continuation"].is_null(), "{sql}");
            assert!(
                view["continuation_reason"]
                    .as_str()
                    .unwrap()
                    .contains(reason),
                "{sql}: {}",
                view["continuation_reason"]
            );
        }
        Ok(())
    }

    #[test]
    fn a_repeated_opening_counts_as_the_answer_of_its_seat() -> Result<()> {
        let mut db = limited()?;
        db.execute_batch(
            r#"UPDATE reviews SET phase='blind',remaining=2;
            INSERT INTO jobs(job,review,seat,path,question,state,answer)
                VALUES('k','r','b','','q','done','C1 not met: b
C2 met: b');
            INSERT INTO participants VALUES('r','b','seat-b','B','local-owner');
            INSERT INTO room_settings VALUES('r',0,'{"criteria":"one\ntwo"}');"#,
        )?;
        arm(&mut db)?;
        db.execute("UPDATE continuations SET due=unixepoch()-1", [])?;
        let (new, _) = check(&mut db, "r", |_, _| Ok(None))?.context("no repeat")?;
        db.execute(
            "UPDATE jobs SET state='done',answer='C1 met: a\nC2 met: a' WHERE job=?",
            [&new],
        )?;
        assert!(!state(&db, "r")?.to_string().contains("C1 met"));
        db.execute("UPDATE reviews SET phase='open'", [])?;
        let view = state(&db, "r")?;
        let job = &view["jobs"][2];
        assert_eq!(
            (&job["shared"], &job["repeat"]),
            (&json!(true), &json!(true))
        );
        assert!(job["room_reply"].is_null() && view["jobs"][0]["repeat"].is_null());
        let table = view["criterion_table"].to_string();
        assert!(table.contains("Criterion | A | B"), "{table}");
        assert!(!table.contains("not checked"), "{table}");
        // The limit that led to the repeat is history.
        assert!(view["jobs"][0]["limits"].is_array());
        assert!(view["current_limits"].is_null(), "{view}");
        // Whoever takes the answer along needs its question.
        db.execute("UPDATE jobs SET answer=NULL WHERE job='k'", [])?;
        let view = state(&db, "r")?;
        let sha = view["revision"].as_str().context("no commit")?;
        assert_eq!(recheck::repeated_review(&view, None, None, sha), Some(3));
        let shared = crate::channel::transcript(&view)?;
        assert_eq!(shared.matches("You\n").count(), 1, "{shared}");
        Ok(())
    }

    #[test]
    fn a_repeated_private_challenge_stays_private() -> Result<()> {
        let db = limited()?;
        db.execute_batch(
            "INSERT INTO jobs(job,review,seat,path,question,state)
                SELECT 'p',review,seat,path,'private','uncertain' FROM jobs WHERE job='j';",
        )?;
        let new = repeat(&db, "p")?;
        assert!(
            !db.prepare("SELECT 1 FROM shared_turns WHERE job=?")?
                .exists([&new])?
        );
        let opening = repeat(&db, "j")?;
        assert!(
            db.prepare("SELECT 1 FROM shared_turns WHERE job=?")?
                .exists([&opening])?
        );
        Ok(())
    }

    #[test]
    fn a_repeated_check_keeps_its_points() -> Result<()> {
        let mut db = limited()?;
        db.execute_batch(
            "INSERT INTO direct_replies VALUES('j'); INSERT INTO room_replies VALUES('j');
            INSERT INTO point_questions VALUES('j',1,1);",
        )?;
        event(&db, "r", "asked by b", Some("j"), "engine")?;
        arm(&mut db)?;
        db.execute("UPDATE continuations SET due=unixepoch()-1", [])?;
        let (new, _) = check(&mut db, "r", |_, _| Ok(None))?.context("no repeat")?;
        let job: String = db.query_row("SELECT job FROM point_questions", [], |r| r.get(0))?;
        assert_eq!(job, new);
        assert_eq!(mention::asked_by(&db, &new)?.as_deref(), Some("b"));
        let view = state(&db, "r")?;
        assert_eq!(view["jobs"][1]["room_reply"], true);
        // The limit of the first attempt is settled.
        assert!(view["jobs"][0]["limits"].is_array());
        assert!(view["current_limits"].is_null(), "{view}");
        Ok(())
    }

    /// A asked first and reached the limit, was asked again and answered. B's turn waits.
    fn round() -> Result<(Connection, String)> {
        let db = limited()?;
        db.execute_batch(
            "UPDATE reviews SET remaining=9;
            INSERT INTO participants VALUES('r','b','seat-b','B','local-owner'),('r','c','seat-c','C','local-owner');
            INSERT INTO jobs(job,review,seat,path,question,state) VALUES('k','r','b','','q','waiting'),('l','r','c','','q','waiting');
            INSERT INTO round_turns VALUES('j','j',0,'Round robin'),('k','j',1,'Round robin'),('l','j',2,'Round robin');",
        )?;
        let new = repeat(&db, "j")?;
        db.execute(
            "UPDATE jobs SET state='done',answer='from A' WHERE job=?",
            [&new],
        )?;
        db.execute(
            "UPDATE jobs SET state='done',answer='from B' WHERE job='k'",
            [],
        )?;
        Ok((db, new))
    }

    #[test]
    fn a_round_keeps_its_start_order_and_kind_after_a_repeat() -> Result<()> {
        let (mut db, new) = round()?;
        let rows = discussion::shared_rows(&db, "r", "l", None)?;
        let answers: Vec<_> = rows.iter().map(|r| r["answer"].as_str().unwrap()).collect();
        assert_eq!(answers, ["from A", "from B"]);
        // B went on before A's second attempt. A still speaks first.
        assert!(discussion::shared_rows(&db, "r", &new, None)?.is_empty());
        assert_eq!(
            material::Opening::recorded(&db, "r")?,
            material::Opening::Ordered
        );
        assert_eq!(lineup::from_room(&db, "r")?["git_chat"], true);
        let view = state(&db, "r")?;
        assert!(!guide::incomplete(&view));
        let copy = channel::transcript(&view)?;
        assert_eq!(copy, "You\nq\n\nB\nfrom B\n\nA\nfrom A\n\n");
        let copy = reader::render(&db, view)?;
        assert_eq!(copy.matches("Shared question\n").count(), 1, "{copy}");

        // An earlier round, so that the opening is not the whole room.
        db.execute_batch(
            "UPDATE jobs SET rowid=rowid+100;
            INSERT INTO jobs(rowid,job,review,seat,path,question,state,answer) VALUES
            (1,'x','r','a','','old','done','x'),(2,'y','r','b','','old','done','y'),(3,'z','r','c','','old','done','z');
            UPDATE jobs SET answer=NULL WHERE job='k'; UPDATE jobs SET state='done' WHERE job='l';
            INSERT INTO omissions VALUES('k','missing'),('l','passed');
            INSERT INTO deliveries VALUES('k','claude','v','done');
            INSERT INTO native_runs(job,provider,model,effort) VALUES('k','claude','fixture','low');
            INSERT INTO turn_failures VALUES('k','claude','here','usage_limit',NULL);
            INSERT INTO provider_limits VALUES('r','k','claude','seven_day','rejected',unixepoch()+200);",
        )?;
        let view = state(&db, "r")?;
        assert_eq!(limits::round_start(view["jobs"].as_array().unwrap(), 3), 3);
        assert_eq!(view["current_limits"][0]["job"], "k", "{view}");
        assert_eq!(arm(&mut db)?["continuation"]["job"], "k");
        Ok(())
    }

    #[test]
    fn a_repeat_is_told_apart_from_the_same_question_of_a_participant() -> Result<()> {
        let db = limited()?;
        event(&db, "r", "reserved", Some("j"), "engine")?;
        db.execute(
            "INSERT INTO jobs(job,review,seat,path,question) VALUES('k','r','a','','q')",
            [],
        )?;
        event(&db, "r", "asked by b", Some("k"), "engine")?;
        let new = repeat(&db, "j")?;
        let next = |db: &Connection| -> Result<Value> {
            Ok(state(db, "r")?["jobs"][0]["repeated_by"].clone())
        };
        assert_eq!(next(&db)?, new);
        // An engine before this record left only the turns.
        db.execute(
            "UPDATE events SET kind='older' WHERE kind LIKE 'repeats %'",
            [],
        )?;
        assert_eq!(next(&db)?, new);
        // It moved the record of who asked from the refused turn to the new one.
        db.execute(
            "INSERT INTO events(seq,review,kind,job) VALUES(0,'r','asked by b',?)",
            [&new],
        )?;
        assert_eq!(next(&db)?, new);
        Ok(())
    }

    #[test]
    fn a_round_with_an_answer_is_no_standstill_after_a_failed_repeat() -> Result<()> {
        let (db, new) = round()?;
        db.execute("UPDATE jobs SET answer=NULL WHERE job=?", [&new])?;
        db.execute("INSERT INTO omissions VALUES(?,'missing')", [&new])?;
        db.execute_batch(
            "UPDATE jobs SET state='done' WHERE job='l'; INSERT INTO omissions VALUES('l','passed');",
        )?;
        let brief = forseti::brief(&state(&db, "r")?, None)?;
        assert!(!brief.contains("standstill"), "{brief}");
        Ok(())
    }

    #[test]
    fn the_same_question_in_the_next_round_stands_on_its_own() -> Result<()> {
        let (db, _) = round()?;
        db.execute_batch(
            "UPDATE jobs SET state='done',answer='from C' WHERE job='l';
            INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                ('j2','r','a','','q','done',NULL),('k2','r','b','','q','done','again B'),
                ('l2','r','c','','q','done','again C');
            INSERT INTO omissions VALUES('j2','missing');
            INSERT INTO round_turns VALUES('j2','j2',0,'Round robin'),('k2','j2',1,'Round robin'),('l2','j2',2,'Round robin');",
        )?;
        let new = repeat(&db, "j2")?;
        db.execute(
            "UPDATE jobs SET state='done',answer='again A' WHERE job=?",
            [&new],
        )?;
        let copy = channel::transcript(&state(&db, "r")?)?;
        assert_eq!(
            copy,
            "You\nq\n\nB\nfrom B\n\nC\nfrom C\n\nA\nfrom A\n\n\
             You\nq\n\nB\nagain B\n\nC\nagain C\n\nA\nagain A\n\n"
        );
        Ok(())
    }

    #[test]
    fn a_repeat_does_not_reset_the_exchange_limit() -> Result<()> {
        // The refused turn answers a participant, or it is the owner's own turn.
        for asked in [&["y", "j"][..], &["y", "z"]] {
            let db = limited()?;
            db.execute_batch(
                "UPDATE reviews SET remaining=9; INSERT INTO purposes VALUES('r','chat');
                INSERT INTO participants VALUES('r','b','seat-b','B','local-owner');
                INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                    ('x','r','a','','hello','done','x'),('y','r','b','','first','done','y'),
                    ('z','r','b','','second','done','z');
                INSERT INTO direct_replies SELECT job FROM jobs; INSERT INTO room_replies SELECT job FROM jobs;",
            )?;
            if asked.contains(&"j") {
                db.execute("UPDATE jobs SET rowid=9 WHERE job='j'", [])?;
            }
            for job in asked {
                event(&db, "r", "asked by c", Some(job), "engine")?;
            }
            if asked.contains(&"z") {
                db.execute("UPDATE jobs SET rowid=0 WHERE job='x'", [])?;
            } else {
                db.execute("DELETE FROM room_replies WHERE job='z'", [])?;
                db.execute("DELETE FROM direct_replies WHERE job='z'", [])?;
                db.execute("DELETE FROM jobs WHERE job='z'", [])?;
            }
            let new = repeat(&db, "j")?;
            db.execute(
                "UPDATE jobs SET state='done',answer='A' WHERE job=?",
                [&new],
            )?;
            assert!(mention::deliver(&db, "r", &new, "@B? And now?")?.is_empty());
            // An older engine kept only the event of the new attempt.
            db.execute(
                "UPDATE events SET kind='moved' WHERE job='j' AND kind LIKE 'asked by %'",
                [],
            )?;
            assert!(mention::deliver(&db, "r", &new, "@B? And now?")?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn a_repeated_recheck_shows_only_its_question() -> Result<()> {
        let db = limited()?;
        db.execute("UPDATE jobs SET question='prompt with SUPPLEMENT'", [])?;
        let new = repeat(&db, "j")?;
        let mut view = state(&db, "r")?;
        view["points"] = json!([{"number":1,"check_job":new,"version":2,
            "basis":{"question":"Does it hold?"}}]);
        assert_eq!(
            followup(&view, &view["jobs"][0]),
            "P1 · assessment 2 · Does it hold?"
        );
        Ok(())
    }

    #[test]
    fn a_moderator_is_asked_again_only_as_approved() -> Result<()> {
        let mut db = limited()?;
        db.execute("UPDATE jobs SET question=? WHERE job='j'", [forseti::TURN])?;
        db.execute_batch(
            "INSERT INTO direct_replies VALUES('j'); INSERT INTO room_replies VALUES('j');
            UPDATE participants SET owner='session:0';",
        )?;
        assert!(arm(&mut db).unwrap_err().to_string().contains("session"));
        db.execute("UPDATE participants SET owner='local-owner'", [])?;
        // The commissioned moderator got a preview of the history. A report came in since.
        db.execute_batch(
            "UPDATE jobs SET seat='forseti1'; INSERT INTO voices VALUES('j','moderation','claude:fixture:low',NULL,NULL);
            INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES('k','r','a','','Reported','done','news');
            INSERT INTO direct_replies VALUES('k');",
        )?;
        event(&db, "r", "asked by a", Some("k"), "owner")?;
        db.execute("INSERT INTO room_replies VALUES('k')", [])?;
        assert!(arm(&mut db).unwrap_err().to_string().contains("Preview"));
        db.execute("DELETE FROM room_replies WHERE job='k'", [])?;
        assert_eq!(arm(&mut db)?["continuation"]["job"], "j");
        db.execute("DELETE FROM continuations", [])?;
        // An older private exchange was shared since.
        db.execute_batch(
            "UPDATE jobs SET rowid=-1 WHERE job='k'; UPDATE reviews SET deadline=unixepoch()+600;",
        )?;
        event(&db, "r", "reserved", Some("j"), "owner")?;
        apply(&mut db, Action::ShareReply { job: "k".into() })?;
        assert!(arm(&mut db).unwrap_err().to_string().contains("Preview"));
        // One from before the selected history never reaches the moderator.
        db.execute(
            r#"INSERT INTO room_settings VALUES('r',0,'{"history_start":1}')"#,
            [],
        )?;
        assert_eq!(arm(&mut db)?["continuation"]["job"], "j");
        Ok(())
    }

    #[test]
    fn a_repeated_second_opinion_is_still_a_review() -> Result<()> {
        let db = limited()?;
        db.execute_batch(
            "INSERT INTO jobs(rowid,job,review,seat,path,question,state) VALUES(-1,'own','r','b','','q','done');
             INSERT INTO participants VALUES('r','b','seat-b','B','session:0');
             INSERT INTO omissions VALUES('own','passed');
             INSERT INTO round_turns VALUES('own','own',0,'Together'),('j','own',1,'Together');
             INSERT INTO sent_messages VALUES('second-code','x','r');",
        )?;
        let again = repeat(&db, &repeat(&db, "j")?)?;
        let prompt = discussion::prompt(&db, Path::new(""), "r", &again, "v", Some("q"), "q")?;
        assert!(prompt.contains(points::FORM), "{prompt}");
        db.execute(
            "UPDATE jobs SET state='done',answer='x' WHERE job=?",
            [&again],
        )?;
        db.execute("UPDATE jobs SET state='done' WHERE state='ready'", [])?;
        let view = state(&db, "r")?;
        assert!(view["jobs"][3]["coverage"].is_object(), "{}", view["jobs"]);
        Ok(())
    }

    #[test]
    fn an_unstarted_question_leaves_the_refusal_open() -> Result<()> {
        let mut db = limited()?;
        db.execute(
            "INSERT INTO jobs(job,review,seat,path,question) VALUES('k','r','a','','more?')",
            [],
        )?;
        event(&db, "r", "asked by b", Some("k"), "engine")?;
        assert_eq!(arm(&mut db)?["continuation"]["job"], "j");
        change(
            &mut db,
            "r",
            false,
            &Options {
                at_reset: false,
                cancel: true,
            },
            true,
            |_, _| Ok(None),
        )?;
        event(&db, "r", "asked by b", Some("j"), "engine")?;
        assert!(arm(&mut db).unwrap_err().to_string().contains("waits"));
        Ok(())
    }

    #[test]
    fn the_owners_turn_comes_back_before_a_waiting_question() -> Result<()> {
        let mut db = limited()?;
        db.execute(
            "INSERT INTO jobs(job,review,seat,path,question) VALUES('k','r','a','','more?')",
            [],
        )?;
        event(&db, "r", "asked by b", Some("k"), "engine")?;
        arm(&mut db)?;
        db.execute("UPDATE continuations SET due=unixepoch()-1", [])?;
        let (new, _) = check(&mut db, "r", |_, _| Ok(None))?.context("no repeat")?;
        let ready = "SELECT group_concat(job) FROM jobs WHERE state='ready'";
        let ready: String = db.query_row(ready, [], |r| r.get(0))?;
        assert_eq!(ready, new);
        assert_eq!(state(&db, "r")?["jobs"][1]["omission"], "passed");
        Ok(())
    }

    #[test]
    fn a_private_question_is_never_queued_for_the_channel() -> Result<()> {
        for shared in [false, true] {
            let db = limited()?;
            let scope = "0".repeat(64);
            db.execute("INSERT INTO direct_replies VALUES('j')", [])?;
            if shared {
                db.execute("INSERT INTO room_replies VALUES('j')", [])?;
            }
            db.execute("INSERT INTO chat_origins VALUES('r',?)", [&scope])?;
            db.execute("INSERT INTO chat_dispatch(job) VALUES('j')", [])?;
            let queued = |db: &Connection| -> Result<usize> {
                Ok(dispatch::pending(db, &scope)?.as_array().unwrap().len())
            };
            assert_eq!(queued(&db)?, usize::from(shared));
            db.execute("UPDATE chat_dispatch SET status='sent'", [])?;
            repeat(&db, "j")?;
            db.execute("UPDATE jobs SET state='done'", [])?;
            assert_eq!(queued(&db)?, usize::from(shared));
        }
        Ok(())
    }

    #[test]
    fn a_repeated_first_step_can_be_answered() -> Result<()> {
        let db = limited()?;
        let Action::Chat { question, .. } = forseti::choices::open("Which queue?", 3, None)? else {
            unreachable!()
        };
        db.execute("UPDATE jobs SET question=?", [&question])?;
        db.execute(
            "INSERT INTO round_turns VALUES('j','j',0,'Round robin')",
            [],
        )?;
        let new = repeat(&db, "j")?;
        let view = state(&db, "r")?;
        assert_eq!(view["jobs"][1]["job"], new);
        assert_eq!(view["jobs"][1]["forseti"], "step", "{view}");
        Ok(())
    }

    #[test]
    fn an_independent_second_opinion_is_not_repeated_after_the_own_answer() -> Result<()> {
        for (first, refused) in [("j", true), ("own", false)] {
            let mut db = limited()?;
            db.execute_batch(
                "UPDATE jobs SET rowid=2,seat='b';
                INSERT INTO jobs(rowid,job,review,seat,path,question,state,answer)
                    VALUES(1,'own','r','a','','q','done','WITHHELD');
                INSERT INTO participants VALUES('r','b','seat-b','B','local-owner');
                INSERT INTO sent_messages(token,review,digest) VALUES('second-x','r','d');",
            )?;
            for job in [first, if refused { "own" } else { "j" }] {
                let kind = if job == "j" { "reserved" } else { "done" };
                event(&db, "r", kind, Some(job), "owner")?;
            }
            let armed = arm(&mut db);
            assert_eq!(armed.is_err(), refused, "{armed:?}");
        }
        Ok(())
    }

    #[test]
    fn a_repeated_recheck_keeps_its_supplement_out_of_the_reader_copy() -> Result<()> {
        let mut db = limited()?;
        db.execute_batch(
            r#"UPDATE jobs SET question='P1 v2 Additional material: customer 4711';
            INSERT INTO direct_replies VALUES('j'); INSERT INTO room_replies VALUES('j');
            INSERT INTO kept_points VALUES('r',1,'{"number":1,"finding":true,"source":"s","excerpt":"x",
                "question":"Right?","author":"a","revision":"v","supplement":"from an earlier room"}');
            INSERT INTO reassessments VALUES('j','r',1,2,0,'{"question":"Still?","material":"customer 4711"}');"#,
        )?;
        arm(&mut db)?;
        db.execute("UPDATE continuations SET due=unixepoch()-1", [])?;
        check(&mut db, "r", |_, _| Ok(None))?.context("no repeat")?;
        let copy = reader::render(&db, state(&db, "r")?)?;
        assert!(copy.contains("P1 · assessment 2 · Still?"), "{copy}");
        assert!(!copy.contains("customer 4711"), "{copy}");
        // Text chosen in an earlier room is not part of the first assessment here.
        let point = &state(&db, "r")?["points"][0];
        assert_eq!(point["supplement"], "customer 4711");
        assert_eq!(point["past"][0]["basis"]["material"], "");
        Ok(())
    }

    #[test]
    fn unpublished_answers_also_cancel_the_request() -> Result<()> {
        let mut db = limited()?;
        db.execute("UPDATE reviews SET phase='blind'", [])?;
        arm(&mut db)?;
        db.execute("UPDATE jobs SET answer='private'", [])?;
        check(&mut db, "r", |_, _| Ok(None))?;
        let view = state(&db, "r")?;
        assert!(view["continuation"].is_null());
        assert!(!view.to_string().contains("private"));
        Ok(())
    }

    #[test]
    fn only_the_owner_can_schedule_with_time_and_budget() -> Result<()> {
        let mut db = limited()?;
        let cmd = Action::ResumeWith {
            id: "r".into(),
            reset: Options {
                at_reset: true,
                cancel: false,
            },
        };
        assert!(check_actor(Some("j"), &cmd).is_err());
        db.execute("UPDATE reviews SET deadline=unixepoch()+230", [])?;
        assert!(arm(&mut db).unwrap_err().to_string().contains("extend"));
        db.execute(
            "UPDATE reviews SET remaining=0,deadline=unixepoch()+600",
            [],
        )?;
        assert!(arm(&mut db).unwrap_err().to_string().contains("budget"));
        db.execute("UPDATE reviews SET remaining=1", [])?;
        arm(&mut db)?;
        assert!(arm(&mut db).is_err());
        assert!(check(&mut db, "r", |_, _| Ok(None))?.is_none());
        assert!(state(&db, "r")?["continuation"].is_object());
        assert!(check_time(21600, 0, 22000).is_ok());
        Ok(())
    }
}
