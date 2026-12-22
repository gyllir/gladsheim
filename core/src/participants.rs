//! Participant identities are local to a room. Seat keys are shortcuts;
//! model settings and perspectives belong to turns, not identities.
use super::*;

pub const SEATS: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];
pub(super) fn insert(db: &Connection, id: &str, labels: &[&str]) -> Result<()> {
    for (seat, label) in SEATS.iter().zip(labels) {
        db.execute(
            "INSERT INTO participants VALUES(?,?,?,?,?)",
            params![id, seat, fresh(), label, "local-owner"],
        )?;
    }
    Ok(())
}
/// Owners are stored as session:offset or session:offset:id. Older clients
/// without an ID can keep using seats that have no session ID.
pub(super) fn check_session(
    db: &Connection,
    id: &str,
    seat: &str,
    session: Option<&str>,
) -> Result<()> {
    use rusqlite::OptionalExtension;
    let owner: Option<String> = db
        .query_row(
            "SELECT owner FROM participants WHERE review=? AND seat=?",
            params![id, seat],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(held) = owner
        .as_deref()
        .and_then(|o| o.strip_prefix("session:"))
        .and_then(|s| s.split_once(':').map(|(_, id)| id))
    {
        ensure!(
            session == Some(held),
            "Another session holds this seat. Run gladsheim seat {id} {seat} --release before switching sessions."
        );
    }
    Ok(())
}

// ponytail: liveness lives in the engine's memory. A restart forgets it for the second
// each watcher needs to poll again; a column once it has to outlive the process.
static HEARD: std::sync::Mutex<Vec<(String, String, std::time::Instant)>> =
    std::sync::Mutex::new(Vec::new());
/// A running session waits for this seat's turn right now.
pub fn hear(id: &str, seat: &str) {
    if let Ok(mut heard) = HEARD.lock() {
        heard.retain(|(i, s, _)| !(i == id && s == seat));
        heard.push((id.into(), seat.into(), std::time::Instant::now()));
    }
}
pub(super) fn listening(id: &str, seat: &str) -> bool {
    HEARD.lock().is_ok_and(|heard| {
        heard
            .iter()
            .any(|(i, s, at)| i == id && s == seat && at.elapsed().as_secs() < 5)
    })
}
pub fn list(db: &Connection, id: &str) -> Result<Vec<Value>> {
    let mut q = db.prepare(
        "SELECT seat,identity,label,owner FROM participants WHERE review=? ORDER BY seat",
    )?;
    // "session" marks a seat held by a running agent session, see Action::Seat.
    let rows = q.query_map([id], |r| {
        let owner: String = r.get(3)?;
        let held = owner.starts_with("session:");
        // The CLI needs to know whether the seat has an ID. Keep the ID in the engine.
        let mut person = json!({"seat":r.get::<_,String>(0)?,"id":r.get::<_,String>(1)?,
            "label":r.get::<_,String>(2)?,"session":held,"owner":owner});
        if held
            && let Some((offset, _)) = owner.rsplit_once(':')
            && offset.starts_with("session:")
        {
            person["owner"] = json!(offset);
            person["identified"] = json!(true);
        }
        Ok(person)
    })?;
    // "listening": the session holding the seat polled within the last seconds, see hear.
    let rows = rows.map(|row| {
        row.map(|mut p| {
            p["listening"] = json!(
                p["session"] == true && listening(id, p["seat"].as_str().unwrap_or_default())
            );
            p
        })
    });
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub(super) fn count(db: &Connection, id: &str) -> Result<usize> {
    Ok(db.query_row(
        "SELECT count(*) FROM participants WHERE review=?",
        [id],
        |r| r.get(0),
    )?)
}
