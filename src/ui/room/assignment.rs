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
    if matches!(field(&order["state"]), "none" | "cancelled" | "rehearsed") {
        let Some(input) = form(
            "Implementation and review",
            "Writer first, reviewer second. Prefix a direct fix with +. No model starts here.",
            &[("Assignment", String::new())],
        )?
        else {
            return Ok("No assignment created.".into());
        };
        let raw = input[0].trim();
        let direct =
            raw.starts_with('+') || !view["decision"].is_string() && !view["points"].is_array();
        order = work(Command::Plan {
            instruction: raw.trim_start_matches('+').trim().into(),
            direct,
        })?;
    }
    let mut error = String::new();
    let mut previous = String::new();
    let mut retry = std::collections::BTreeMap::<String, String>::new();
    loop {
        let summary = field(&order["summary"]);
        if order["state"] != "draft" {
            let mut report = summary.to_string();
            for record in order["result"]["history"].as_array().into_iter().flatten() {
                if let Some(diff) = record["diff"].as_str() {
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
                "running" | "paused" | "queued" | "held" | "uncertain" | "complete"
            ) {
                return Ok(format!("Assignment · {state}"));
            }
            let hint = match state {
                "complete" => {
                    "accept records approval of this local revision · stop declines · Esc back"
                }
                "running" | "queued" => {
                    "pause stops before the next handover · stop ends the assignment · Esc back"
                }
                "paused" => "resume continues the handover · stop ends the assignment · Esc back",
                _ => "stop closes this attempt and retains the work · Esc back",
            };
            let Some(v) = form(
                "Implementation controls",
                hint,
                &[("Command", String::new())],
            )?
            else {
                return Ok("No change.".into());
            };
            let command = match v[0].as_str() {
                "accept" if state == "complete" => Command::Accept {
                    revision: field(&order["result"]["reviewed"]).into(),
                    stamp: field(&order["stamp"]).into(),
                },
                "pause" => Command::Pause,
                "resume" => Command::Resume,
                "stop" => Command::Cancel {
                    stamp: field(&order["stamp"]).into(),
                },
                _ => return Ok("No change.".into()),
            };
            let out = work(command)?;
            return Ok(format!("Assignment · {}", field(&out["state"])));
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
            if setup::work(summary.into(), order["plan"]["transport"] == "native")? {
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
