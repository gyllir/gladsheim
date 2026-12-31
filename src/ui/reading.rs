use super::*;

pub(super) fn name(view: &Value, seat: &str) -> String {
    if let Some(role) = view["setup"][seat].as_str() {
        return format!("{} · {role}", seat.to_uppercase());
    }
    let provider = view["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|j| j["seat"] == seat && j["native"]["provider"].is_string())
        .map(|j| field(&j["native"]["provider"]))
        .unwrap_or("");
    display_name(view, seat, provider)
}

pub(super) use gladsheim_core::channel::{author, display_name};
// Plain terminal typography. Leave code and unpaired delimiters intact.
pub(super) fn prose(answer: &str) -> String {
    let mut fence = None;
    let mut lines = answer
        .split('\n')
        .map(|line| {
            let trimmed = line.trim_start_matches(' ');
            let indent = line.len() - trimmed.len();
            if let Some((marker, count)) = fence {
                let close = trimmed.trim_end();
                if indent <= 3 && close.len() >= count && close.chars().all(|c| c == marker) {
                    fence = None;
                    return String::new();
                }
                return format!("    {line}");
            }
            if indent <= 3
                && let Some(marker @ ('`' | '~')) = trimmed.chars().next()
            {
                let count = trimmed.chars().take_while(|c| *c == marker).count();
                if count >= 3 {
                    fence = Some((marker, count));
                    return format!("    {}", &trimmed[count..]);
                }
            }
            if line.starts_with("    ") {
                return line.to_owned();
            }
            let mut line = line;
            let heading = line.trim_start_matches('#');
            if (1..=6).contains(&(line.len() - heading.len())) && heading.starts_with(' ') {
                line = heading.trim_start()
            }
            let mut out = String::new();
            while !line.is_empty() {
                if let Some((body, rest)) = ["`", "**"].into_iter().find_map(|m| {
                    let (body, rest) = line.strip_prefix(m)?.split_once(m)?;
                    if m == "**"
                        && (out.ends_with(char::is_alphanumeric)
                            || out.ends_with('_')
                            || body.starts_with(char::is_whitespace)
                            || body.ends_with(char::is_whitespace)
                            || rest.starts_with(char::is_alphanumeric)
                            || rest.starts_with('_'))
                    {
                        return None;
                    }
                    (!body.is_empty()).then_some((body, rest))
                }) {
                    out.push_str(body);
                    line = rest;
                } else {
                    let c = line.chars().next().unwrap();
                    out.push(c);
                    line = &line[c.len_utf8()..];
                }
            }
            out
        })
        .collect::<Vec<_>>();
    align_tables(&mut lines);
    lines.join("\n")
}

pub(super) fn title(view: &Value) -> &'static str {
    match field(&view["purpose"]) {
        "chat" => "Chat",
        "brainstorm" => "Brainstorm",
        "topic" => "Topic review",
        _ if view.is_null() => "Start here",
        _ if view["material"]["opening"] == "ordered" => "Git chat",
        _ => "Git review",
    }
}

pub(super) fn phase(view: &Value) -> &str {
    match field(&view["phase"]) {
        "blind" | "open" if view["paused"] == true => "paused",
        "blind" => "independent",
        "open" => "discussion",
        other => other,
    }
}

/// The order a shared question gets when it names none: the room's switch, else
/// what this kind of room has always used.
pub(super) fn order(view: &Value) -> &str {
    match view["order"].as_str() {
        Some(order) => order,
        None if matches!(field(&view["purpose"]), "chat" | "brainstorm") => "together",
        None => "round-robin",
    }
}

pub(super) fn order_label(view: &Value) -> String {
    match order(view) {
        "together" => "Together".into(),
        "d20" => "D20 each round".into(),
        // The status column is 24 wide.
        _ => format!(
            "Round robin, {} first",
            field(&view["first"]).to_uppercase()
        ),
    }
}

pub(super) fn seconds_left(view: &Value) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    view["deadline"].as_u64().unwrap_or(0).saturating_sub(now)
}

pub(super) fn time_left(view: &Value) -> String {
    // The progress of a room calls it `testing`.
    if view["project_test"]["running"] == true || view["testing"] == true {
        return "Project test running".into();
    }
    match seconds_left(view) {
        0 => "time expired".into(),
        n if n < 60 => format!("{n}s left"),
        n if n < 3600 => format!("{}m left", n.div_ceil(60)),
        n => format!("{}h {}m left", n / 3600, n % 3600 / 60),
    }
}

