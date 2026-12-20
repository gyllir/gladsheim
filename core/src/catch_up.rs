//! A local owner's explicit reading position, never a delivery acknowledgement.
use super::*;
use rusqlite::OptionalExtension;

fn shown(job: &Value) -> bool {
    job["state"] == "done" && job["answer"].is_string() && job["omission"].is_null()
}
pub(super) fn read(db: &Connection, id: &str, through: Option<&str>) -> Result<Value> {
    let view = state(db, id)?;
    ensure!(
        matches!(
            view["phase"].as_str(),
            Some("open" | "superseded" | "decided")
        ),
        "no public conversation yet"
    );
    let jobs = view["jobs"].as_array().context("missing turns")?;
    let start = position(db, id, jobs)?.unwrap_or(0);
    if let Some(job) = through {
        let at = jobs
            .iter()
            .position(|j| j["job"] == job && shown(j))
            .context("expected a visible answer in this room")?;
        if at >= start {
            db.execute("INSERT INTO bookmarks VALUES(?,?) ON CONFLICT(review) DO UPDATE SET job=excluded.job",params![id,job])?;
        }
        return Ok(json!({"id":id}));
    }
    let entries = jobs[start..]
        .iter()
        .filter(|j| shown(j))
        .map(|j| {
            json!({
                "seat":j["seat"],"job":j["job"],"author":channel::short_author(j),
                "answer":j["answer"],"question":followup(&view,j)
            })
        })
        .collect::<Vec<_>>();
    let points = view["points"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| matches!(p["status"].as_str(), Some("open" | "deferred")))
        .collect::<Vec<_>>();
    Ok(json!({"id":id,"new":entries,"points":points,"question":view["question"]}))
}
fn position(db: &Connection, id: &str, jobs: &[Value]) -> Result<Option<usize>> {
    let prior: Option<String> = db
        .query_row("SELECT job FROM bookmarks WHERE review=?", [id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(prior
        .as_ref()
        .and_then(|job| jobs.iter().position(|j| j["job"] == job.as_str()))
        .map(|i| i + 1))
}
pub(super) fn annotate(db: &Connection, id: &str, jobs: &[Value], view: &mut Value) -> Result<()> {
    if let Some(pos) = position(db, id, jobs)? {
        view["last_read"] = jobs[pos - 1]["job"].clone();
        view["unread"] = json!(jobs[pos..].iter().filter(|j| shown(j)).count());
    }
    Ok(())
}

/// Index into the full turn list, including any omitted or pending turns.
/// A room without a bookmark has no recorded unread boundary.
pub fn first_unread(view: &Value) -> Option<usize> {
    let jobs = view["jobs"].as_array()?;
    let last = view["last_read"].as_str()?;
    let start = jobs.iter().position(|j| j["job"] == last)? + 1;
    jobs.iter()
        .enumerate()
        .skip(start)
        .find(|(_, j)| shown(j))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reenter_at_the_first_visible_turn_after_the_bookmark() {
        let mut view = json!({"jobs":[
            {"job":"a","state":"done","answer":"old"},
            {"job":"b","state":"done","answer":"skipped","omission":"declined"},
            {"job":"c","state":"done","answer":"first"},
            {"job":"d","state":"done","answer":"last"},
            {"job":"e","state":"reserved"}
        ]});
        assert_eq!(first_unread(&view), None);
        view["last_read"] = json!("a");
        assert_eq!(first_unread(&view), Some(2));
        view["last_read"] = json!("d");
        assert_eq!(first_unread(&view), None);
        view["last_read"] = json!("missing");
        assert_eq!(first_unread(&view), None);
    }
}
