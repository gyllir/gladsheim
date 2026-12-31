//! Build the exact public payload in the engine, from one database snapshot.
//! Attaching a local conversation requires the same consent as the preview.
use super::*;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
fn field(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
pub fn short_author(job: &Value) -> String {
    match job["voice"]["kind"].as_str() {
        Some("check") => "Independent reviewer".into(),
        Some(_) => "Forseti".into(),
        None => field(&job["seat"]).to_uppercase(),
    }
}

pub fn author(view: &Value, job: &Value) -> String {
    if job["voice"].is_object() {
        return short_author(job);
    }
    if let Some(role) = job["role"].as_str() {
        return format!("{} · {role}", field(&job["seat"]).to_uppercase());
    }
    display_name(view, field(&job["seat"]), field(&job["native"]["provider"]))
}
pub fn display_name(view: &Value, seat: &str, provider: &str) -> String {
    let label = field(&view["reviewers"][seat]);
    let letter = seat.to_uppercase();
    let who = match provider {
        "claude" => "Claude",
        "codex" => "Codex",
        _ => "",
    };
    if label.is_empty() || label.eq_ignore_ascii_case(seat) {
        if who.is_empty() {
            letter
        } else {
            format!("{who} ({letter})")
        }
    } else {
        label.into()
    }
}

pub fn published(view: &Value) -> Result<Vec<(usize, String)>> {
    history(view, false, "en")
}

pub fn transcript(view: &Value) -> Result<String> {
    Ok(history(view, true, "en")?
        .into_iter()
        .map(|(_, text)| text)
        .collect())
}

fn history(view: &Value, importing: bool, language: &str) -> Result<Vec<(usize, String)>> {
    ensure!(
        matches!(field(&view["phase"]), "open" | "decided" | "superseded"),
        "Choose a revealed or decided conversation"
    );
    let german = !importing && language == "de";
    let mut turns = Vec::new();
    // A shared question stands once, before the first answer to it.
    let mut asked = false;
    let mut round = None;
    let mut said = None;
    let jobs = view["jobs"].as_array().context("Missing history")?;
    for (i, j) in jobs.iter().enumerate() {
        if importing
            && (j["point_questions"].is_array()
                || j["point"]["material"].is_string()
                || j["voice"]["kind"] == "check"
                || j["reassessment"] == true)
        {
            continue;
        }
        let mention = j["room_reply"] == true;
        if (i >= view["participants"].as_array().map_or(2, Vec::len)
            || view["jobs"][0]["discussion"].is_object())
            && !j["discussion"].is_object()
            && j["repeat"] != true
            && !mention
        {
            continue;
        }
        // A round's question stands once, also if a later speaker answered before the first.
        if j["discussion"].is_object()
            && (said != Some(&j["question"])
                || j["discussion"]["first"] == true && continuation::origin(jobs, i) == i)
        {
            said = Some(&j["question"]);
            round = said.map(field);
        }
        let Some(answer) = j["answer"].as_str() else {
            continue;
        };
        let mut text = String::new();
        let you = if german { "Du" } else { "You" };
        if mention {
            let from = j["asked_by"].as_str().map_or(you.into(), str::to_uppercase);
            // Nobody asked for a report.
            if !mention::is_report(j) {
                let to = if german { "an" } else { "to" };
                text += &format!("{from} {to} {}\n{}\n\n", short_author(j), followup(view, j));
            }
        } else if !asked && j["discussion"].is_null() {
            asked = true;
            text += &format!("{you}\n{}\n\n", field(&j["question"]));
        } else if j["discussion"].is_object()
            && let Some(question) = round.take()
        {
            asked = true;
            text += &format!("{you}\n{question}\n\n");
        }
        for entry in j["additions"].as_array().into_iter().flatten() {
            if entry["state"] == "taken in" {
                let label = if importing || language != "de" {
                    "Owner addition"
                } else {
                    "Ergänzung"
                };
                text += &format!(
                    "{label} · {}\n{}\n\n",
                    short_author(j),
                    field(&entry["text"])
                );
            }
        }
        let readable = forseti::choices::rendered(view, j);
        let answer = readable.as_deref().unwrap_or(answer);
        text += &format!("{}\n{answer}\n\n", author(view, j));
        // The channel preview binds the exact text that the bridge will post.
        if !importing {
            let run = &j["native"];
            if run["family_mismatch"] == true {
                let names = run["models"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(field)
                    .collect::<Vec<_>>();
                let warning = if language == "de" {
                    "Warnung: andere Modellfamilie"
                } else {
                    "Warning: different model family"
                };
                text += &format!("{warning} · {}\n", names.join(", "));
            }
            if j["coverage"] == json!({}) {
                text += if language == "de" {
                    "Kein Prüfumfang angegeben.\n"
                } else {
                    "No coverage reported.\n"
                };
            }
        }
        turns.push((i, text));
    }
    ensure!(!turns.is_empty(), "No published answers yet");
    Ok(turns)
}
/// Turn index, label and text of each highlight in the published conversation.
pub fn highlights(view: &Value) -> Vec<(usize, String, String)> {
    let mut items = vec![];
    let mut seen = std::collections::BTreeMap::new();
    for (i, j) in view["jobs"].as_array().into_iter().flatten().enumerate() {
        if j["room_reply"] != true
            && j["repeat"] != true
            && j["discussion"].is_null()
            && (i >= view["participants"].as_array().map_or(2, Vec::len)
                || view["jobs"][0]["discussion"].is_object())
        {
            continue;
        }
        // A moderation turn is read through the shared contract, never line by line.
        if j["forseti"] == "moderation" || j["forseti"] == "step" {
            let outline = if j["forseti"] == "step" {
                forseti::choices::step(view, field(&j["job"])).outline()
            } else {
                forseti::review(view, field(&j["job"])).outline()
            };
            for (label, text) in outline {
                items.push((i, label, text));
            }
            continue;
        }
        let mut fence = None;
        for l in field(&j["answer"]).lines() {
            let l = l.trim();
            if let Some(mark) = ["\x60\x60\x60", "~~~"].iter().find(|m| l.starts_with(**m)) {
                if fence.is_none() {
                    fence = Some(mark)
                } else if fence == Some(mark) {
                    fence = None
                }
                continue;
            }
            if fence.is_some() || l.is_empty() {
                continue;
            }
            let (kind, body) = [
                "QUESTION",
                "FRAGE",
                "OBJECTION",
                "EINWAND",
                "PROPOSAL",
                "VORSCHLAG",
            ]
            .iter()
            .find_map(|tag| {
                let rest = l.strip_prefix(tag)?.strip_prefix(':')?.trim();
                Some((
                    match *tag {
                        "QUESTION" | "FRAGE" => "Question",
                        "OBJECTION" | "EINWAND" => "Objection",
                        _ => "Proposal",
                    },
                    rest,
                ))
            })
            .unwrap_or((if l.ends_with('?') { "Question" } else { "" }, l));
            if body.is_empty() || body.len() > 2048 || body.chars().any(char::is_control) {
                continue;
            }
            let repeated = body.chars().count() >= 24
                && seen
                    .insert(body.to_lowercase(), i)
                    .is_some_and(|earlier| earlier != i);
            let kind = if repeated { "Repeated" } else { kind };
            if !kind.is_empty() {
                items.push((i, kind.to_owned(), body.to_owned()));
            }
        }
    }
    items
}
pub fn previous_native<'a>(jobs: &'a [Value], seat: &str) -> Option<&'a Value> {
    jobs.iter()
        .rev()
        .find(|j| j["seat"] == seat && j["state"] == "done")
        .filter(|j| j["native"]["state"] == "done" && j["omission"].is_null())
}

