//! Open human decisions. Reminders belong to one assessment, never to its successors.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    Environment,
    Criterion,
    Scope,
    Defect,
}

impl Cause {
    pub fn route(self) -> (&'static str, &'static str) {
        match self {
            Self::Environment => (
                "Operator",
                "Restore the missing environment. Leave the verdict open.",
            ),
            Self::Criterion => (
                "Requester",
                "Clarify what would count as success before evaluating.",
            ),
            Self::Scope => (
                "Requester",
                "Open a separate request. Keep the agreed scope intact.",
            ),
            Self::Defect => (
                "Implementer",
                "Review the discrepancy against the cited evidence.",
            ),
        }
    }
}

pub(super) fn reasons(db: &Connection, id: &str, n: u64, version: u64) -> Result<Vec<Value>> {
    let mut items = Vec::new();
    let mut q=db.prepare("SELECT kind,reason FROM point_requests WHERE review=? AND num=? AND version=? ORDER BY rowid")?;
    let mut rows = q.query(params![id, n, version])?;
    while let Some(row) = rows.next()? {
        let kind: Cause = serde_json::from_value(json!(row.get::<_, String>(0)?))?;
        let (to, next) = kind.route();
        items.push(json!({"kind":kind,"to":to,"next":next,"reason":row.get::<_,String>(1)?}));
    }
    Ok(items)
}
pub(super) fn describe(entry: &Value, block: fn(&Value) -> String) -> String {
    let mut text = String::new();
    for r in entry["requests"].as_array().into_iter().flatten() {
        text += &format!(
            "Return to {} · {}\n{}\n{}",
            r["to"].as_str().unwrap_or_default(),
            r["kind"].as_str().unwrap_or_default(),
            r["next"].as_str().unwrap_or_default(),
            block(&r["reason"])
        );
    }
    text
}

pub fn guard(view: &Value, p: &Value) -> Result<String> {
    let answer = view["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|j| j["job"] == p["check_job"]);
    let body = serde_json::to_vec(&json!([
        view["id"],
        p,
        answer.map(|j| (&j["state"], &j["answer"]))
    ]))?;
    Ok(format!("{:x}", Sha256::digest(body)))
}

pub(super) fn current(db: &Connection, id: &str, n: usize, expected: &str) -> Result<()> {
    let view = state(db, id)?;
    ensure!(
        guard(&view, points::find(&view, n)?)? == expected,
        "Evidence changed. Open the point again."
    );
    Ok(())
}

pub(super) fn flag(
    db: &Connection,
    id: &str,
    n: usize,
    kind: Cause,
    reason: &str,
    expected: Option<&str>,
) -> Result<Value> {
    valid(reason)?;
    ensure!(reason.len() <= 4096, "keep the reason within 4096 bytes");
    let view = state(db, id)?;
    let p = points::find(&view, n)?;
    ensure!(
        view["phase"] == "open" && matches!(p["status"].as_str(), Some("open" | "deferred")),
        "choose an unresolved point"
    );
    if let Some(key) = expected {
        ensure!(
            guard(&view, p)? == key,
            "Evidence changed. Open the point again."
        )
    }
    let v = p["version"].as_u64().context("missing version")?;
    let reason = reason.trim();
    let new = db.execute(
        "INSERT OR IGNORE INTO point_requests VALUES(?,?,?,?,?)",
        params![id, n, v, json!(kind).as_str(), reason],
    )? == 1;
    if new {
        event(db, id, "point_return", p["check_job"].as_str(), "owner")?;
    }
    let (to, next) = kind.route();
    Ok(
        json!({"id":id,"number":n,"version":v,"kind":kind,"to":to,"next":next,"reason":reason,"duplicate":!new}),
    )
}

pub(super) fn short(s: &Value) -> String {
    let t = s.as_str().unwrap_or_default();
    let mut line = t.chars().take(240).collect::<String>();
    if line.len() < t.len() {
        line.push('…')
    }
    line
}

/// Summarise the latest assessment without copying prior prompts, attachments
/// or evidence into a list of pending decisions.
fn changes(point: &Value) -> Vec<&'static str> {
    let Some(previous) = point["past"].as_array().and_then(|past| past.last()) else {
        return Vec::new();
    };
    let current = recheck::basis(point);
    ["question", "criterion", "material", "commit"]
        .into_iter()
        .filter(|&key| previous["basis"][key] != current[key])
        .collect()
}

