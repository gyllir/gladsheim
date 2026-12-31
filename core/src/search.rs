use super::*;

/// The recorded values, without the names of their fields.
fn holds(value: &Value, needle: &str) -> bool {
    match value {
        Value::String(s) => s.to_lowercase().contains(needle),
        Value::Array(list) => list.iter().any(|v| holds(v, needle)),
        Value::Object(map) => map.values().any(|v| holds(v, needle)),
        _ => false,
    }
}

/// Search only text an owner could already read. No shadow copy or external index.
pub(super) fn find(db: &Connection, term: &str) -> Result<Value> {
    let needle = term.trim().to_lowercase();
    ensure!(
        !needle.is_empty() && needle.len() <= 1024,
        "enter a search term"
    );
    let mut q=db.prepare("SELECT id,question,decision,evidence,title,details FROM reviews
        LEFT JOIN attribution ON attribution.review=reviews.id LEFT JOIN organization ON organization.review=reviews.id
        ORDER BY reviews.rowid DESC")?;
    let mut text=db.prepare("SELECT jobs.question,answer FROM jobs JOIN reviews ON reviews.id=jobs.review WHERE review=?1
        AND ?2 AND state='done'
        UNION ALL SELECT text,NULL FROM additions a JOIN jobs j ON j.job=a.job WHERE review=?1
        AND ?2 AND j.state='done' AND a.state='taken in'
        UNION ALL SELECT evidence,objection FROM point_decisions WHERE review=?1")?;
    let mut hits = Vec::new();
    let mut reviews = q.query([])?;
    let matches = |row: &rusqlite::Row<'_>, range: std::ops::Range<usize>| -> Result<bool> {
        for i in range {
            if row
                .get::<_, Option<String>>(i)?
                .is_some_and(|s| s.to_lowercase().contains(&needle))
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    while let Some(row) = reviews.next()? {
        let id: String = row.get(0)?;
        let mut found = matches(row, 1..5)?
            || row
                .get::<_, Option<String>>(5)?
                .and_then(|s| serde_json::from_str(&s).ok())
                .is_some_and(|details: Value| holds(&details, &needle));
        if !found {
            let mut rows = text.query(params![id, history::public(db, &id)?])?;
            while let Some(r) = rows.next()? {
                if matches(r, 0..2)? {
                    found = true;
                    break;
                }
            }
        }
        if found {
            hits.push(id)
        }
    }
    Ok(json!(hits))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_readable_text_and_recorded_values_match() -> Result<()> {
        let db = open(Path::new(":memory:"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',1,0,'stopped');
             INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES('j','r','a','','q','done','A heron');
             INSERT INTO attribution VALUES('r','a','b','{\"unresolved\":[],\"scope\":\"Windows\"}');",
        )?;
        let hits = |term| find(&db, term);
        assert_eq!(hits("heron")?, json!([]));
        assert_eq!(hits("unresolved")?, json!([]));
        assert_eq!(hits("windows")?, json!(["r"]));
        event(&db, "r", "addition", Some("j"), "owner")?;
        db.execute(
            "INSERT INTO additions SELECT max(seq),'j','Note the egret','taken in' FROM events",
            [],
        )?;
        assert_eq!(hits("egret")?, json!([]));
        event(&db, "r", "reveal", None, "owner")?;
        assert_eq!(hits("heron")?, json!(["r"]));
        assert_eq!(hits("egret")?, json!(["r"]));
        Ok(())
    }
}