pub(super) fn guidance(view: &Value, native: bool) -> (&'static str, &'static str) {
    if view["project_test"]["running"] == true {
        return (
            "Project test running",
            "Pause or interrupt to end the test.",
        );
    }
    if view["paused"] == true && view["project_test"]["interrupted"] == true {
        return (
            "Test did not finish",
            "Resume and start the ready turns to continue without another test.",
        );
    }
    match room::commands(view, native)[0].0 {
        'U' if view["continuation"].is_object() => (
            "Continuation planned",
            "One more turn starts by itself at reset. Press Shift+U to cancel it.",
        ),
        'U' => (
            "Usage limit reached",
            "Press Shift+U for one more turn at reset, or continue with another client.",
        ),
        'l' if view["can"]["ask"] == "expired" => (
            "Time expired",
            "Press l to add time and keep this conversation. Extending the limit sends no messages.",
        ),
        's' => (
            "Ready to start",
            "Press s to choose the model and effort. Check the recipients, then press F5 to start.",
        ),
        'y' => (
            "Partial review",
            "Wait or press y to review available answers and mark unstarted ones missing.",
        ),
        'k' if view["jobs"]
            .as_array()
            .is_some_and(|js| js.iter().any(|j| j["state"] == "uncertain")) =>
        {
            (
                "Delivery uncertain",
                "Check delivery first. Press k to record no answer. The booked turn still counts.",
            )
        }
        'k' => (
            "Next participant",
            "Press k to pass the unstarted turn without spending a turn, or start it when ready.",
        ),
        'r' if view["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(room::missing) =>
        {
            (
                "Incomplete review",
                "Press r to reveal available contributions. Passed turns are marked.",
            )
        }
        'j' => (
            "Review a claim",
            "Press j for evidence, objections and decisions on a single point. The conversation stays open.",
        ),
        'm' => (
            "One participant",
            "Press Enter to reply. Each answer uses one turn.",
        ),
        'f' => (
            "Group discussion",
            "Use @ to ask one participant. Everyone sees the reply. A full round uses one turn per participant.",
        ),
        'r' if view["participants"]
            .as_array()
            .is_some_and(|p| p.len() != 2) =>
        {
            ("Ready to reveal", "Press r to read the independent review.")
        }
        'r' => (
            "Both answers are ready",
            "Press r to reveal the two independent answers together.",
        ),
        'u' => (
            "Review paused",
            "Press u to allow new starts. A reviewer already working can still finish.",
        ),
        '+' => (
            "Add to a running turn",
            "Press + then F5 to send to running fresh clients. Tab selects a seat. No turn used.",
        ),
        'x' if view["paused"] == false && view["phase"] == "open" => (
            "Mid-round correction",
            "Use + for a draft or press F5 in the form to send now. Pause prevents new starts. Interrupt drops outstanding replies and pauses the room.",
        ),
        'x' => (
            "Delivery uncertain",
            "Check the affected turn before retrying. Use the recovery command shown in the thread.",
        ),
        '@' if view["can"]["ask"] == "budget" => (
            "Ask one participant",
            "Use @name for one turn. Press l to add enough turns for everyone.",
        ),
        '@' if view["remaining"].as_u64().unwrap_or(0) >= 2
            && matches!(field(&view["purpose"]), "chat" | "brainstorm") =>
        {
            (
                "Continue the conversation",
                match order(view) {
                    "together" => {
                        "Type and press Enter. Everyone answers at the same time. @name asks one participant; @ in the command keys lists them. Esc reaches the command keys, m returns to writing. F2 opens the full form."
                    }
                    "d20" => {
                        "Type and press Enter. A D20 roll picks who answers first; the next one sees that reply. @name asks one participant. Esc reaches the command keys, O changes the order, m returns to writing."
                    }
                    _ => {
                        "Type and press Enter. Answers come in turn; the next one sees the reply before. @name asks one participant. Esc reaches the command keys, O changes the order, m returns to writing."
                    }
                },
            )
        }
        'a' if native && view["remaining"].as_u64().unwrap_or(0) >= 2 => (
            "Continue the conversation",
            "Enter to ask both. F4 while writing changes roles and sources. Press h for a moderator question or d to decide.",
        ),
        'a' if view["remaining"].as_u64().unwrap_or(0) >= 2 => (
            "Continue the conversation",
            match order(view) {
                "together" => {
                    "Press m to ask both at the same time or w to roll a D20. Use a or b for a single question, c for a cross-check or d to decide."
                }
                "d20" => {
                    "Press m to roll a D20 for the first speaker. The second reviewer sees the first reply. Use a or b for a single question, c for a cross-check or d to decide."
                }
                _ => {
                    "Press m to rotate the first speaker or w to roll a D20. The second reviewer sees the first reply. Use a or b for a single question, c for a cross-check or d to decide."
                }
            },
        ),
        'a' => (
            "Compare answers",
            "Use [ and ] to jump between answers. Ask A or B a question, or press c to have one check the other's answer. Press d to record your decision.",
        ),
        '!' => (
            "No turns left",
            "Press l to add turns and answer the open decision step. Use ! to stop the step or d to record a decision.",
        ),
        'd' => (
            "No turns left",
            "Press l to add turns here or d to record a decision. A reply uses one turn, a shared round uses one per person.",
        ),
        'e' => (
            "Decision recorded",
            "Export the decision and supporting answers to Markdown with e.",
        ),
        'p' | 'l' if !native => (
            "Manual review",
            "Use the CLI to return outstanding answers. This room refreshes automatically.",
        ),
        'p' | 'l' => (
            "Waiting for answers",
            "The thread updates automatically. You can leave with q and keep the review running.",
        ),
        _ if view["phase"] == "stopped" => (
            "Thread closed",
            "Select a thread, press g for chat, i for ideas, t for a topic review or n for Git.",
        ),
        _ => (
            "Start a conversation",
            "g starts a chat. i brainstorms ideas. t reviews a proposal. n reviews a Git revision.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_author() {
        let view = json!({"jobs":[{"seat":"a","native":{"provider":"claude"}},{"seat":"a","native":{"provider":"codex"}}]});
        assert_eq!(name(&view, "a"), "Codex (A)");
        assert_eq!(author(&view, &view["jobs"][0]), "Claude (A)");
    }
    #[test]
    fn answer_formatting_keeps_code() {
        assert_eq!(prose("x**2 + y**2"), "x**2 + y**2");
        assert_eq!(
            prose("   ~~~~rs\n**x**\n~~~\n**y**\n   ~~~~\n**Title**"),
            "    rs\n    **x**\n    ~~~\n    **y**\n\nTitle"
        );
        assert_eq!(
            prose("# Title\n**Result** in `a ** b`\n```\n# example\n```"),
            "Title\nResult in a ** b\n    \n    # example\n"
        );
    }
    #[test]
    fn the_guide_of_a_review_follows_its_order() {
        let mut view = json!({"phase":"open","purpose":"topic","remaining":4,"paused":false,
            "deadline":u64::MAX,"participants":[{"seat":"a"},{"seat":"b"}],
            "jobs":[{"state":"done"},{"state":"done"}]});
        assert!(guidance(&view, false).1.contains("rotate"));
        view["order"] = json!("together");
        let text = guidance(&view, false).1;
        assert!(!text.contains("sees the first reply"), "{text}");
        view["order"] = json!("d20");
        assert!(!guidance(&view, false).1.contains("rotate"));
    }
    #[test]
    fn a_repeated_turn_leaves_nothing_missing() {
        let mut view = json!({"phase":"blind","purpose":"topic","remaining":0,"paused":false,
            "deadline":u64::MAX,"participants":[{"seat":"a"},{"seat":"b"}],
            "jobs":[{"seat":"a","state":"done","omission":"missing"},{"seat":"b","state":"done"}]});
        assert_eq!(guidance(&view, true).0, "Incomplete review");
        view["jobs"][0]["repeated"] = json!(true);
        view["jobs"]
            .as_array_mut()
            .unwrap()
            .push(json!({"seat":"a","state":"done","repeat":true}));
        assert_eq!(guidance(&view, true).0, "Both answers are ready");
        assert!(room::commands(&view, true).contains(&('r', "Reveal both")));
    }
    #[test]
    fn a_decision_step_without_turns_is_explained() {
        let view = json!({"phase":"open","purpose":"chat","remaining":0,"paused":false,
            "deadline":u64::MAX,"jobs":[{"job":"step","state":"done","shared":true,
            "forseti":"step","question":"Step\n{}","answer":"FACT: Why?"}]});
        assert_eq!(room::commands(&view, true)[0].0, '!');
        let (title, text) = guidance(&view, true);
        assert_eq!(title, "No turns left");
        for key in ["Press l", "! ", "d "] {
            assert!(text.contains(key), "{text}");
        }
    }
    #[test]
    fn a_usage_limit_and_a_planned_continuation_are_explained() {
        let mut view = json!({"phase":"open","purpose":"chat","remaining":4,"paused":false,
            "deadline":u64::MAX,"jobs":[{"state":"done","failure":"usage_limit",
                "limits":[{"status":"rejected","resets_at":1}]}]});
        assert_eq!(guidance(&view, true).0, "Usage limit reached");
        // The engine schedules nothing without a turn or a reported reset.
        for (at, value) in [
            ("/remaining", json!(0)),
            ("/jobs/0/limits/0/resets_at", json!(null)),
        ] {
            let mut view = view.clone();
            *view.pointer_mut(at).unwrap() = value;
            assert!(
                !room::commands(&view, true)
                    .iter()
                    .any(|(key, _)| *key == 'U')
            );
            assert_ne!(guidance(&view, true).0, "Usage limit reached");
        }
        view["continuation"] = json!({});
        let (title, text) = guidance(&view, true);
        assert_eq!(title, "Continuation planned");
        assert!(text.contains("Shift+U to cancel"));
    }
    #[test]
    fn only_an_expired_room_says_so() {
        let mut view = json!({"phase":"blind","purpose":"topic","remaining":2,"paused":false,
            "deadline":u64::MAX,"jobs":[{"state":"ready"}],"can":{"ask":"blind"}});
        assert_eq!(guidance(&view, false).0, "Manual review");
        view["deadline"] = json!(0);
        view["can"]["ask"] = json!("expired");
        assert_eq!(guidance(&view, false).0, "Time expired");
    }
    #[test]
    fn a_running_project_test_has_no_time_limit() {
        for view in [
            json!({"testing":true,"deadline":null}),
            json!({"project_test":{"running":true}}),
        ] {
            assert_eq!(time_left(&view), "Project test running");
        }
    }
    #[test]
    fn stopped_overrides_legacy_pause() {
        let review = json!({"phase":"stopped","paused":true});
        assert_eq!(phase(&review), "stopped");
        assert_eq!(guidance(&review, true).0, "Thread closed");
    }
}

fn cells(row: &str) -> Option<Vec<&str>> {
    if row.contains("\\|") {
        return None;
    }
    Some(
        row.strip_prefix('|')?
            .trim_end()
            .strip_suffix('|')?
            .split('|')
            .map(str::trim)
            .collect(),
    )
}
fn align_tables(lines: &mut [String]) {
    use unicode_width::UnicodeWidthStr;
    let mut i = 0;
    while i + 1 < lines.len() {
        let start = i;
        i += 1;
        let Some(separator) = cells(&lines[i]) else {
            continue;
        };
        let count = separator.len();
        if !(2..=16).contains(&count)
            || !separator.iter().all(|s| {
                let part = s.trim_matches(':');
                part.len() >= 3 && part.bytes().all(|b| b == b'-')
            })
        {
            continue;
        }
        let mut widths = vec![0; count];
        let mut end = start;
        for row in &lines[start..] {
            let Some(values) = cells(row).filter(|v| v.len() == count) else {
                break;
            };
            for (w, cell) in widths.iter_mut().zip(values) {
                *w = (*w).max(cell.width());
            }
            end += 1;
        }
        if end < i + 2 || widths.iter().sum::<usize>() + 3 * count > 140 {
            continue;
        }
        for line in &mut lines[start..end] {
            *line = cells(line)
                .unwrap()
                .iter()
                .zip(&widths)
                .map(|(s, w)| format!("{s}{}", " ".repeat(w - s.width())))
                .collect::<Vec<_>>()
                .join(" │ ")
                .trim_end()
                .to_owned();
        }
        i = end;
    }
}
pub(super) fn syntax(line: &str) -> &'static str {
    if line.starts_with("    +") {
        "\x1b[32m"
    } else if line.starts_with("    -") {
        "\x1b[31m"
    } else if line.starts_with("    @@") {
        GOLD
    } else if line.starts_with("    ") {
        BLUE
    } else if line.contains(" │ ") {
        ACCENT
    } else {
        ""
    }
}
#[test]
fn tables_and_diff() {
    let table = "|列|Name|\n|---|---|\n|a|Sam|";
    assert!(prose(table).contains("列  │ Name"));
    assert!(prose(&format!("~~~\n{table}\n~~~")).contains("    |a|Sam|"));
    assert_ne!(syntax("    +add"), syntax("    -remove"));
}
