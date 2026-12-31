//! Participants address each other inside their answers. A paragraph that
//! starts with `@Name` is a note for that participant: it stays in the
//! history and takes no turn. `@Name?` asks for an answer and gives them a
//! turn, until the room's limit of such turns per owner message is used up.
//!
//! ponytail: who asked and the limit live in the event log (`asked by a`,
//! `exchanges 2`), so the prototype needs no schema change; own columns when
//! this stays.
use super::*;
use rusqlite::OptionalExtension;

pub const DEFAULT_LIMIT: i64 = 2;
pub(super) const ASKED: &str =
    "EXISTS(SELECT 1 FROM events e WHERE e.job=j.job AND e.kind LIKE 'asked by %')";
/// A session spoke without being asked. Stored as asked by its own seat, so
/// everything that sets turns among participants apart covers it too.
pub(super) const REPORT: &str =
    "EXISTS(SELECT 1 FROM events e WHERE e.job=j.job AND e.kind='asked by '||j.seat)";
/// The same question for a turn a surface already has. Reports arrive at any time, also
/// in the middle of a round, so they never tell which turn the room is at.
pub fn is_report(job: &Value) -> bool {
    job["asked_by"].is_string() && job["asked_by"] == job["seat"]
}
/// The room's latest turn that is no report.
pub fn latest(jobs: &[Value]) -> Option<&Value> {
    jobs.iter().rev().find(|j| !is_report(j))
}
/// Reports per seat between two messages of the owner. They cost no turn, but
/// everyone reads them later.
const REPORTS: i64 = 5;

/// (seat, wants an answer, text) for each paragraph addressed to another participant.
/// An unknown or ambiguous name addresses nobody.
pub fn parse(text: &str, people: &[(String, String)], author: &str) -> Vec<(String, bool, String)> {
    let mut found = vec![];
    for paragraph in text.replace("\r\n", "\n").split("\n\n") {
        let Some(rest) = paragraph.trim().strip_prefix('@') else {
            continue;
        };
        let Some((name, body)) = (match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"'),
            None => rest.split_once(char::is_whitespace),
        }) else {
            continue;
        };
        let name = name.trim_end_matches([':', ',']);
        let body = body.trim_start_matches([':', ',']);
        let (name, body, ask) = match (name.strip_suffix('?'), body.strip_prefix('?')) {
            (Some(name), _) => (name, body, true),
            (None, Some(body)) => (name, body, true),
            (None, None) => (name, body, false),
        };
        let (name, body) = (name.to_lowercase(), body.trim());
        // A seat may be listed under several names; two seats under one name address nobody.
        let mut seats: Vec<&String> = people
            .iter()
            .filter(|(seat, label)| *seat == name || label.to_lowercase() == name)
            .map(|(seat, _)| seat)
            .collect();
        seats.sort();
        seats.dedup();
        if let [seat] = seats[..]
            && seat != author
            && !body.is_empty()
        {
            found.push((seat.clone(), ask, body.to_owned()));
        }
    }
    found
}

/// The seat a room view knows under this name: letter, label or role, else its
/// client. Several seats under one name address nobody.
pub fn seat(view: &Value, name: &str) -> Option<String> {
    let name = name.trim().to_lowercase();
    let known = |v: &Value| v.as_str().is_some_and(|s| s.to_lowercase() == name);
    let people = view["participants"].as_array()?;
    let own = |(_, p): &(usize, &Value)| {
        let role = p["seat"].as_str().map(|s| &view["setup"][s]);
        known(&p["seat"]) || known(&p["label"]) || role.is_some_and(known)
    };
    let client = |(i, _): &(usize, &Value)| {
        let spec = view["launch"]["pair"][*i].as_str();
        spec.and_then(|s| s.split(':').next()) == Some(&name)
    };
    let mut found: Vec<_> = people.iter().enumerate().filter(own).collect();
    if found.is_empty() {
        found = people.iter().enumerate().filter(client).collect();
    }
    match found[..] {
        [(_, only)] => only["seat"].as_str().map(String::from),
        _ => None,
    }
}

/// Seat and the name it is best known under, for a surface to offer.
pub(super) fn names(view: &Value) -> Vec<Value> {
    view["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let seat = p["seat"].as_str()?;
            let role = &view["setup"][seat];
            Some(json!({"seat":seat,"name":if role.is_string() { role } else { &p["label"] }}))
        })
        .collect()
}