/// The seat's latest answer, if a client gave it. Unlike `previous_native` this looks
/// past turns without an answer: it names a profile, never a session to resume.
pub(super) fn answered_native<'a>(jobs: &'a [Value], seat: &str) -> Option<&'a Value> {
    jobs.iter()
        .rev()
        .find(|j| j["seat"] == seat && j["state"] == "done" && j["omission"].is_null())
        .filter(|j| j["native"]["state"] == "done")
}

pub fn profile_spec(native: &Value) -> String {
    if !native.is_object() {
        return String::new();
    }
    format!(
        "{}:{}:{}",
        field(&native["provider"]),
        field(&native["model"]),
        field(&native["effort"])
    )
}

/// The code spans of a text. A span ends at a run of ticks of the same length.
fn spans(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut found = vec![];
    let mut at = 0;
    while let Some(i) = text[at..].find(['`', '\\']) {
        at += i;
        let rest = &text[at..];
        // An escaped tick opens no code. A backslash can be escaped as well.
        if let Some(next) = rest.strip_prefix('\\') {
            at += 1 + usize::from(next.starts_with(['`', '\\']));
            continue;
        }
        let run = |s: &str| s.len() - s.trim_start_matches('`').len();
        let start = at;
        let ticks = run(rest);
        at += ticks;
        let mut end = at;
        while let Some(i) = text[end..].find('`') {
            let close = run(&text[end + i..]);
            end += i + close;
            if close == ticks {
                found.push(start..end);
                at = end;
                break;
            }
        }
    }
    found
}

