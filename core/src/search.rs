use super::*;

/// Search only text an owner could already read. No shadow copy or external index.
pub(super) fn find(db: &Connection, term: &str) -> Result<Value> {
    let needle = term.trim().to_lowercase();
    ensure!(
        !needle.is_empty() && needle.len() <= 1024,
        "enter a search term"
    );
    let mut q=db.prepare("SELECT id,question,decision,evidence,details,title FROM reviews
        LEFT JOIN attribution ON attribution.review=reviews.id LEFT JOIN organization ON organization.review=reviews.id
        ORDER BY reviews.rowid DESC")?;
    let mut text=db.prepare("SELECT jobs.question,answer FROM jobs JOIN reviews ON reviews.id=jobs.review WHERE review=?1
        AND phase IN ('open','decided','superseded') AND state='done'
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
        let mut found = matches(row, 1..6)?;
        if !found {
            let mut rows = text.query([&id])?;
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
