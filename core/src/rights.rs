//! What the owner may do in a room right now, with a reason a surface can word.
//! Surfaces read `can`; none of them judges phase, pause or budget itself.
use super::*;

const OK: &str = "ok";

fn unfinished(jobs: &[Value]) -> impl Iterator<Item = &Value> {
    jobs.iter().filter(|j| j["state"] != "done")
}

/// A fresh client whose start is unknown. Its turn can be withdrawn.
fn unanswered_voice(jobs: &[Value]) -> Option<&Value> {
    mention::latest(jobs).filter(|j| {
        j["voice"].is_object() && matches!(j["state"].as_str(), Some("ready" | "uncertain"))
    })
}

/// A question among participants that nobody started gives way to the owner.
pub(super) fn busy(jobs: &[Value]) -> bool {
    unfinished(jobs).any(|j| j["state"] != "ready" || !j["asked_by"].is_string())
}

pub(super) fn annotate(view: &mut Value) -> Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs() as i64;
    view["can"] = read(view, now);
    Ok(())
}

fn read(view: &Value, now: i64) -> Value {
    let jobs = view["jobs"].as_array().map_or(&[][..], Vec::as_slice);
    let seats = view["participants"].as_array().map_or(0, Vec::len) as i64;
    let remaining = view["remaining"].as_i64().unwrap_or(0);
    let phase = view["phase"].as_str().unwrap_or_default();
    let busy = busy(jobs);
    let running = if !matches!(phase, "blind" | "open") {
        "closed"
    } else if view["paused"] == true {
        "paused"
    } else {
        OK
    };
    let alive = if running == OK
        && view["project_test"]["running"] != true
        && view["deadline"].as_i64().unwrap_or(0) <= now
    {
        "expired"
    } else {
        running
    };
    let open = if alive == OK && phase == "blind" {
        "blind"
    } else {
        alive
    };
    let turns = |n: i64, state: &'static str| {
        if state == OK && remaining < n {
            "budget"
        } else {
            state
        }
    };
    let idle = |state: &'static str| if state == OK && busy { "busy" } else { state };
    // Recording needs no turn and no time left.
    let record = if running == OK && phase == "blind" {
        "blind"
    } else {
        idle(running)
    };
    let editable = if matches!(phase, "blind" | "open") {
        OK
    } else {
        "closed"
    };
    json!({
        "ask": turns(seats, idle(open)),
        "ask_one": turns(1, idle(open)),
        // One question may wait for the running round.
        "queue": turns(seats, open),
        "reveal": if phase == "open" { "revealed" } else { idle(running) },
        "partial": phase == "blind" && running == OK
            && jobs.iter().all(|j| matches!(j["state"].as_str(), Some("ready" | "done")))
            && jobs.iter().any(|j| j["state"] == "ready")
            && jobs.iter().any(|j| j["state"] == "done" && j["omission"].is_null()),
        "record": record,
        "interrupt": if phase == "blind" && view["project_test"]["running"] != true { "blind" } else if running != OK { running }
            else if busy { OK } else { "idle" },
        "edit": editable,
        "unrequest": if unanswered_voice(jobs).is_some() { OK } else { "none" },
        "continue": if phase == "decided" { OK } else { "undecided" },
    })
}