/// `@Name question` as an owner writes it: one participant, or `@all`.
/// Null when the recipient is missing, unknown or ambiguous.
pub(super) fn address(view: &Value, text: &str) -> Value {
    let read = || -> Option<Value> {
        let rest = text.trim().strip_prefix('@')?;
        let (name, body) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => rest.split_once(|c: char| c.is_whitespace() || ":,".contains(c))?,
        };
        let body = body.trim_start_matches([':', ',']).trim();
        if body.is_empty() || body.starts_with('@') {
            return None;
        }
        let seat = if name.eq_ignore_ascii_case("all") {
            Value::Null
        } else {
            json!(seat(view, name)?)
        };
        Some(json!({"seat":seat,"question":body}))
    };
    read().unwrap_or(Value::Null)
}

/// (seat, label, client) of everyone in the room. A seat that a client has
/// answered for also answers to that client's name: a new chat seats A and B,
/// and people write @Codex.
pub(super) fn people(db: &Connection, id: &str) -> Result<Vec<(String, String, Option<String>)>> {
    let mut q = db.prepare(
        "SELECT seat,label,(SELECT provider FROM native_runs n JOIN jobs j USING(job)
            JOIN deliveries d USING(job) WHERE j.state='done' AND d.state='done'
            AND n.job NOT IN (SELECT job FROM omissions)
            AND j.review=p.review AND j.seat=p.seat ORDER BY n.rowid DESC LIMIT 1)
         FROM participants p WHERE review=? ORDER BY seat",
    )?;
    let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn recipients(db: &Connection, id: &str) -> Result<Vec<(String, String)>> {
    Ok(people(db, id)?
        .into_iter()
        .flat_map(|(seat, label, client)| [Some((seat.clone(), label)), client.map(|c| (seat, c))])
        .flatten()
        .collect())
}

pub(super) fn limit(db: &Connection, id: &str) -> Result<i64> {
    let kind: Option<String> = db
        .query_row(
            "SELECT kind FROM events WHERE review=? AND kind LIKE 'exchanges %' ORDER BY seq DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(kind
        .and_then(|k| k["exchanges ".len()..].parse().ok())
        .unwrap_or(DEFAULT_LIMIT))
}

/// Turns among participants since the owner's last message. A turn that was asked again
/// after a usage limit counts once, where it was first asked.
fn exchanges(db: &Connection, id: &str) -> Result<i64> {
    let repeats = continuation::repeats(db, id)?;
    let mut q = db.prepare(&format!(
        "SELECT job,{ASKED},{REPORT} FROM jobs j WHERE review=? ORDER BY rowid"
    ))?;
    let turns = q
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<Vec<(String, bool, bool)>>>()?;
    let mut used = 0;
    for (job, ..) in &turns {
        if repeats.iter().any(|(_, new)| new == job) {
            continue;
        }
        // An older engine kept the record of who asked only with the last attempt.
        let mut last = job;
        while let Some((_, new)) = repeats.iter().find(|(old, _)| old == last) {
            last = new;
        }
        match turns.iter().find(|(job, ..)| job == last) {
            Some((_, false, _)) => used = 0,
            Some((_, true, false)) => used += 1,
            _ => (),
        }
    }
    Ok(used)
}