pub const INVALID_DATE: &str = "Choose today or a later date, for example 2030-01-15.";

pub(super) fn validate_date(db: &Connection, date: Option<&str>) -> Result<()> {
    if let Some(day) = date {
        let valid: bool = db.query_row(
            "SELECT coalesce(length(?1)=10 AND date(?1,'+0 days')=?1 AND ?1>=date('now','localtime'),0)",
            [day], |r| r.get(0))?;
        ensure!(valid, INVALID_DATE);
    }
    Ok(())
}

// Only the last verdict after the latest recheck can be due.
pub(super) fn due_rooms(db: &Connection) -> Result<Vec<String>> {
    let mut q = db.prepare(
        "SELECT a.review FROM attribution a JOIN reviews r ON r.id=a.review
         WHERE r.phase='decided' AND json_extract(a.details,'$.revisit')<=date('now','localtime')
         UNION
         SELECT d.review FROM point_decisions d JOIN reviews r ON r.id=d.review
         WHERE r.phase='open' AND d.revisit<=date('now','localtime') AND d.verdict='deferred'
         AND d.rowid=(SELECT max(rowid) FROM point_decisions WHERE review=d.review AND num=d.num)
         AND (SELECT count(*) FROM point_decisions WHERE review=d.review AND num=d.num)>
             (SELECT coalesce(max(offset),0) FROM reassessments WHERE review=d.review AND num=d.num) ORDER BY 1")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// A line of a list. Lists can reach a channel, so mask before shortening:
/// half a credential could remain otherwise.
pub(super) fn listed(s: &Value) -> String {
    let text = crate::secrets::Scan::default().redact("list", s.as_str().unwrap_or_default());
    short(&json!(text))
}

pub(super) fn waiting(db: &Connection, id: Option<&str>, after: i64) -> Result<Value> {
    let today: String = db.query_row("SELECT date('now','localtime')", [], |r| r.get(0))?;
    let due = if id.is_none() {
        due_rooms(db)?
    } else {
        Vec::new()
    };
    // Bound the projection even on owners' homes with a long running history.
    let mut rooms = db.prepare(
        "SELECT r.id,w.state,max(0,unixepoch()-w.changed),r.question,r.phase,
                json_extract(a.details,'$.revisit') AS revisit,r.decision
        FROM reviews r LEFT JOIN attribution a ON a.review=r.id LEFT JOIN work_orders w ON w.rowid=(
            SELECT rowid FROM work_orders WHERE review=r.id ORDER BY rowid DESC LIMIT 1)
            AND w.state IN ('draft','held','paused','uncertain','complete')
        WHERE (?1 IS NULL OR id=?1) AND
        (r.phase='open' OR (r.phase='decided' AND (w.ticket IS NOT NULL OR revisit<=?4))
         OR (r.phase='blind' AND r.paused=0 AND EXISTS (SELECT 1 FROM jobs WHERE review=r.id AND answer IS NOT NULL)
             AND NOT EXISTS (SELECT 1 FROM jobs WHERE review=r.id AND (state!='done'
                             OR (answer IS NULL AND job NOT IN (SELECT job FROM omissions))))))
        ORDER BY r.id IN (SELECT value FROM json_each(?3)) DESC, r.rowid LIMIT 26 OFFSET ?2",
    )?;
    let mut age = db.prepare(
        "SELECT max(0,unixepoch()-coalesce(max(at),unixepoch()))
        FROM events WHERE review=?1 AND (kind IN ('created','reveal','partial reveal',?3)
        OR (job=?2 AND kind IN ('done','manual_recovery','pass','voice withdrawn')))",
    )?;
    let mut rows = rooms.query(params![id, after, serde_json::to_string(&due)?, today])?;
    let mut items = Vec::new();
    let mut coverage = Vec::new();
    let mut last = after;
    for _ in 0..25 {
        let Some(row) = rows.next()? else { break };
        last += 1;
        let room: String = row.get(0)?;
        let title = listed(&json!(row.get::<_, String>(3)?));
        if row.get::<_, String>(4)? == "blind" {
            let seconds: i64 = db.query_row(
                "SELECT max(0,unixepoch()-coalesce(max(at),unixepoch())) FROM events
                 WHERE review=? AND kind IN ('done','manual_recovery')",
                [&room],
                |r| r.get(0),
            )?;
            items.push(json!({"id":room,"room":title,"kind":"reveal","with":"me",
                "status":"ready","age":seconds}));
            continue;
        }
        if row.get::<_, String>(4)? == "decided"
            && let Some(day) = row.get::<_, Option<String>>(5)?
            && day <= today
        {
            items.push(json!({"id":room,"room":title,"kind":"decision","with":"me",
                "status":"due","due":true,"revisit":day,"decision":listed(&json!(row.get::<_,String>(6)?)),
                "actions":["show","continue","revisit"]}));
        }
        if let Some(status) = row.get::<_, Option<String>>(1)? {
            items.push(
                json!({"id":room,"room":title,"kind":"assignment","with":"me",
                "status":status,"age":row.get::<_,i64>(2)?}),
            );
        }
        if row.get::<_, String>(4)? != "open" {
            continue;
        }
        let view = state(db, &room)?;
        let jobs = view["jobs"].as_array().context("missing replies")?;
        if id.is_some() {
            for (i, j) in jobs.iter().enumerate() {
                if j["shared"] == true && j["coverage"].is_object() {
                    coverage.push(json!({"turn":i+1,"coverage":j["coverage"],"coverage_text":j["coverage_text"]}));
                }
            }
        }
        let ready = view["paused"] == false && !crate::rights::busy(jobs);
        if jobs.last().is_some_and(|job| job["forseti"] == "step")
            && let Ok(step) = forseti::choices::read(&view, None)
            && step["open"] == true
            && step["question"].is_string()
        {
            let seconds: i64 = age
                .query_row(params![room, step["job"].as_str(), None::<String>], |r| {
                    r.get(0)
                })?;
            items.push(json!({"id":room,"room":title,"kind":"forseti","with":"me",
                "status":step["kind"],"question":listed(&step["question"]),"age":seconds}));
        }
        for p in view["points"].as_array().into_iter().flatten() {
            if !matches!(p["status"].as_str(), Some("open" | "deferred")) {
                continue;
            }
            let mut routes = Vec::new();
            for r in p["requests"].as_array().into_iter().flatten() {
                if !routes.contains(&r["kind"]) {
                    routes.push(r["kind"].clone());
                }
            }
            // Who acts next: the owner unless every return goes to the operator or implementer.
            let with = p["requests"]
                .as_array()
                .filter(|r| !r.is_empty())
                .map(|r| {
                    let to: Vec<&str> = r.iter().filter_map(|x| x["to"].as_str()).collect();
                    if to.contains(&"Requester") {
                        "me"
                    } else if to.contains(&"Operator") {
                        "operator"
                    } else {
                        "implementer"
                    }
                })
                .unwrap_or("me");
            let reason = p["decisions"]
                .as_array()
                .and_then(|d| d.last())
                .map(|d| listed(&d["evidence"]));
            let seconds: i64 = age.query_row(
                params![
                    room,
                    p["check_job"].as_str(),
                    format!("P{} deferred", p["number"])
                ],
                |r| r.get(0),
            )?;
            let question = match p["missing_source"].as_str() {
                Some(source) => format!("Not checkable · missing {source}"),
                None => listed(&p["question"]),
            };
            let mut item = json!({"id":room,"room":title,"number":p["number"],"kind":"point","age":seconds,
                "status":p["status"],"version":p["version"],"question":question,
                "missing_source":p["missing_source"],"claim":listed(&p["excerpt"]),"routes":routes,"reason":reason,"ready":ready,
                "withdrawn":p["withdrawn"]==true,
                "changes":changes(p),"guard":guard(&view,p)?,"with":with});
            if let Some(day) = p["decisions"]
                .as_array()
                .and_then(|d| d.last())
                .and_then(|d| d["revisit"].as_str())
            {
                item["revisit"] = json!(day);
                item["due"] = json!(day <= today.as_str());
            }
            if let Some(note) = p.get("place_note") {
                item["place_note"] = note.clone();
            }
            items.push(item);
        }
    }
    items.sort_by_key(|item| item["due"] != true);
    let next = rows.next()?.is_some().then_some(last);
    let mut result = json!({"items":items,"next":next});
    if !coverage.is_empty() {
        result["coverage"] = json!(coverage);
    }
    Ok(result)
}

// Project only channel fields. Never include a partial answer or a private step.
pub(super) fn board(db: &Connection, rooms: &[String], scope: Option<&str>) -> Result<Value> {
    let mut pending = Vec::new();
    let mut running = Vec::new();
    let mut finished = Vec::new();
    let mut q = db.prepare(
        "SELECT r.id,r.question,r.phase,r.paused,w.state,w.changed,w.result->>'next',
         (SELECT max(at) FROM events WHERE review=r.id AND kind IN ('done','manual_recovery','decision','reveal','partial reveal')
            AND (job IS NULL OR EXISTS(SELECT 1 FROM shared_turns WHERE job=events.job))),
         -- since the round began, also for speakers who were asked again
         (SELECT min(at) FROM events JOIN jobs k USING(job) WHERE k.review=r.id AND kind='reserved' AND k.rowid>=
            (SELECT min(coalesce(f.rowid,j.rowid)) FROM jobs j LEFT JOIN round_turns t ON t.job=j.job
             LEFT JOIN jobs f ON f.job=t.first_job WHERE j.review=r.id AND j.state='reserved'))
         FROM reviews r LEFT JOIN work_orders w ON w.rowid=(
            SELECT max(rowid) FROM work_orders WHERE review=r.id)
         WHERE r.id IN (SELECT value FROM json_each(?1))
         AND (?2 IS NULL OR EXISTS (SELECT 1 FROM chat_origins WHERE review=r.id AND scope=?2))
         ORDER BY r.rowid DESC")?;
    let now: i64 = db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    let mut rows = q.query(params![serde_json::to_string(rooms)?, scope])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        // Mask before shortening, or half a credential could remain.
        let question =
            crate::secrets::Scan::default().redact("question", &row.get::<_, String>(1)?);
        let phase: String = row.get(2)?;
        let order: Option<String> = row.get(4)?;
        let title = question
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(60)
            .collect::<String>();
        let mut item = json!({"id":id,"question":title});
        for w in waiting(db, Some(&id), 0)?["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|w| w["with"] == "me")
        {
            let mut entry = item.clone();
            for key in ["kind", "number", "status", "due"] {
                entry[key] = w[key].clone();
            }
            pending.push(entry);
        }
        let mut done = row.get::<_, Option<i64>>(7)?;
        if matches!(order.as_deref(), Some("running" | "queued")) {
            item["kind"] = json!("assignment");
            item["since"] = json!(row.get::<_, i64>(5)?);
            item["role"] = json!(row.get::<_, Option<String>>(6)?);
            let step = work::running(db, &id)?;
            item["steps"] = step["steps"].clone();
            item["last"] = step["last"].clone();
            running.push(item);
            continue;
        }
        if matches!(phase.as_str(), "open" | "blind") {
            let mut jobs = db.prepare(
                "SELECT job,state,job IN shared_turns FROM jobs WHERE review=? AND state!='done' ORDER BY rowid",
            )?;
            let mut jobs = jobs.query([&id])?;
            let mut busy = false;
            let mut steps = 0;
            while let Some(job) = jobs.next()? {
                busy = true;
                if job.get::<_, String>(1)? == "reserved" && job.get::<_, bool>(2)? {
                    let step = progress::view(&job.get::<_, String>(0)?, phase == "open", false);
                    steps += step["steps"].as_u64().unwrap_or_default();
                    if step["last"].is_string() {
                        item["last"] = step["last"].clone();
                    }
                }
            }
            if busy {
                if !row.get::<_, bool>(3)?
                    && let Some(since) = row.get::<_, Option<i64>>(8)?
                {
                    item["since"] = json!(since);
                    item["steps"] = json!(steps);
                    item["kind"] = json!("round");
                    running.push(item);
                }
                continue;
            }
        }
        if matches!(order.as_deref(), Some("complete" | "accepted")) {
            done = row.get(5)?;
            item["kind"] = json!(order);
        } else if history::public(db, &id)? || phase != "stopped" {
            item["kind"] = json!(phase);
        } else {
            // Stopped before the reveal: there is nothing to read.
            continue;
        }
        if let Some(at) = done.filter(|at| *at >= now - 86400) {
            item["at"] = json!(at);
            finished.push(item);
        }
    }
    pending.sort_by_key(|v| v["due"] != true);
    finished.sort_by_key(|v| std::cmp::Reverse(v["at"].as_i64()));
    finished.truncate(5);
    let mut left: usize = 15;
    let mut more = 0;
    for group in [&mut pending, &mut running, &mut finished] {
        more += group.len().saturating_sub(left);
        group.truncate(left);
        left -= group.len();
    }
    Ok(json!({"waiting":pending,"running":running,"finished":finished,"more":more}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn board_omits_private_progress() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = open(&dir.path().join("db"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase)
            VALUES('room','question','abc',1,0,'open');
            INSERT INTO jobs(job,review,seat,state,answer) VALUES('first','room','a','done','ok'),
                ('shared','room','b','reserved',NULL),('private','room','a','reserved',NULL);
            UPDATE jobs SET question='question',path='';
            INSERT INTO events(review,kind,job) VALUES('room','reserved','private');",
        )?;
        progress::step("shared", "public step");
        progress::step("private", "private step");
        let data = board(&db, &["room".into()], None)?;
        progress::end("private");
        progress::end("shared");
        assert_eq!(data["running"][0]["last"], "public step");
        assert_eq!(data["running"][0]["steps"], 1);
        Ok(())
    }

    #[test]
    fn board_times_follow_the_shared_round() -> Result<()> {
        let db = open(Path::new(":memory:"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',1,0,'open');
             INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                ('a','r','a','','q','done','x'),('b','r','b','','q','done','y'),
                ('p','r','a','','private','done','z');
             INSERT INTO direct_replies VALUES('p');
             INSERT INTO round_turns VALUES('a','a',0,'Order'),('b','a',1,'Order');
             INSERT INTO events(review,kind,job,at) VALUES('r','reserved','a',unixepoch()-200000),
                ('r','done','a',unixepoch()-190000),('r','reserved','b',unixepoch()-190000),
                ('r','done','b',unixepoch()-180000),('r','done','p',unixepoch());",
        )?;
        let shown = || board(&db, &["r".into()], None);
        assert_eq!(shown()?["finished"], json!([]));
        db.execute(
            "UPDATE jobs SET state='reserved',answer=NULL WHERE job='b'",
            [],
        )?;
        let start: i64 = db.query_row("SELECT min(at) FROM events", [], |r| r.get(0))?;
        assert_eq!(shown()?["running"][0]["since"], start);
        // The first speaker was asked again, so another turn holds the place.
        db.execute_batch(
            "INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES('again','r','a','','q','done','x');
             UPDATE round_turns SET job='again' WHERE job='a';",
        )?;
        assert_eq!(shown()?["running"][0]["since"], start);
        // The same for a later speaker who began first.
        db.execute_batch(
            "INSERT INTO jobs(job,review,seat,path,question,state) VALUES('late','r','b','','q','reserved');
             UPDATE jobs SET state='done' WHERE job='b'; UPDATE round_turns SET job='late' WHERE job='b';
             DELETE FROM events WHERE kind='reserved';
             INSERT INTO events(review,kind,job,at) VALUES('r','reserved','b',7),('r','reserved','again',8),
                ('r','reserved','late',9);",
        )?;
        assert_eq!(shown()?["running"][0]["since"], 7);
        Ok(())
    }

    #[test]
    fn a_blind_review_waits_for_its_reveal_once_nothing_is_pending() -> Result<()> {
        let db = open(Path::new(":memory:"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',1,0,'blind');
             INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                ('old','r','a','','q','done',NULL),('new','r','a','','q','reserved',NULL),('b','r','b','','q','done','x');
             INSERT INTO omissions VALUES('old','missing');
             INSERT INTO events(review,kind,job) VALUES('r','done','b');",
        )?;
        let listed =
            || -> Result<usize> { Ok(waiting(&db, None, 0)?["items"].as_array().unwrap().len()) };
        assert_eq!(listed()?, 0);
        db.execute(
            "UPDATE jobs SET state='done',answer='y' WHERE job='new'",
            [],
        )?;
        assert_eq!(listed()?, 1);
        // Resume comes before the reveal.
        db.execute("UPDATE reviews SET paused=1", [])?;
        assert_eq!(listed()?, 0);
        let finished =
            || -> Result<Value> { Ok(board(&db, &["r".into()], None)?["finished"].take()) };
        db.execute("UPDATE reviews SET phase='stopped',paused=0", [])?;
        assert_eq!(finished()?, json!([]));
        event(&db, "r", "reveal", None, "owner")?;
        assert_eq!(finished()?[0]["kind"], "stopped");
        Ok(())
    }

    #[test]
    fn overviews_mask_credentials_in_questions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = open(&dir.path().join("db"))?;
        let secret = "aB3dE6gH9jK2mN5pQ8sT1vW4";
        db.execute(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r',?,'abc',1,0,'blind')",
            [format!("Why does https://app:{secret}@db.example fail?")],
        )?;
        db.execute_batch(
            "INSERT INTO jobs(job,review,seat,state,answer) VALUES('j','r','a','done','x');
             INSERT INTO events(review,kind,job) VALUES('r','done','j');",
        )?;
        let board = board(&db, &["r".into()], None)?.to_string();
        let waiting = waiting(&db, None, 0)?.to_string();
        for text in [board, waiting] {
            assert!(text.contains("Why does https://app:"), "{text}");
            assert!(!text.contains(&secret[..6]), "{text}");
        }
        Ok(())
    }

    #[test]
    fn board_is_scoped_bounded_and_blind() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = open(&dir.path().join("db"))?;
        db.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<19)
            INSERT INTO reviews(id,question,revision,remaining,deadline)
            SELECT i,printf('%070d',i),'abc',1,0 FROM n;
            INSERT INTO jobs(job,review,seat,state,answer) SELECT id,id,'a','done','hidden' FROM reviews;
            INSERT INTO chat_origins SELECT id,'here' FROM reviews WHERE id!='19';
            INSERT INTO events(review,kind,job) SELECT id,'done',id FROM reviews WHERE id!='2';
            UPDATE jobs SET state='reserved',answer=NULL WHERE job='2';
            INSERT INTO events(review,kind,job) VALUES('2','reserved','2');
            UPDATE reviews SET phase='decided',decision='done' WHERE id='1';
            INSERT INTO attribution VALUES('1','a','b',json_object('revisit',date('now','localtime')));")?;
        progress::step("2", "private step");
        let all: Vec<_> = (1..=19).map(|i| i.to_string()).collect();
        let data = board(&db, &all, Some("here"))?;
        assert_eq!(data["waiting"][0]["id"], "1");
        assert_eq!(data["more"], 8);
        let small = board(&db, &all[..8], Some("here"))?;
        progress::end("2");
        assert_eq!(small["running"][0]["steps"], 1);
        assert_eq!(small["running"][0]["question"].as_str().unwrap().len(), 60);
        assert_eq!(small["finished"].as_array().unwrap().len(), 5);
        assert!(!small.to_string().contains("private") && !small.to_string().contains("hidden"));
        db.execute(
            "INSERT INTO work_orders(ticket,review,state,plan,stamp,result)
            VALUES('t','1','running','{}','s',json_object('next','reviewer'))",
            [],
        )?;
        let assignment = board(&db, &all[..1], Some("here"))?;
        assert_eq!(assignment["running"][0]["kind"], "assignment");
        assert_eq!(assignment["running"][0]["role"], "reviewer");
        assert!(assignment["running"][0]["since"].is_number());
        assert_eq!(assignment["finished"], json!([]));
        db.execute("UPDATE events SET at=unixepoch()-86401", [])?;
        assert_eq!(board(&db, &all[..8], None)?["finished"], json!([]));
        Ok(())
    }

    #[test]
    fn old_verdicts_open_without_dates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("db");
        let db = open(&path)?;
        db.execute_batch("DROP TABLE rejected_context;
            ALTER TABLE point_decisions DROP COLUMN revisit;
            INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',1,0,'open');
            INSERT INTO point_decisions VALUES('r',1,'deferred','later',NULL);")?;
        drop(db);
        let db = open(&path)?;
        assert!(
            db.prepare("SELECT 1 FROM point_decisions WHERE revisit IS NULL AND evidence='later'")?
                .exists([])?
        );
        assert!(due_rooms(&db)?.is_empty());
        assert_eq!(points::earlier(&db, "r")?, "");
        Ok(())
    }

    #[test]
    fn due_decisions_are_paged_before_older_rooms() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = open(&dir.path().join("db"))?;
        db.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<26)
            INSERT INTO reviews(id,question,revision,remaining,deadline)
            SELECT i,'q','abc',1,0 FROM n;
            INSERT INTO jobs(job,review,seat,state,answer) SELECT id,id,'a','done','hidden' FROM reviews;
            UPDATE reviews SET phase='decided',decision='done' WHERE id='26';
            INSERT INTO attribution VALUES('26','a','b',json_object('revisit',date('now','localtime')));")?;
        let first = waiting(&db, None, 0)?;
        assert_eq!(first["items"][0]["id"], "26");
        let second = waiting(&db, None, first["next"].as_i64().unwrap())?;
        assert_eq!(second["items"][0]["id"], "25");
        assert!(second["next"].is_null());
        Ok(())
    }

    #[test]
    fn empty_rooms_and_missing_answers_never_offer_reveal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = open(&dir.path().join("db"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline)
             VALUES('empty','q','x',1,0), ('missing','q','x',1,0);
             INSERT INTO jobs(job,review,seat,state,answer)
             VALUES('a','missing','a','done','hidden'), ('b','missing','b','done',NULL);",
        )?;
        assert_eq!(waiting(&db, None, 0)?, json!({"items":[],"next":null}));
        Ok(())
    }

    #[test]
    fn only_latest_assessment_changes_are_listed() -> Result<()> {
        let v = json!({"id":"one","jobs":[]});
        let mut p = json!({"version":1,"number":2,"material":"original","input_revision":"one",
                           "question":"supported?","criterion":"Linux","supplement":"private text"});
        assert!(changes(&p).is_empty());
        let before = guard(&v, &p)?;
        let basis = recheck::basis(&p);
        p["past"] = json!([{"basis":basis}]);
        p["version"] = json!(2);
        p["criterion"] = json!("Windows");
        assert_ne!(guard(&v, &p)?, before);
        assert_eq!(changes(&p), ["criterion"]);
        let previous = recheck::basis(&p);
        p["past"]
            .as_array_mut()
            .unwrap()
            .push(json!({"basis":previous}));
        p["question"] = json!("still supported?");
        p["supplement"] = json!("sensitive evidence");
        p["input_revision"] = json!("two");
        assert_eq!(changes(&p), ["question", "material", "commit"]);
        Ok(())
    }
}
