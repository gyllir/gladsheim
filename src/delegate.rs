//! Preview a session handover or wait for its assignment.
use super::*;
use gladsheim_core::work::{Command, delegate::Request};
use std::time::Instant;

/// The verdicts on the latest commit. An earlier one says nothing about it.
fn reviews(result: &Value) -> &[Value] {
    let history = result["history"].as_array().map_or(&[][..], Vec::as_slice);
    let last = history.iter().rposition(|h| h["role"] == "writer");
    &history[last.map_or(0, |i| i + 1)..]
}

pub fn run(home: &Path, req: Request) -> Result<Value> {
    let wait = Duration::from_secs(req.seconds.into());
    let mut order = call(home, Action::Delegate(req))?;
    if order["sent"] != true {
        return Ok(order);
    }
    let room = order["room"].as_str().context("missing room")?.to_owned();
    let ticket = order["ticket"].clone();
    let begun = Instant::now();
    let mut last = String::new();
    while matches!(order["state"].as_str(), Some("queued" | "running")) {
        let step = order["progress"]["last"].as_str().unwrap_or_default();
        let line = format!(
            "Room {room} · {} · {} · {} calls started · {step}",
            order["state"].as_str().unwrap_or_default(),
            order["result"]["next"].as_str().unwrap_or_default(),
            order["result"]["started"]
        );
        if line != last {
            eprintln!("{}s · {line}", begun.elapsed().as_secs());
            last = line;
        }
        if begun.elapsed() >= wait {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
        order = call(
            home,
            Action::Work {
                id: room.clone(),
                command: Command::Status,
            },
        )
        .with_context(|| format!("Check room {room} with gladsheim work {room} status"))?;
        ensure!(
            order["plan"]["ticket"] == ticket,
            "A later assignment exists. See gladsheim work {room} history"
        );
    }
    let result = &order["result"];
    let latest = |role: &str| {
        result["history"]
            .as_array()
            .into_iter()
            .flatten()
            .rev()
            .find(|h| h["role"] == role)
            .unwrap_or(&Value::Null)
    };
    let reviews = reviews(result);
    let review = reviews.last().unwrap_or(&Value::Null);
    let state = order["state"]
        .as_str()
        .context("missing assignment state")?;
    let status = format!("Inspect under 8 or run gladsheim work {room} status.");
    let adopt = format!(
        "gladsheim adopt branch {room} --ticket {}",
        ticket.as_str().context("missing ticket")?
    );
    let next = match state {
        "complete" => format!(
            "Inspect the diff under 8 in the terminal and accept there or run gladsheim work {room} accept {} {}\nAfter acceptance, preview adoption with {adopt}.",
            result["reviewed"]
                .as_str()
                .context("missing reviewed commit")?,
            order["stamp"].as_str().context("missing stamp")?
        ),
        "accepted" => format!("Preview adoption with {adopt}."),
        "paused" => format!(
            "Paused before the next handover. {status} To continue, run gladsheim work {room} resume."
        ),
        "held" if result["awaiting_answer"] == true => format!(
            "Use gladsheim work {room} answer TEXT or cancel with gladsheim work {room} cancel {}.",
            order["stamp"].as_str().unwrap_or_default()
        ),
        "held" if result["awaiting_answer"] == false => format!(
            "An answer cannot continue this assignment. End it with gladsheim work {room} cancel {} and start again.",
            order["stamp"].as_str().unwrap_or_default()
        ),
        "held" if review["verdict"] == "question" && review["answer"].is_null() => format!(
            "{} Then end this attempt with gladsheim work {room} cancel {} and start again.",
            review["next_step"].as_str().unwrap_or(&status),
            order["stamp"].as_str().unwrap_or_default()
        ),
        "held" if result["limit_job"].is_string() => format!(
            "{status} If enough calls are left, continue after the reset with gladsheim work {room} resume --at-reset. To end it, run gladsheim work {room} cancel {}.",
            order["stamp"].as_str().unwrap_or_default()
        ),
        "held" | "uncertain" => format!(
            "{status} Check the retained working copy before cancelling with gladsheim work {room} cancel {}.",
            order["stamp"].as_str().unwrap_or_default()
        ),
        _ => status,
    };
    Ok(
        json!({"criterion_table":order["criterion_table"],"sent":true,"room":room,"ticket":ticket,"state":state,"stamp":order["stamp"],
        "revision":result["revision"],"started":result["started"],"message":result["message"],
        "red_green":latest("writer")["red_green"],"changed_tests":latest("writer")["changed_tests"],
        "base_failed":result["base_test"]["test_status"]=="failed","summary":latest("writer")["summary"],
        "answer_stamp":result["answer_stamp"],"tests":latest("writer")["tests"],"verdict":review["verdict"],"reason":review["reason"],"next_step":review["next_step"],"finding":review["finding"],
        "coverage":review["coverage"],"reviews":reviews,"reviewed":review["revision"],"next":next}),
    )
}

pub fn text(out: &Value) -> String {
    let s = |k: &str| out[k].as_str().unwrap_or("pending");
    if out["sent"] == true {
        let mut lines = vec![format!(
            "Room {} · {} · {} calls\nCommit {}\nProject test {}",
            s("room"),
            s("state"),
            out["started"],
            s("revision"),
            s("tests")
        )];
        if out["base_failed"] == true {
            lines.push("Project test already fails on the base.".into());
        }
        if out["red_green"].is_string() {
            lines.push(gladsheim_core::work::red_green_text(out));
        }
        if out["changed_tests"].is_array() {
            lines.push(gladsheim_core::work::test_list(&out["changed_tests"]));
        }
        if let Some(summary) = out["summary"].as_str() {
            lines.push(format!("Writer summary · {summary}"));
        }
        for review in out["reviews"].as_array().into_iter().flatten() {
            let f = |k: &str| review[k].as_str().unwrap_or("unknown");
            lines.push(format!(
                "Verdict {} by {}\nFinding {}",
                f("verdict"),
                f("profile"),
                f("finding")
            ));
            if review["verdict"] == "question" {
                lines.push(format!("Reason · {}", f("reason")));
            }
            if review["native"]["family_mismatch"] == true {
                lines.push(
                    review["native"]["model_note"]
                        .as_str()
                        .unwrap_or_default()
                        .into(),
                );
            }
            lines.push(gladsheim_core::coverage_text(&review["coverage"]));
        }
        if let Some(table) = out["criterion_table"].as_str() {
            lines.push(table.to_owned());
        }
        lines.push(format!(
            "{}\n{}",
            out["message"].as_str().unwrap_or_default(),
            s("next")
        ));
        return lines.join("\n");
    }
    let mut lines = vec![
        "Preview. Nothing started.".to_owned(),
        s("secret_notice").to_owned(),
        s("summary").to_owned(),
        format!(
            "Up to {} calls. Commit {} and its history from {}.",
            out["plan"]["budget"],
            s("revision"),
            s("repo")
        ),
    ];
    if let Some(files) = out["edits"].as_array() {
        lines.push(format!(
            "Included files from the session ({}). Ignored files stay out.",
            files.len()
        ));
        lines.extend(files.iter().filter_map(Value::as_str).map(String::from));
    } else {
        lines.push(format!(
            "Uncommitted files left out: {}. Use --with-edits to include them.",
            out["local_edits"]
        ));
    }
    lines.push(format!(
        "To start, repeat with --approve {} within 10 minutes.",
        s("code")
    ));
    lines.join("\n")
}

#[test]
fn a_verdict_belongs_to_the_latest_commit() {
    let mut result = json!({"history":[{"role":"writer","revision":"one"},
        {"role":"reviewer","revision":"one","verdict":"fix"}]});
    assert_eq!(reviews(&result)[0]["verdict"], "fix");
    let next = json!({"role":"writer","revision":"two","test_status":"failed"});
    result["history"].as_array_mut().unwrap().push(next);
    assert!(reviews(&result).is_empty());
    assert!(reviews(&Value::Null).is_empty());
}