/// One paragraph without live mentions or images. A span can go on in the next line,
/// but not in the next list item. Code is only what counts as code either way.
fn defused(text: &str) -> String {
    let whole = spans(text);
    let mut out = String::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let own = spans(line);
        for (i, c) in line.char_indices() {
            out.push(c);
            let next = &line[i + c.len_utf8()..];
            let add = match c {
                '@' if !next.starts_with('\u{200b}') => '\u{200b}',
                '!' if next.starts_with('[') => ' ',
                _ => continue,
            };
            if !own.iter().any(|r| r.contains(&i))
                || !whole.iter().any(|r| r.contains(&(start + i)))
            {
                out.push(add);
            }
        }
        start += line.len();
    }
    out
}

/// Text for a channel: no live mentions or images, and code stays as it is.
/// The bridge has a similar rule in addressing.safe.
fn quiet(text: &str) -> String {
    let mut out = String::new();
    let mut fence = String::new();
    let mut paragraph = String::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_start_matches(' ');
        let mark = body.chars().next().filter(|c| matches!(c, '`' | '~'));
        let token: String = mark.map_or(String::new(), |c| {
            body.chars().take_while(|x| *x == c).collect()
        });
        let info = body[token.len()..].trim();
        let mut code = !fence.is_empty();
        if line.len() - body.len() <= 3 && token.len() >= 3 {
            if !fence.is_empty() {
                if token.starts_with(&fence) && info.is_empty() {
                    fence.clear();
                }
            } else if token.starts_with('~') || !info.contains('`') {
                fence = token;
                code = true;
            }
        }
        if code || line.trim().is_empty() {
            out += &defused(&std::mem::take(&mut paragraph));
            out += line;
        } else {
            paragraph += line;
        }
    }
    out + &defused(&paragraph)
}

