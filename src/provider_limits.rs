//! Only render structured provider signals. Never interpret a model's answer.
use serde_json::Value;

pub fn refused(job: &Value) -> bool {
    job["limits"]
        .as_array()
        .is_some_and(|items| items.iter().any(|n| n["status"] == "rejected"))
}

pub fn lines(items: &Value) -> String {
    let mut text = String::new();
    for n in items.as_array().into_iter().flatten() {
        if let Some(role) = n["role"].as_str() {
            text.push_str(&format!("Step {} ({role}) · ", n["step"]));
        } else if let Some(seat) = n["seat"].as_str() {
            text.push_str(&format!("{} · ", seat.to_uppercase()));
        }
        let provider = if n["provider"] == "claude" {
            "Claude"
        } else {
            "Codex"
        };
        let window = match n["window"].as_str() {
            Some("five_hour") => "5-hour limit",
            Some("seven_day") => "weekly limit",
            Some("seven_day_overage_included") => "weekly limit incl. extra usage",
            Some("seven_day_opus") => "Opus weekly limit",
            Some("seven_day_sonnet") => "Sonnet weekly limit",
            Some("other_primary") => "primary limit",
            Some("other_secondary") => "secondary limit",
            Some("credits") => "credits",
            _ => "usage limit",
        };
        let state = match n["status"].as_str() {
            Some("rejected") => "request refused",
            Some("exhausted") => "fully used",
            _ => "warning",
        };
        let reset = n["reset_utc"].as_str().unwrap_or("not reported");
        text.push_str(&format!(
            "{provider} · {window} · {state} · reset {reset}\n"
        ));
    }
    text
}

pub fn report(items: &Value) {
    if items.is_array() {
        eprint!("{}", lines(items));
    }
}

pub fn scheduled(view: &Value) -> String {
    let c = &view["continuation"];
    if let Some(reason) = view["continuation_reason"].as_str() {
        return format!("Continuation cancelled · {reason}\n");
    }
    let Some(profile) = c["profile"].as_str() else {
        return String::new();
    };
    let who = if let Some(seat) = c["seat"].as_str() {
        format!("Seat {}", seat.to_uppercase())
    } else {
        format!(
            "Step {} ({})",
            c["step"],
            c["role"].as_str().unwrap_or_default()
        )
    };
    format!(
        "Scheduled · {who} · {profile} · {} local ({} UTC) · one more turn\n",
        c["local"].as_str().unwrap_or_default(),
        c["utc"].as_str().unwrap_or_default()
    )
}

/// Start what is due. Returns whether to look again. A locked database or one bad
/// entry must not end the engine, so problems are reported and tried again.
pub fn check(home: &std::path::Path, db: &mut rusqlite::Connection) -> bool {
    let rooms = armed(db);
    let Ok(rooms) = rooms else {
        eprintln!("Scheduled continuations not readable. Trying again.");
        return true;
    };
    for id in &rooms {
        if let Err(e) = start(home, db, id) {
            eprintln!("Scheduled continuation in room {id} not checked: {e}");
        }
    }
    !rooms.is_empty()
}

fn armed(db: &rusqlite::Connection) -> rusqlite::Result<Vec<String>> {
    db.prepare_cached("SELECT review FROM continuations")?
        .query_map([], |r| r.get(0))?
        .collect()
}

fn start(home: &std::path::Path, db: &mut rusqlite::Connection, id: &str) -> anyhow::Result<()> {
    use gladsheim_core::continuation;
    if let Some((job, profile)) = continuation::check(db, id, |db, base| {
        crate::implementation::policy(home, db, true, base)
    })? && let Err(e) = crate::run_request(&job, &profile, None)
        .and_then(|cmd| crate::native::launch(home, db, cmd))
    {
        continuation::dropped(db, id, &format!("Could not start: {e}"))?;
    }
    Ok(())
}

#[test]
fn a_bad_entry_or_a_locked_database_does_not_end_the_engine() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let path = home.path().join("state.sqlite3");
    let mut db = gladsheim_core::open(&path)?;
    assert!(!check(home.path(), &mut db));
    db.execute_batch(
        "INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','v',1,0);
         INSERT INTO continuations VALUES('r',0,'no json');",
    )?;
    assert!(check(home.path(), &mut db));
    db.busy_timeout(std::time::Duration::ZERO)?;
    let other = gladsheim_core::open(&path)?;
    other.execute_batch("BEGIN IMMEDIATE")?;
    assert!(check(home.path(), &mut db));
    Ok(())
}