/// Called with a finished answer: every `@Name?` in it becomes a turn for that
/// participant, while the limit and the room's budget allow.
pub(super) fn deliver(tx: &Connection, id: &str, job: &str, text: &str) -> Result<Vec<String>> {
    let mut asked = vec![];
    if !matches!(discussion::purpose(tx, id)?.as_str(), "chat" | "brainstorm") {
        return Ok(asked);
    }
    let (open, shared, active, author, question): (bool, bool, bool, String, String) = tx.query_row(
        "SELECT phase='open',EXISTS(SELECT 1 FROM shared_turns WHERE job=jobs.job),
         paused=0 AND deadline>unixepoch(),seat,jobs.question FROM jobs JOIN reviews ON review=id WHERE job=?",
        [job],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    if !open {
        return Ok(asked);
    }
    // Only this answer can hand off to a question already waiting for its seat.
    // Capture it now, before another participant can create a new question.
    if active
        && let Some(next) = tx
            .query_row(
                &format!(
                    "SELECT j.job FROM jobs j WHERE review=?1 AND seat=?2 AND state='ready'
                  AND {ASKED} AND j.rowid>(SELECT rowid FROM jobs WHERE job=?3)
                  ORDER BY j.rowid LIMIT 1"
                ),
                [id, &author, job],
                |r| r.get::<_, String>(0),
            )
            .optional()?
    {
        asked.push(next);
    }
    // What a private answer or a moderator says hands nobody a turn: one explicit call, one
    // answer. The same holds for every commissioned voice.
    if !shared || forseti::turn(&question) || voice::is(tx, job)? {
        return Ok(asked);
    }
    let people = recipients(tx, id)?;
    // Reports during an approved round also stay within its turn count.
    let series = tx
        .prepare(
            "SELECT 1 FROM events e JOIN round_turns t ON t.first_job=e.job
         JOIN jobs j ON j.job=t.job WHERE e.kind='approved series' AND e.review=?1
         AND (j.job=?2 OR j.state NOT IN ('done','cancelled'))",
        )?
        .exists([id, job])?;
    // A paused or expired room starts nothing. It still shows what was asked.
    let limit = if series || !active { 0 } else { limit(tx, id)? };
    let mut used = exchanges(tx, id)?;
    for (seat, ask, body) in parse(text, &people, &author) {
        if !ask {
            continue;
        }
        let new = fresh();
        // Like a question the owner addresses to one seat, visible to the room.
        if used >= limit
            || tx.execute(
                "INSERT INTO jobs(job,review,seat,path,question) SELECT ?1,review,seat,path,?2 FROM jobs
                 JOIN reviews ON review=id WHERE review=?3 AND seat=?4
                 -- turns the owner already asked for come first
                 AND remaining>(SELECT count(*) FROM jobs WHERE review=?3 AND state IN ('ready','waiting')) ORDER BY jobs.rowid LIMIT 1",
                params![new, body, id, seat],
            )? == 0
        {
            // The room shows the owner that this question got no turn.
            event(tx, id, &format!("unasked {seat}"), Some(job), "engine")?;
            continue;
        }
        used += 1;
        tx.execute("INSERT INTO direct_replies VALUES(?)", [&new])?;
        tx.execute("INSERT INTO room_replies VALUES(?)", [&new])?;
        event(tx, id, &format!("asked by {author}"), Some(&new), "engine")?;
        // An answer queued for the linked thread takes the reply along. The bridge
        // follows the rounds it started itself.
        tx.execute(
            "INSERT INTO chat_dispatch(job) SELECT ?1 FROM chat_dispatch WHERE job=?2",
            params![new, job],
        )?;
        asked.push(new);
    }
    Ok(asked)
}

/// A running session tells the room something nobody asked for. It starts no
/// client, takes no turn and works in a paused or expired room as well. Only a
/// question to someone else in it follows the usual limits, see `deliver`.
pub(super) fn report(tx: &Connection, id: &str, seat: &str, text: &str) -> Result<Value> {
    valid(text)?;
    let phase: String = tx.query_row("SELECT phase FROM reviews WHERE id=?", [id], |r| r.get(0))?;
    ensure!(
        phase == "open",
        "Reports need an open room. Before the reveal opinions stay hidden, and a closed room takes no more"
    );
    let held: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM participants WHERE review=? AND seat=? AND owner LIKE 'session:%')",
        [id, seat],
        |r| r.get(0),
    )?;
    ensure!(
        held,
        "Only a running session reports. Take the seat first with gladsheim seat ROOM SEAT"
    );
    let sent: i64 = tx.query_row(
        &format!(
            "SELECT count(*) FROM jobs j WHERE review=?1 AND seat=?2 AND {REPORT} AND j.rowid>coalesce(
             (SELECT max(j.rowid) FROM jobs j WHERE review=?1 AND NOT {ASKED}),0)"
        ),
        [id, seat],
        |r| r.get(0),
    )?;
    ensure!(
        sent < REPORTS,
        "{REPORTS} reports since the owner's last message. Wait for the owner"
    );
    let new = fresh();
    tx.execute(
        "INSERT INTO jobs(job,review,seat,path,question,state,answer)
         SELECT ?1,review,seat,path,'Reported without being asked','done',?2 FROM jobs
         WHERE review=?3 AND seat=?4 ORDER BY rowid LIMIT 1",
        params![new, text, id, seat],
    )?;
    tx.execute("INSERT INTO direct_replies VALUES(?)", [&new])?;
    tx.execute("INSERT INTO room_replies VALUES(?)", [&new])?;
    event(tx, id, &format!("asked by {seat}"), Some(&new), "owner")?;
    // The owner linked this room to a thread: that is where they notice it.
    if dispatch::origin(tx, id)?.is_some() {
        tx.execute("INSERT INTO chat_dispatch(job) VALUES(?)", [&new])?;
    }
    let asked = deliver(tx, id, &new, text)?;
    // The room's view stays with the owner: it may hold exchanges this session never saw.
    Ok(json!({"id":id,"job":new,"seat":seat,"asked":asked}))
}

