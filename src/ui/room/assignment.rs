use super::*;
use gladsheim_core::work::Command;

pub(super) fn open(home: &Path, id: &str, view: &Value) -> Result<String> {
    let work = |command| {
        call(
            home,
            Action::Work {
                id: id.into(),
                command,
            },
        )
    };
    let mut order = work(Command::Status)?;
    if matches!(
        field(&order["state"]),
        "none" | "cancelled" | "retired" | "rehearsed"
    ) {
        let Some(plan) = retry_form(
            "Implementation and review",
            "Writer first, reviewer second. Prefix a direct fix with +. No model starts here.",
            &mut [
                ("Assignment", String::new()),
                ("Red-green (on or off)", String::new()),
            ],
            |input| {
                let raw = input[0].trim();
                let direct = raw.starts_with('+')
                    || !view["decision"].is_string() && !view["points"].is_array();
                work(Command::Plan {
                    template: None,
                    criteria: None,
                    instruction: raw.trim_start_matches('+').trim().into(),
                    direct,
                    red_green: match input[1].trim() {
                        "" | "off" => false,
                        "on" => true,
                        _ => anyhow::bail!("Choose red-green on or off"),
                    },
                })
            },
        )?
        else {
            return Ok("No assignment created.".into());
        };
        order = plan;
    }
    let mut error = String::new();
    let mut previous = String::new();
    let mut retry = std::collections::BTreeMap::<String, String>::new();
    loop {
        let summary = field(&order["summary"]);
        if order["state"] != "draft" {
            let mut report = provider_limits::scheduled(&order)
                + &provider_limits::lines(&order["limits"])
                + summary;
            if let Some(output) = order["result"]["base_test"]["test_output"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                report.push_str(&format!("\nBase test output\n{output}"));
            }
            if let Some(output) = order["result"]["setup"]["test_output"]
                .as_str()
                .filter(|s| !s.is_empty())
            {
                report.push_str(&format!("\nProject setup output\n{output}"));
            }
            for record in order["result"]["history"].as_array().into_iter().flatten() {
                if let Some(output) = record["test_output"].as_str().filter(|s| !s.is_empty()) {
                    let kind = if record["test_status"] == "setup failed" {
                        "setup"
                    } else {
                        "test"
                    };
                    report.push_str(&format!("\nProject {kind} output\n{output}"));
                }
                if let Some(output) = record["red_green_output"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                {
                    report.push_str(&format!("\nRed-green output\n{output}"));
                }
                if let Some(diff) = record["diff"].as_str() {
                    let tests = if record["revision"] == order["result"]["reviewed"]
                        && order["diff"].is_object()
                    {
                        &order["diff"]["changed_tests"]
                    } else {
                        &record["changed_tests"]
                    };
                    report.push_str(&gladsheim_core::work::test_list(tests));
                    let diff = if record["revision"] == order["result"]["reviewed"] {
                        order["diff"]["text"].as_str().unwrap_or(diff)
                    } else {
                        diff
                    };
                    report.push_str(&format!("\n{}\n{diff}", field(&record["revision"])));
                }
            }
            if let Some(path) = order["result"]["checkout"].as_str() {
                report.push_str(&format!("\nLocal checkout {path}"));
            }
            if !setup::work_result(field(&order["state"]), &report)? {
                return Ok("No change.".into());
            }
            let state = field(&order["state"]);
            if !matches!(
                state,
                "running" | "paused" | "queued" | "held" | "uncertain" | "complete" | "accepted"
            ) {
                return Ok(format!("Assignment · {state}"));
            }
            let question = order["result"]["answer_stamp"]
                .as_str()
                .filter(|_| order["result"]["awaiting_answer"] == true);
            let hint = match state {
                "held" if order["continuation"].is_object() => {
                    "cancel removes the scheduled continuation · Esc back"
                }
                "held" if order["result"]["limit_job"].is_string() => {
                    "resume at reset uses one more turn · stop ends the assignment · Esc back"
                }
                "held" if question.is_some() => {
                    "answer TEXT continues with the same profile · stop ends the assignment · Esc back"
                }
                "accepted" => {
                    "adopt puts this work on a new branch in your checkout · handover shows push commands · Esc back"
                }
                "complete" => {
                    "accept records approval of this local revision · stop declines · Esc back"
                }
                "running" | "queued" => {
                    "pause stops before the next handover · stop ends the assignment · Esc back"
                }
                "paused" => "resume continues the handover · stop ends the assignment · Esc back",
                _ => "stop closes this attempt and retains the work · Esc back",
            };
            let mut fields = vec![("Command", String::new())];
            if state == "complete" {
                fields.push(("Acceptance reason (optional)", String::new()));
            }
            // An answer can be long. It stays in the form until it was taken.
            let done = retry_form("Implementation controls", hint, &mut fields, |v| {
                let command = match v[0].as_str() {
                    "adopt" | "handover" if state == "accepted" => {
                        let ticket = field(&order["plan"]["ticket"]);
                        let message = match adopt(home, id, ticket, v[0] == "handover") {
                            Ok(message) => message,
                            Err(e) => {
                                setup::read("Accepted work", "Not changed", &format!("{e:#}"))?;
                                "No change.".into()
                            }
                        };
                        return Ok(json!(message));
                    }
                    _ if state == "accepted" => return Ok(json!("No change.")),
                    "accept" if state == "complete" => Command::Accept {
                        reason: v.get(1).cloned(),
                        revision: field(&order["result"]["reviewed"]).into(),
                        stamp: field(&order["stamp"]).into(),
                    },
                    line if question.is_some() && line.starts_with("answer ") => Command::Answer {
                        text: line[7..].trim().into(),
                        expected: question.map(String::from),
                    },
                    "pause" => Command::Pause,
                    "resume" => Command::Resume,
                    "resume at reset" | "cancel" => {
                        let cancel = v[0] == "cancel";
                        let out = work(Command::ResumeWith(continuation::Options {
                            at_reset: !cancel,
                            cancel,
                        }))?;
                        return Ok(json!(provider_limits::scheduled(&out)));
                    }
                    "stop" => Command::Cancel {
                        stamp: field(&order["stamp"]).into(),
                    },
                    "" => return Ok(json!("No change.")),
                    _ => bail!("Not a command here. {hint}"),
                };
                let out = work(command)?;
                Ok(json!(format!("Assignment · {}", field(&out["state"]))))
            })?;
            return Ok(done.map_or("No change.".into(), |text| field(&text).to_owned()));
        }
        let seats = order["seat_profiles"]
            .as_object()
            .map(|options| {
                options
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("/")
                    .to_uppercase()
            })
            .unwrap_or_default();
        let stamp = field(&order["stamp"]).to_string();
        if order["missing"].as_array().is_some_and(Vec::is_empty) && error.is_empty() {
            if setup::work(
                format!("{}\n{summary}", field(&order["secret_notice"])),
                order["plan"]["transport"] == "native",
            )? {
                let result = work(Command::Approve { stamp })?;
                return Ok(if result["state"] == "rehearsed" {
                    "Assignment · rehearsed only. No model ran or changed the project.".into()
                } else {
                    format!(
                        "Assignment · {} · Press 8 for progress.",
                        field(&result["state"])
                    )
                });
            }
        } else if order["missing"].as_array().is_some_and(|m| !m.is_empty()) {
            let keys: Vec<String> = order["missing"]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| field(k).to_owned())
                .collect();
            if keys.iter().any(|k| k == "base") {
                let plan = &order["plan"];
                let point = &plan["choices"][field(&plan["reference"])];
                let mut commits = vec![
                    ("Point commit  ", &point["revision"]),
                    ("Room commit   ", &plan["room_revision"]),
                ];
                // Approval needs a working copy of the base in this room.
                if order["point_copy"] == false {
                    commits.remove(0);
                }
                let mut options: Vec<_> = commits
                    .iter()
                    .map(|(name, commit)| {
                        (
                            format!("{name} {}", field(commit)),
                            field(&plan["task"]).into(),
                        )
                    })
                    .collect();
                options.push(("Discard draft".into(), "No assignment will start.".into()));
                let Some(i) = setup::choose("Choose the assignment base", options)? else {
                    return Ok("Draft saved. Press 8 to return.".into());
                };
                if i == commits.len() {
                    work(Command::Cancel { stamp })?;
                    return Ok("Assignment cancelled.".into());
                }
                order = work(Command::Set {
                    field: "base".into(),
                    value: field(commits[i].1).into(),
                    expected: Some(stamp),
                })?;
                continue;
            }
            let fields: Vec<_> = keys
                .iter()
                .map(|key| {
                    let label = match key.as_str() {
                        "reference" => "Decision or point ID",
                        "writer" => "Profile writer",
                        "reviewer" => "Profile reviewer",
                        "criteria" => "What must pass?",
                        _ => "Scope",
                    };
                    (label, retry.get(key).cloned().unwrap_or_default())
                })
                .collect();
            if keys.iter().any(|k| k == "reference") && error.is_empty() {
                setup::read(
                    "Choose a decision",
                    "Use the ID next to the decision in the next form",
                    summary,
                )?;
            }
            let options = if seats.is_empty() {
                "F2 Claude, F3 Codex. Type drop in the first field to discard.".to_string()
            } else {
                format!("Seats {seats} or F2 Claude, F3 Codex. Type drop to discard.")
            };
            let hint = if error.is_empty() { &options } else { &error };
            let Some(values) = form("Complete the assignment", hint, &fields)? else {
                return Ok("Draft saved. Press 8 to return.".into());
            };
            if values[0].trim() == "drop" {
                work(Command::Cancel { stamp })?;
                return Ok("Assignment cancelled.".into());
            }
            retry = keys.iter().cloned().zip(values).collect();
            error.clear();
            for key in keys {
                let value = retry[&key].trim();
                if value.is_empty() {
                    error = format!("Fill in {key} or press Esc to keep the draft.");
                    break;
                }
                match work(Command::Set {
                    field: key.clone(),
                    value: value.into(),
                    expected: Some(field(&order["stamp"]).into()),
                }) {
                    Ok(new) => order = new,
                    Err(err) => {
                        error = format!("{key} · {err}");
                        break;
                    }
                }
            }
            continue;
        }
        let example = if let Some(first) = seats.split('/').find(|s| !s.is_empty()) {
            format!("Seats {seats} · writer {first} · reference p1 · fixes 0 · drop discards")
        } else {
            "Example: reference p1 · fixes 0 · drop discards. Esc keeps draft.".to_string()
        };
        let hint = if error.is_empty() { &example } else { &error };
        let Some(v) = form("Adjust one field", hint, &[("Field and value", previous)])? else {
            return Ok("Draft saved. Press 8 to return.".into());
        };
        previous = v[0].trim().to_owned();
        if previous == "drop" {
            work(Command::Cancel { stamp })?;
            return Ok("Assignment cancelled.".into());
        }
        let (key, value) = previous.split_once(' ').unwrap_or(("", ""));
        match work(Command::Set {
            field: key.into(),
            value: value.into(),
            expected: Some(stamp),
        }) {
            Ok(new) => {
                order = new;
                error.clear();
                previous.clear();
            }
            Err(err) => error = err.to_string(),
        }
    }
}

