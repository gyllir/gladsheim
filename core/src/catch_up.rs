//! A local owner's explicit reading position, never a delivery acknowledgement.
use super::*;
use rusqlite::OptionalExtension;

fn shown(job: &Value) -> bool {
    job["state"] == "done" && job["answer"].is_string() && job["omission"].is_null()
}
// Keep the room in speaking order. Bookmarks follow answers as they arrive.
// Older answers without an event retain their original order.
fn published(jobs: &[Value]) -> Vec<usize> {
    let mut order: Vec<_> = (0..jobs.len()).filter(|&i| shown(&jobs[i])).collect();
    order.sort_by_key(|&i| jobs[i]["answer_seq"].as_i64());
    order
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
    let order = published(jobs);
    let start = order
        .iter()
        .position(|&i| jobs[i]["job"] == view["last_read"])
        .map_or(0, |i| i + 1);
    if let Some(job) = through {
        let at = order
            .iter()
            .position(|&i| jobs[i]["job"] == job)
            .context("expected a visible answer in this room")?;
        if at >= start {
            db.execute("INSERT INTO bookmarks VALUES(?,?) ON CONFLICT(review) DO UPDATE SET job=excluded.job",params![id,job])?;
        }
        return Ok(json!({"id":id}));
    }
    let entries = order[start..]
        .iter()
        .map(|&i| &jobs[i])
        .map(|j| {
            json!({
                "seat":j["seat"],"job":j["job"],"author":channel::short_author(j),
                "answer":j["answer"],"question":followup(&view,j)
            })
        })
        .collect::<Vec<_>>();
    let points = points::unresolved(&view);
    Ok(json!({"id":id,"new":entries,"points":points,"question":view["question"]}))
}
pub(super) fn annotate(db: &Connection, id: &str, jobs: &[Value], view: &mut Value) -> Result<()> {
    let prior: Option<String> = db
        .query_row("SELECT job FROM bookmarks WHERE review=?", [id], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(last) = prior {
        let order = published(jobs);
        if let Some(pos) = order.iter().position(|&i| jobs[i]["job"] == last) {
            view["last_read"] = json!(last);
            view["unread"] = json!(order.len() - pos - 1);
        }
    }
    Ok(())
}

/// Index into the full turn list, including any omitted or pending turns.
/// A room without a bookmark has no recorded unread boundary.
pub fn first_unread(view: &Value) -> Option<usize> {
    let jobs = view["jobs"].as_array()?;
    let last = view["last_read"].as_str()?;
    let order = published(jobs);
    let pos = order.iter().position(|&i| jobs[i]["job"] == last)?;
    order[pos + 1..].iter().copied().min()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unread_starts_in_speaking_order() {
        let view = json!({"last_read":"old","jobs":[
            {"job":"old","state":"done","answer":"old","answer_seq":1},
            {"job":"a","state":"done","answer":"later","answer_seq":3},
            {"job":"b","state":"done","answer":"earlier","answer_seq":2}
        ]});
        assert_eq!(first_unread(&view), Some(1));
    }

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