const SILENT: &str = "Ended its turn without a report.";

/// The client says that this session ended a turn. Where it holds a seat in a linked room and
/// has said nothing there since its last turn ended, the thread hears about it, once.
/// The event log keeps the end of each turn as `stop a`, or `silent a` once that was noted.
pub(super) fn stopped(tx: &Connection, session: &str) -> Result<Value> {
    ensure!(!session.is_empty(), "missing session ID");
    let mut q = tx.prepare(
        "SELECT review,seat FROM participants JOIN reviews ON id=review
         WHERE phase='open' AND owner LIKE 'session:%' AND substr(owner,instr(substr(owner,9),':')+9)=?",
    )?;
    let held: Vec<(String, String)> = q
        .query_map([session], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut noted = vec![];
    for (id, seat) in held {
        if dispatch::origin(tx, &id)?.is_none() {
            continue;
        }
        let last: Option<(i64, String)> = tx
            .query_row(
                "SELECT seq,kind FROM events WHERE review=?1 AND kind IN ('stop '||?2,'silent '||?2) ORDER BY seq DESC LIMIT 1",
                [&id, &seat],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        // Taking the seat counts: the first turn that ends after it only starts the watch.
        let spoke: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM events e LEFT JOIN jobs j ON j.job=e.job WHERE e.review=?1 AND seq>?3
             AND (e.kind='seat '||?2 OR (j.seat=?2 AND j.answer IS NOT NULL)))",
            params![id, seat, last.as_ref().map_or(0, |l| l.0)],
            |r| r.get(0),
        )?;
        // A session that polls for its turn in the background has not gone quiet.
        if spoke || participants::listening(&id, &seat) {
            event(tx, &id, &format!("stop {seat}"), None, "adapter")?;
        } else if last.is_none_or(|l| l.1.starts_with("stop"))
            && report(tx, &id, &seat, SILENT).is_ok()
        {
            event(tx, &id, &format!("silent {seat}"), None, "adapter")?;
            noted.push(json!({"id":id,"seat":seat}));
        }
    }
    Ok(json!({ "noted": noted }))
}

/// The owner has the last word: a question among participants that nobody
/// started gives way to the owner's next message.
pub(super) fn give_way(tx: &Connection, id: &str) -> Result<()> {
    let open = format!("review=?1 AND state='ready' AND {ASKED}");
    tx.execute(
        &format!("INSERT INTO omissions SELECT job,'passed' FROM jobs j WHERE {open}"),
        [id],
    )?;
    tx.execute(
        &format!("UPDATE jobs AS j SET state='done' WHERE {open}"),
        [id],
    )?;
    Ok(())
}

/// The seat that asked for this turn, if a participant did.
pub(super) fn asked_by(db: &Connection, job: &str) -> Result<Option<String>> {
    Ok(db
        .query_row(
            "SELECT substr(kind,10) FROM events WHERE job=? AND kind LIKE 'asked by %'",
            [job],
            |r| r.get(0),
        )
        .optional()?)
}