pub(crate) fn preview(
    db: &Connection,
    id: &str,
    channel: &Value,
    bind_digest: Option<&str>,
) -> Result<Value> {
    let language = channel["language"].as_str().unwrap_or("en");
    let german = language == "de";
    let current = state(db, id)?;
    let view = &current;
    let scope = channel["scope"].as_str().context("Missing channel scope")?;
    ensure!(
        scope.len() == 64 && scope.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid scope"
    );
    ensure!(
        channel["destination"].is_string() && channel["channel"].is_string(),
        "Missing destination"
    );
    ensure!(
        channel["interactive"] == true,
        "Open the room on the Mattermost bridge host using its engine home"
    );
    ensure!(
        view["phase"] == "open" && view["paused"] == false && !view["mattermost"].is_string(),
        "Choose a local, revealed, unpaused discussion"
    );
    let seats = &participants::SEATS;
    let count = view["participants"]
        .as_array()
        .context("Missing participants")?
        .len();
    ensure!((1..=seats.len()).contains(&count), "Invalid group size");
    ensure!(
        view["deadline"].as_u64().unwrap_or_default()
            > std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs()
            && view["remaining"].as_u64().unwrap_or(0) > 0,
        "Extend limits with l before sharing"
    );
    let jobs = view["jobs"].as_array().context("Missing jobs")?;
    ensure!(
        jobs.iter().all(|j| j["state"] == "done"),
        "Wait until all replies are complete"
    );
    // A handover has a question and two approved profiles but no opening answers.
    let delegated = db
        .query_row(
            "SELECT json_set(plan,'$.state',state) FROM work_orders WHERE review=? ORDER BY rowid DESC LIMIT 1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|raw| serde_json::from_str::<Value>(&raw))
        .transpose()?
        .filter(|plan| plan["delegated"] == true);
    let mut pair = Vec::new();
    for (i, seat) in seats[..count].iter().enumerate() {
        // A running session holds its seat and answers without a model start:
        // its entry stays empty and the bridge fills in the default profile.
        let held = view["participants"][i]["session"] == true
            && jobs
                .iter()
                .any(|j| j["seat"] == *seat && j["answer"].is_string());
        match answered_native(jobs, seat) {
            _ if held => pair.push(String::new()),
            Some(job) => pair.push(profile_spec(&job["native"])),
            None => {
                let profile = delegated
                    .as_ref()
                    .and_then(|plan| {
                        ["writer", "reviewer"]
                            .get(i)
                            .and_then(|key| plan[*key].as_str())
                    })
                    .context("All participants need a completed model reply")?;
                pair.push(profile.to_owned());
            }
        }
    }
    let project = if let Some(rev) = view["material"]["project_revision"].as_str() {
        let pins = serde_json::from_value(channel["projects"].clone())
            .context("Check the channel project list")?;
        let name = match project::resolve(db, id, &pins)? {
            project::Match::Found { name, revision } if revision == rev => name,
            project::Match::Ambiguous => anyhow::bail!(
                "Multiple pins match this checkout and commit. Keep one channel name."
            ),
            project::Match::UnknownSource => anyhow::bail!(
                "Original checkout unknown. Start a new review from the pinned project."
            ),
            project::Match::MissingCheckout => {
                anyhow::bail!("A pinned checkout is unavailable. Restore access and retry.")
            }
            project::Match::ChangedRevision => {
                anyhow::bail!("The channel pin changed. Review the new commit before sharing.")
            }
            _ => anyhow::bail!(
                "This exact checkout and commit need a channel pin. Check F8 in Git chat."
            ),
        };
        Some(json!({"name":name,"revision":rev}))
    } else {
        None
    };
    let mut messages = Vec::new();
    let mut text = String::new();
    let history = if delegated.is_some() && jobs.iter().all(|j| j["answer"].is_null()) {
        vec![]
    } else {
        history(view, false, language)?
    };
    if let Some(plan) = &delegated {
        // The thread starts with this post. Say what the owner can do in it.
        let next = match (german, plan["state"] == "complete") {
            (true, true) => {
                "**Fertig zur Abnahme.** Schreib hier im Thread `!glad work accept`. Dann erscheint eine Karte mit dem Diff. ✅ auf die Karte nimmt ab."
            }
            (false, true) => {
                "**Ready for acceptance.** Send `!glad work accept` in this thread for a card with the diff. React to the card with ✅ to accept."
            }
            (true, false) => "Mit `!glad work` den Stand prüfen.",
            (false, false) => "Check status with `!glad work`.",
        };
        let (title, criteria, scope) = if german {
            ("Übergebener Auftrag", "Kriterien", "Umfang")
        } else {
            ("Handed over assignment", "Criteria", "Scope")
        };
        text = quiet(&format!(
            "{title}\n{}\n\n{criteria}\n{}\n\n{scope}\n{}\n\n{next}",
            field(&plan["task"]),
            field(&plan["criteria"]),
            field(&plan["scope"])
        ));
        messages.push(json!({"job":jobs[0]["job"],"text":text}));
    }
    for (index, body) in history {
        let message = format!(
            "{} {}\n{}",
            if german { "Antwort" } else { "Answer" },
            index + 1,
            quiet(&body)
        );
        text.push_str(&message);
        messages.push(json!({"job":jobs[index]["job"],"text":message}));
    }
    ensure!(
        text.len() <= 128 * 1024,
        "History exceeds 128 KiB. Branch with a selected paragraph first"
    );
    let original = text;
    let mut scan = crate::secrets::Scan::default();
    for message in &mut messages {
        let before = scan.count;
        scan.field("history", &mut message["text"]);
        if scan.count > before {
            // A removed key can take the end of a code span with it.
            message["text"] = json!(quiet(field(&message["text"])));
        }
    }
    let text = messages
        .iter()
        .map(|m| field(&m["text"]))
        .collect::<String>();
    let topic: String = text
        .lines()
        .nth(2)
        .unwrap_or("Discussion")
        .chars()
        .take(100)
        .collect();
    let roster = seats
        .iter()
        .zip(&pair)
        .enumerate()
        .map(|(i, (s, p))| match p.as_str() {
            "" => format!(
                "{} {} ({})",
                s.to_uppercase(),
                field(&view["participants"][i]["label"]),
                if german { "Sitzung" } else { "session" }
            ),
            p => format!("{} {p}", s.to_uppercase()),
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let topic = match (delegated.is_some(), german) {
        (true, true) => "Übergabe".to_owned(),
        (true, false) => "Handover".to_owned(),
        _ => topic,
    };
    let remaining = &view["remaining"];
    let left = match (german, *remaining == 1) {
        (true, true) => "1 Antwort übrig".to_owned(),
        (true, false) => format!("{remaining} Antworten übrig"),
        (false, true) => "1 turn left".to_owned(),
        (false, false) => format!("{remaining} turns left"),
    };
    let mut header = format!("Gladsheim · {topic}\n{roster}\n{left}");
    if let Some(p) = &project {
        header += &format!(" · {} {}", field(&p["name"]), field(&p["revision"]));
    }
    let opening = &view["material"]["opening"];
    if project.is_some() {
        header += match (german, opening == "ordered") {
            (true, true) => " · Offene Runde",
            (false, true) => " · Open round",
            (true, false) => " · Unabhängige Ersturteile, aufgedeckt",
            (false, false) => " · Independent first opinions, revealed",
        };
    }
    // Names come from the owner or a participant, and the cut topic can open a code span.
    let header = quiet(&scan.redact("header", &header));
    let mut data = json!({"opening":opening,"room":view["id"],"scope":channel["scope"],"channel":channel["channel"],
        "destination":channel["destination"],"project":project,"pair":pair,"header":header,
        "messages":messages,"after":jobs.last().context("Missing turn")?["job"],"remaining":view["remaining"],
        "deadline":view["deadline"],"setup":view["setup"]});
    if let Some(plan) = delegated {
        data["assignment"] = plan["ticket"].clone();
    }
    scan.preview(&mut data);
    data["digest"] = json!(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(&data, original))?)
    ));
    if let Some(expected) = bind_digest {
        ensure!(
            data["digest"] == expected,
            "Preview changed. Check the thread before retrying."
        );
        dispatch::bind(db, id, scope)?;
        let own = |i: usize, spec: &String| match spec.is_empty() {
            true => channel["stand_in"][i]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            false => spec.clone(),
        };
        let pair: Vec<String> = pair.iter().enumerate().map(|(i, p)| own(i, p)).collect();
        launch::shared(db, view, &pair, &json!(project))?;
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_prose_is_defused_for_a_channel() {
        for (text, expected) in [
            ("hi @all ![x](y)", "hi @\u{200b}all ! [x](y)"),
            ("hi @\u{200b}all `@all", "hi @\u{200b}all `@\u{200b}all"),
            ("use `@dataclass` @me", "use `@dataclass` @\u{200b}me"),
            ("``a ` @b`` ` @c", "``a ` @b`` ` @\u{200b}c"),
            ("\\`@a`", "\\`@\u{200b}a`"),
            ("\\\\`a` @b `c`", "\\\\`a` @\u{200b}b `c`"),
            (
                "```rust\nvec![1] @x\n```\n@y ü",
                "```rust\nvec![1] @x\n```\n@\u{200b}y ü",
            ),
            ("```a``` @b\n@c", "```a``` @\u{200b}b\n@\u{200b}c"),
            ("Gladsheim · ~~~ @x", "Gladsheim · ~~~ @\u{200b}x"),
            ("~~~\n```\n@x\n~~~\n@y", "~~~\n```\n@x\n~~~\n@\u{200b}y"),
            ("run `a\nb` @all `c`", "run `a\nb` @\u{200b}all `c`"),
            ("- `a\n- @all `", "- `a\n- @\u{200b}all `"),
            ("`a\n\n`@b`", "`a\n\n`@b`"),
        ] {
            assert_eq!(quiet(text), expected, "{text}");
        }
    }

    #[test]
    fn a_question_names_who_asked_and_stands_before_its_first_answer() {
        let round = |seat: &str, first: bool, answer: Value| {
            json!({"seat":seat,"question":"Why?","answer":answer,
                "discussion":{"first":first,"summary":"Round robin"}})
        };
        let direct = |seat: &str, by: Value, question: &str| json!({"seat":seat,"asked_by":by,"question":question,"answer":"yes","room_reply":true});
        let view = json!({"phase":"open","participants":[{},{}],"jobs":[
            round("a", true, Value::Null), round("b", false, json!("because")),
            direct("b", json!("a"), "Really?"), direct("a", Value::Null, "Sure?"),
            direct("a", json!("a"), "Reported without being asked")]});
        assert_eq!(
            transcript(&view).unwrap(),
            "You\nWhy?\n\nB\nbecause\n\nA to B\nReally?\n\nB\nyes\n\n\
             You to A\nSure?\n\nA\nyes\n\nA\nyes\n\n"
        );
        let german = &history(&view, false, "de").unwrap()[1].1;
        assert!(german.starts_with("A an B\nReally?"), "{german}");
    }

    #[test]
    fn a_profile_comes_from_the_last_answer() {
        let jobs = [
            json!({"job":"x","seat":"a","state":"done","native":{"state":"done"}}),
            json!({"seat":"a","state":"done","native":{"state":"done"},"omission":"missing"}),
            json!({"seat":"a","state":"done","omission":"passed"}),
        ];
        assert_eq!(answered_native(&jobs, "a").unwrap()["job"], "x");
        assert!(previous_native(&jobs, "a").is_none());
        let manual = [
            jobs[0].clone(),
            json!({"seat":"a","state":"done","answer":"typed"}),
        ];
        assert!(answered_native(&manual, "a").is_none());
    }

    #[test]
    fn a_room_with_a_passed_turn_and_a_running_session_can_be_shared() -> Result<()> {
        let db = open(std::path::Path::new(":memory:"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','v',5,unixepoch()+99,'open');
             INSERT INTO purposes VALUES('r','chat');
             INSERT INTO participants VALUES('r','a','s','A','local-owner'),('r','b','t','@channel https://me:hunter2secret@example.org/x','session:2');
             INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                ('j','r','a','','q','done','x'),('k','r','b','','q','done','y'),('l','r','a','','q','done',NULL);
             INSERT INTO deliveries VALUES('j','claude','v','done'),('k','codex','v','done');
             INSERT INTO native_runs(job,provider,model,effort) VALUES
                ('j','claude','fixture','low'),('k','codex','fixture','low');
             INSERT INTO omissions VALUES('l','passed');",
        )?;
        let channel =
            json!({"scope":"0".repeat(64),"destination":"d","channel":"c","interactive":true});
        let shown = preview(&db, "r", &channel, None)?;
        assert_eq!(shown["pair"], json!(["claude:fixture:low", ""]));
        let header = shown["header"].as_str().unwrap();
        assert!(header.contains("@\u{200b}channel"), "{header}");
        assert!(!header.contains("hunter2secret"), "{header}");
        Ok(())
    }

    #[test]
    fn channel_history_keeps_the_answer_and_localizes_its_notes() {
        let view = json!({"phase":"open","jobs":[{"seat":"a","answer":"{answer}",
            "additions":[{"state":"taken in","text":"{note}"}],"coverage":{},
            "native":{"family_mismatch":true,"models":["other"]}}]});
        let english = &published(&view).unwrap()[0].1;
        let german = &history(&view, false, "de").unwrap()[0].1;
        for text in [english, german] {
            assert!(text.contains("{answer}") && text.contains("{note}"));
        }
        assert!(
            english.contains("Owner addition")
                && english.contains("Warning: different model family")
        );
        assert!(english.contains("No coverage reported."));
        assert!(german.contains("Ergänzung") && german.contains("Warnung: andere Modellfamilie"));
        assert!(german.contains("Kein Prüfumfang angegeben."));
        assert!(!transcript(&view).unwrap().contains("Warning"));
    }
}
