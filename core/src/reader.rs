//! Prepare a disposable view for the independent reader. The stored record
//! and the owner's detailed export retain the original identifiers.
use super::*;
use rusqlite::OptionalExtension;
use std::collections::HashMap;

pub(super) fn render(db: &Connection, mut view: Value) -> Result<String> {
    let mut labels: HashMap<String, String> = HashMap::new();
    labels.insert(view["id"].as_str().unwrap().into(), "[room]".to_string());
    if let Some(id) = view["previous"]["id"].as_str() {
        labels.insert(id.into(), "[previous room]".into());
    }
    // A note on a rejected place can name any earlier review.
    let mut older = db.prepare(
        "WITH RECURSIVE older(id) AS (SELECT previous FROM lineage WHERE review=?1
         UNION SELECT previous FROM lineage JOIN older ON review=id) SELECT id FROM older",
    )?;
    for id in older.query_map([view["id"].as_str()], |r| r.get::<_, String>(0))? {
        labels.entry(id?).or_insert_with(|| "[earlier room]".into());
    }
    for (index, j) in view["jobs"].as_array().unwrap().iter().enumerate() {
        labels.insert(
            j["job"].as_str().unwrap().into(),
            format!("[turn {}]", index + 1),
        );
    }
    if view["material"]["project_revision"].is_null() {
        labels.insert(view["revision"].as_str().unwrap().into(), "[brief]".into());
    }
    // A recheck can use another checkout. The latest point revision is
    // neither proof of the source's revision nor of the checker's access.
    let mut query = db.prepare(
        "SELECT j.seat, m.kind, i.input_sha, coalesce(p.kind,'review')
         FROM jobs j JOIN job_inputs i USING(job)
         LEFT JOIN check_material m USING(job) LEFT JOIN purposes p USING(review)
         WHERE j.job=?",
    )?;
    let mut describe = |job: &str| -> Result<String> {
        let row = query
            .query_row([job], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .optional()?;
        let Some((seat, kind, sha, purpose)) = row else {
            return Ok("Turn details unavailable".into());
        };
        labels
            .entry(job.into())
            .or_insert_with(|| "[earlier turn]".into());
        let material = match kind.as_deref() {
            Some("argument") => {
                labels.insert(sha, "[excerpt]".into());
                "quoted argument only".into()
            }
            Some("original") => format!("Git revision {sha}"),
            _ if purpose == "review" => format!("Git revision {sha}"),
            _ => {
                labels.insert(sha, "[brief]".into());
                "no project checkout".into()
            }
        };
        Ok(format!("Reviewer {} · {material}", seat.to_uppercase()))
    };
    for p in view["points"].as_array_mut().into_iter().flatten() {
        let Some(source) = p["source"].as_str() else {
            continue; // Evidence expired.
        };
        p["citation"] = json!(describe(source)?);
        if let Some(other) = p["against"]["source"].as_str() {
            p["against"]["citation"] = json!(describe(other)?);
        }
        let number = p["number"].as_u64().context("missing point")?;
        for past in p
            .get_mut("past")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            // Carried decisions need not contain the old job ID.
            let check: Option<String> = db
                .query_row(
                    "SELECT check_job FROM points WHERE review=?1 AND num=?2 AND ?3=1
                 UNION ALL SELECT job FROM reassessments WHERE review=?1 AND num=?2 AND version=?3",
                    params![
                        past["review"].as_str(),
                        number,
                        past["version"].as_u64().unwrap_or(1)
                    ],
                    |r| r.get(0),
                )
                .optional()?;
            past["citation"] = json!(match check {
                Some(job) => describe(&job)?,
                None => "Earlier reviewer not recorded".into(),
            });
        }
        p["check_citation"] = json!(match p["check_job"].as_str() {
            Some(job) => describe(job)?,
            None => "Carried forward without a separate check".into(),
        });
    }
    // A reply may echo a launch marker. Replace only known tokens, never
    // unrelated UUIDs or Git hashes cited by the author.
    let record = markdown(&view, true);
    let mut out = String::with_capacity(record.len());
    let mut replaced = false;
    let delimiter = |c: char| !c.is_ascii_hexdigit() && c != '-';
    for word in record.split_inclusive(delimiter) {
        let key = word.trim_end_matches(delimiter);
        if let Some(label) = labels.get(key) {
            out.push_str(label);
            out.push_str(&word[key.len()..]);
            replaced = true;
        } else {
            out.push_str(word)
        }
    }
    if replaced {
        out.push_str("\nInternal references in the text were replaced with labels in brackets.\n");
    }
    Ok(out)
}