/// How a round of these turns stands. `failed` covers everything that needs
/// the owner: nothing restarts by itself.
pub(super) fn round(view: &Value, wanted: &[String], now: i64) -> Result<Value> {
    let jobs = view["jobs"].as_array().context("missing jobs")?;
    let round: Vec<&Value> = jobs
        .iter()
        .filter(|j| wanted.iter().any(|w| j["job"] == *w))
        .collect();
    ensure!(
        !round.is_empty()
            && round.len() == wanted.len()
            && round.iter().zip(wanted).all(|(j, w)| j["job"] == *w),
        "These turns are not a round of this room"
    );
    let finished = round.iter().all(|j| j["state"] == "done");
    let ended = match view["phase"].as_str() {
        Some("blind" | "open") => false,
        // Nothing of this round is missing, the owner has only moved on.
        Some("decided" | "superseded") => !finished,
        _ => true,
    };
    let failed = ended
        || round.iter().any(|j| {
            j["state"] == "uncertain"
                || j["not_sent"].is_object()
                || j["omission"].is_string()
                    && !matches!(j["failure"].as_str(), Some("provider" | "empty"))
        })
        || (!finished
            && view["project_test"]["running"] != true
            && view["deadline"].as_i64().unwrap_or(0) <= now);
    let reason = if let Some(voice) = unanswered_voice(jobs) {
        // The client never got the request, so its delivery is known.
        if voice["not_sent"].is_object() {
            "not_sent"
        } else {
            "start_unknown"
        }
    } else if round
        .iter()
        .any(|j| j["voice"].is_object() && voice::withdrawn(j))
    {
        "withdrawn"
    } else {
        "incomplete"
    };
    Ok(if failed {
        json!({"state":"failed","reason":reason})
    } else if finished {
        json!({"state":"finished"})
    } else {
        json!({"state":"running"})
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(phase: &str, states: &[&str]) -> Value {
        let jobs: Vec<Value> = states
            .iter()
            .enumerate()
            .map(|(i, s)| json!({"job":format!("j{i}"),"state":s}))
            .collect();
        json!({"phase":phase,"paused":false,"remaining":4,"deadline":100,"jobs":jobs,
            "participants":[{"seat":"a"},{"seat":"b"}]})
    }

    #[test]
    fn project_test_can_be_interrupted_before_the_room_clock_starts() -> Result<()> {
        let mut view = room("blind", &["queued"]);
        view["deadline"] = Value::Null;
        view["project_test"] = json!({"running":true});
        assert_eq!(read(&view, 200)["interrupt"], "ok");
        assert_eq!(round(&view, &["j0".into()], 200)?["state"], "running");
        view["paused"] = json!(true);
        assert_eq!(read(&view, 200)["interrupt"], "paused");
        Ok(())
    }

    #[test]
    fn one_reason_per_action() {
        let can = |v: &Value| read(v, 50);
        let idle = can(&room("open", &["done", "done"]));
        for (action, want) in [
            ("ask", "ok"),
            ("queue", "ok"),
            ("reveal", "revealed"),
            ("record", "ok"),
            ("interrupt", "idle"),
            ("unrequest", "none"),
            ("continue", "undecided"),
        ] {
            assert_eq!(idle[action], want, "{action}");
        }
        let busy = can(&room("open", &["done", "reserved"]));
        assert_eq!(
            (&busy["ask"], &busy["queue"], &busy["interrupt"]),
            (&json!("busy"), &json!("ok"), &json!("ok"))
        );
        let blind = can(&room("blind", &["done", "done"]));
        assert_eq!(
            (&blind["ask"], &blind["reveal"], &blind["record"]),
            (&json!("blind"), &json!("ok"), &json!("blind"))
        );
        assert_eq!(can(&room("blind", &["reserved"]))["reveal"], "busy");
        let mut low = room("open", &["done"]);
        low["remaining"] = json!(1);
        assert_eq!(can(&low)["ask"], "budget");
        assert_eq!(can(&low)["ask_one"], "ok");
        low["paused"] = json!(true);
        assert_eq!(can(&low)["ask"], "paused");
        assert_eq!(read(&room("open", &["done"]), 100)["ask"], "expired");
        assert_eq!(read(&room("open", &["done"]), 100)["record"], "ok");
        let closed = can(&room("decided", &["done"]));
        assert_eq!(
            (&closed["ask"], &closed["edit"], &closed["continue"]),
            (&json!("closed"), &json!("closed"), &json!("ok"))
        );
        // A participant's unstarted question does not block the owner.
        let mut asked = room("open", &["done", "ready"]);
        asked["jobs"][1]["asked_by"] = json!("a");
        assert_eq!(can(&asked)["ask"], "ok");
    }

    #[test]
    fn a_round_fails_for_a_reason() -> Result<()> {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let both = ids(&["j0", "j1"]);
        let v = room("open", &["done", "reserved"]);
        assert_eq!(round(&v, &both, 50)?["state"], "running");
        assert_eq!(round(&v, &both, 100)?["reason"], "incomplete");
        assert_eq!(round(&v, &ids(&["j0"]), 100)?["state"], "finished");
        assert!(round(&v, &ids(&["j1", "j0"]), 50).is_err());
        assert!(round(&v, &ids(&["j0", "gone"]), 50).is_err());
        assert!(round(&v, &[], 50).is_err());
        let mut v = room("open", &["done", "uncertain"]);
        v["jobs"][1]["voice"] = json!({"kind":"check"});
        assert_eq!(
            round(&v, &ids(&["j1"]), 50)?,
            json!({"state":"failed","reason":"start_unknown"})
        );
        v["jobs"][1]["state"] = json!("ready");
        v["jobs"][1]["not_sent"] = json!({"provider":"claude"});
        assert_eq!(round(&v, &ids(&["j1"]), 50)?["reason"], "not_sent");
        v["jobs"][1]["not_sent"] = Value::Null;
        v["jobs"][1]["state"] = json!("done");
        v["jobs"][1]["omission"] = json!("missing");
        assert_eq!(round(&v, &ids(&["j1"]), 50)?["reason"], "withdrawn");
        v["jobs"][1]["failure"] = json!("usage_limit");
        v["jobs"][1]["native"] = json!({"state":"done"});
        assert_eq!(round(&v, &ids(&["j1"]), 50)?["reason"], "incomplete");
        assert_eq!(
            round(&room("stopped", &["done"]), &ids(&["j0"]), 50)?["state"],
            "failed"
        );
        // A decision ends the room after its round, so the round stays finished.
        let decided = room("decided", &["done", "done"]);
        assert_eq!(round(&decided, &both, 100)?["state"], "finished");
        Ok(())
    }
}