/// Input and display only: `adopt::run` offers what is known, previews,
/// checks the approval and names every step.
fn adopt(home: &Path, id: &str, ticket: &str, handover: bool) -> Result<String> {
    use gladsheim_core::adopt::{Op, run};
    let run = |op| run(op, crate::channel::sources(home), |a| call(home, a));
    let (id, ticket) = (id.to_string(), Some(ticket.to_string()));
    if handover {
        let plan = run(Op::Handover {
            id,
            source: None,
            branch: None,
            remote: "origin".into(),
            ticket,
        })?;
        setup::read(
            "Handover",
            "Commands for you to run. Nothing was sent.",
            &format!(
                "{}\n{}",
                field(&plan["handover"]["secret_notice"]),
                field(&plan["handover"]["summary"])
            ),
        )?;
        return Ok("Handover shown. Nothing was pushed.".into());
    }
    let offer = run(Op::Offer {
        id: id.clone(),
        ticket: ticket.clone(),
    })?;
    let names: Vec<_> = offer["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| (field(&s["name"]).to_string(), field(&s["path"]).to_string()))
        .collect();
    // One fitting checkout needs no question; none is explained by the core.
    let mut chosen = 0;
    let source = if names.len() > 1 {
        let Some(i) = setup::choose("Adopt   ·   choose your checkout", names.clone())? else {
            return Ok("No change.".into());
        };
        chosen = i;
        Some(names[i].0.clone())
    } else {
        None
    };
    let Some(v) = form(
        "Adopt the accepted work",
        "One new commit with the reviewed content. Target empty: the branch checked out there.",
        &[
            ("New branch", field(&offer["branch"]).into()),
            ("Target branch", String::new()),
            ("Author", field(&offer["sources"][chosen]["author"]).into()),
            ("Commit message", field(&offer["message"]).into()),
        ],
    )?
    else {
        return Ok("No change.".into());
    };
    let filled = |s: &String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    let request = |approve| Op::Branch {
        id: id.clone(),
        revision: None,
        source: source.clone(),
        branch: filled(&v[0]),
        onto: filled(&v[1]),
        author: filled(&v[2]),
        message: filled(&v[3]),
        ticket: ticket.clone(),
        approve,
    };
    let preview = run(request(None))?;
    let p = &preview["preview"];
    let text = field(&p["summary"]);
    setup::read(
        "Adopt this commit?",
        "Read the whole preview before deciding",
        text,
    )?;
    if !repositories::confirm("Adopt this commit?", "Adopt", text)? {
        return Ok("No change.".into());
    }
    let done = run(request(p["approval"].as_str().map(String::from)))?;
    let steps: Vec<_> = done["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(field)
        .collect();
    setup::read(
        "Adopted",
        "Nothing was merged or pushed.",
        &format!("{}\n{}", field(&done["message"]), steps.join("\n")),
    )?;
    Ok(format!(
        "Adopted · branch {} in {}",
        field(&done["branch"]),
        field(&done["source"])
    ))
}