/// Only start questions handed off by this answer. A failed start stays manual.
pub fn startable(db: &Connection, answer: &Value) -> Result<Vec<(String, String)>> {
    if answer["asked"].as_array().is_none_or(Vec::is_empty) {
        return Ok(vec![]);
    }
    let mut q = db.prepare(&format!(
        "SELECT j.job,(SELECT provider||':'||model||':'||effort FROM native_runs n JOIN jobs o USING(job)
            JOIN deliveries d USING(job) WHERE o.review=j.review AND o.seat=j.seat
            AND o.state='done' AND d.state='done'
            AND n.job NOT IN (SELECT job FROM omissions) ORDER BY n.rowid DESC LIMIT 1) AS profile
         FROM jobs j JOIN participants p ON p.review=j.review AND p.seat=j.seat
         JOIN reviews r ON r.id=j.review
         JOIN jobs source ON source.review=j.review AND source.job=?1
         WHERE j.job IN (SELECT value FROM json_each(?2))
         AND j.state='ready' AND {ASKED} AND p.owner NOT LIKE 'session:%' AND r.paused=0
         AND r.phase='open' AND profile IS NOT NULL
         -- one client per seat: a later question starts when the running answer is in
         AND NOT EXISTS(SELECT 1 FROM jobs o WHERE o.review=j.review AND o.seat=j.seat
            AND (o.state IN ('queued','reserved','uncertain')
              OR (o.state IN ('ready','waiting') AND o.rowid<j.rowid)))"
    ))?;
    let rows = q.query_map(
        params![answer["job"].as_str(), answer["asked"].to_string()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_paused_room_still_shows_what_was_asked() -> Result<()> {
        for sql in ["paused=1", "deadline=1", "phase='open'"] {
            let db = open(Path::new(":memory:"))?;
            db.execute_batch(&format!(
                "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','v',5,unixepoch()+99,'open');
                 INSERT INTO purposes VALUES('r','chat');
                 INSERT INTO participants VALUES('r','a','s','A','local-owner'),('r','b','t','B','local-owner');
                 INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                    ('j','r','a','','q','done','x'),('k','r','b','','q','done','y'),('w','r','a','','And A?','ready',NULL);
                 UPDATE reviews SET {sql};"
            ))?;
            event(&db, "r", "asked by b", Some("w"), "engine")?;
            let asked = deliver(&db, "r", "j", "@B? Can you confirm this?")?;
            let view = state(&db, "r")?;
            let runs = sql.starts_with("phase");
            assert_eq!(asked.len(), if runs { 2 } else { 0 }, "{sql}");
            assert_eq!(view["jobs"][0]["unasked"].is_null(), runs, "{sql}");
        }
        Ok(())
    }

    #[test]
    fn a_private_answer_passes_on_only_a_question_that_waits() -> Result<()> {
        let db = open(Path::new(":memory:"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','v',5,unixepoch()+99,'open');
             INSERT INTO purposes VALUES('r','chat');
             INSERT INTO participants VALUES('r','a','s','A','local-owner'),('r','b','t','B','local-owner');
             INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                ('j','r','a','','q','done','x'),('k','r','b','','q','done','y'),
                ('p','r','b','','private','done','z'),('w','r','b','','And the timeout?','ready',NULL);",
        )?;
        event(&db, "r", "asked by a", Some("w"), "engine")?;
        assert_eq!(deliver(&db, "r", "p", "@A? More?")?, ["w"]);
        let jobs: i64 = db.query_row("SELECT count(*) FROM jobs", [], |r| r.get(0))?;
        assert_eq!(jobs, 4);
        Ok(())
    }

    #[test]
    fn an_owner_addresses_one_or_all() {
        let view = json!({"participants":[{"seat":"a","label":"A"},{"seat":"b","label":"Ops team"}],
            "setup":{"a":"Skeptic"},"launch":{"pair":["claude:x:low","codex:y:low"]}});
        for (text, seat, question) in [
            ("@a why?", json!("a"), "why?"),
            ("@Skeptic: why?", json!("a"), "why?"),
            ("@\"Ops team\", cost?", json!("b"), "cost?"),
            ("@Codex how", json!("b"), "how"),
            ("@all go on", Value::Null, "go on"),
        ] {
            assert_eq!(
                address(&view, text),
                json!({"seat":seat,"question":question}),
                "{text}"
            );
        }
        for text in ["@c hi", "@a", "@a @b hi", "hello"] {
            assert!(address(&view, text).is_null(), "{text}");
        }
        let mut twins = view.clone();
        twins["launch"]["pair"][1] = json!("claude:y:low");
        assert!(address(&twins, "@claude hi").is_null(), "ambiguous");
    }
    #[test]
    fn notes_and_questions() {
        let people = [
            ("a".to_owned(), "Claude".to_owned()),
            ("b".to_owned(), "Codex".to_owned()),
            ("c".to_owned(), "Architektur Backend".to_owned()),
        ];
        let text = "Intro with @Codex inside a sentence.\n\n@Codex the path is wrong.\r\n\r\n@claude? never myself\n\n\
                    @\"Architektur Backend\"? Which port?\n\n@b?: and the timeout?\n\n@nobody? hello\n\n@Codex?";
        assert_eq!(
            parse(text, &people, "a"),
            [
                ("b".to_owned(), false, "the path is wrong.".to_owned()),
                ("c".to_owned(), true, "Which port?".to_owned()),
                ("b".to_owned(), true, "and the timeout?".to_owned()),
            ]
        );
        // One seat under two names is one seat; one name for two seats is nobody.
        let named = |seat: &str, name: &str| (seat.to_owned(), name.to_owned());
        let two = [
            named("a", "A"),
            named("b", "B"),
            named("b", "b"),
            named("b", "codex"),
        ];
        assert_eq!(parse("@b? x\n\n@Codex y", &two, "a").len(), 2);
        let same = [
            named("a", "A"),
            named("b", "B"),
            named("a", "claude"),
            named("b", "claude"),
        ];
        assert!(parse("@Claude? x", &same, "c").is_empty());
    }
}
