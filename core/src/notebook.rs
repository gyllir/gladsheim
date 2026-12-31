//! Access follows one audience. A transport binding extends that audience
//! even when the roster and the room identifier do not change.
use super::*;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};

pub fn scope(
    db: &Connection,
    id: &str,
    canonical_root: &Path,
    read: bool,
    write: bool,
) -> Result<String> {
    let settings:Option<String>=db.query_row(
        "SELECT offset || ':' || body FROM room_settings WHERE review=? ORDER BY offset DESC LIMIT 1",
        [id],|r|r.get(0)).optional()?;
    // Preserve existing, purely local grants. An older fingerprint never
    // certifies access from a room that has been linked to a channel.
    // Include the session ID. Polling does not change the audience.
    let people = participants::audience(db, id)?;
    let mut fields = vec![
        json!(canonical_root),
        json!(read),
        json!(write),
        json!(people),
        json!(settings),
    ];
    if let Some(origin) = dispatch::origin(db, id)? {
        fields.push(json!({"channel":origin}));
    }
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&fields)?)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_bound_audience_requires_new_grants() -> Result<()> {
        let db = open(Path::new(":memory:"))?;
        for id in ["one", "other"] {
            db.execute("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES(?,'question','rev',8,9999999999)",[id])?;
            participants::insert(&db, id, &["Reader"])?;
        }
        let root = Path::new("notebook");
        let digest = |id: &str| scope(&db, id, root, true, false);
        let before = digest("one")?;
        let other = digest("other")?;
        let old = json!([root, true, false, participants::list(&db, "one")?, null]);
        assert_eq!(
            before,
            format!("{:x}", Sha256::digest(serde_json::to_vec(&old)?))
        );
        db.execute(
            "UPDATE participants SET owner='session:reader' WHERE review='other'",
            [],
        )?;
        let idle = digest("other")?;
        assert_ne!(other, idle);
        participants::hear("other", "a");
        assert_eq!(idle, digest("other")?);
        let destination = "a".repeat(64);
        assert!(dispatch::link_origin(&db, "one", &destination).is_err());
        assert_eq!(before, digest("one")?);
        dispatch::bind(&db, "one", &destination)?;
        let linked = digest("one")?;
        assert_ne!(before, linked);
        assert_eq!(idle, digest("other")?);
        assert!(dispatch::bind(&db, "one", &"b".repeat(64)).is_err());
        assert_eq!(linked, digest("one")?);
        assert_ne!(linked, scope(&db, "one", root, true, true)?);
        db.execute(
            "UPDATE participants SET identity='different' WHERE review='one'",
            [],
        )?;
        assert_ne!(linked, digest("one")?);
        db.execute(
            "UPDATE participants SET owner='session:0:first' WHERE review='other'",
            [],
        )?;
        let first = digest("other")?;
        db.execute(
            "UPDATE participants SET owner='session:7:first' WHERE review='other'",
            [],
        )?;
        assert_eq!(first, digest("other")?);
        assert_eq!(participants::list(&db, "other")?[0]["owner"], "session:7");
        db.execute(
            "UPDATE participants SET owner='session:0:second' WHERE review='other'",
            [],
        )?;
        assert_ne!(first, digest("other")?);
        Ok(())
    }
}
