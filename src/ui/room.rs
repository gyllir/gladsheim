//! Owner controls for the local engine. The viewer and demo never call these.
use super::layout::MUTED;
use super::*;
mod address;
mod advice;
mod assignment;
mod compose;
mod decide;
mod editor_input;
mod follow_up;
mod fresh;
pub(crate) mod mattermost;
mod moderation;
mod notebook;
mod reassess;
mod repositories;
mod setup;
mod sources;
pub(super) use compose::{Drafts, RETURNED};
use crossterm::event::{KeyEventKind, KeyModifiers};

/// Choose one participant. Returns the mention to put before the message.
/// Keep is the first choice: Enter alone never deletes.
pub(super) fn confirm_delete(row: &Value) -> Result<bool> {
    let title = match field(&row["title"]) {
        "" => field(&row["question"]),
        title => title,
    };
    let title: String = title.chars().take(60).collect();
    Ok(setup::choose(
        "Delete this conversation?",
        vec![
            ("Keep".into(), format!("\u{201c}{title}\u{201d} stays as it is.")),
            (
                "Delete".into(),
                "Removes all its messages and answers from this computer. No undo. A Mattermost thread stays in Mattermost.".into(),
            ),
        ],
    )? == Some(1))
}

pub(super) fn tell(title: &str, text: &str) -> Result<()> {
    setup::choose(title, vec![("Back".into(), text.into())]).map(drop)
}

pub(super) fn unframed() -> bool {
    matches!(
        editor_input::lines(),
        gladsheim_core::draft::LineInput::Unframed
    )
}

pub(super) fn ask(view: &Value, message: &str) -> Result<Option<String>> {
    let people = view["participants"].as_array().context("missing roster")?;
    let items = people
        .iter()
        .map(|p| {
            let seat = field(&p["seat"]);
            (
                reading::name(view, seat),
                "Enter puts the seat letter in the input field. Everyone reads the exchange."
                    .into(),
            )
        })
        .collect();
    let Some(i) = setup::choose("Ask one participant", items)? else {
        return Ok(None);
    };
    let seat = people[i]["seat"].as_str().context("missing seat")?;
    Ok(Some(format!(
        "@{} {}",
        seat.to_uppercase(),
        address::message(message)
    )))
}

/// The heading over a text that starts with an address. None means everyone.
pub(super) fn addressee(view: &Value, text: &str) -> Option<String> {
    let linked = view["mattermost"].is_string();
    // Until a message follows, a linked room keeps the heading that names its thread.
    if linked && address::message(text).is_empty() {
        return None;
    }
    let to = address::shown(view, text, None)?;
    Some(if linked {
        format!("Posts to Mattermost thread · Message to {to}")
    } else {
        format!("Message to {to}")
    })
}

// Key, action and either a command or the reason it stays local.
// The label distinguishes actions that share a key.
pub(crate) const ROOM_KEYS: &[(&str, &str, &str)] = &[
    ("e", "Export Markdown", "!glad export"),
    ("4", "Reader copy", "!glad export reader"),
    ("k", "Withdraw request", "!glad unrequest"),
    ("k", "No answer received", "!glad pass A"),
    ("k", "Pass turn", "Manual turns are local"),
    ("x", "Stop thread", "!glad stop"),
    ("x", "Interrupt", "!glad interrupt"),
    ("u", "Resume", "!glad resume"),
    ("U", "Resume at reset", "!glad resume at reset"),
    ("U", "Cancel continuation", "!glad resume cancel"),
    ("y", "Reveal incomplete", "!glad reveal partial"),
    ("+", "Add detail", "!glad add Text"),
    ("l", "Extend time", "!glad extend 24h"),
    ("l", "Limits", "!glad extend 20"),
    ("d", "Decide", "!glad decide Decision | Evidence"),
    ("p", "Pause", "!glad pause"),
    ("s", "Start round", "Manual starts are local"),
    ("s", "Start group", "Manual starts are local"),
    ("s", "Start pair", "Manual starts are local"),
    ("s", "Start turn", "Manual starts are local"),
    ("r", "Reveal available", "!glad reveal"),
    ("r", "Reveal both", "!glad reveal"),
    ("r", "Reveal answers", "!glad reveal"),
    ("r", "Reply to author", "!glad quote A 1.1"),
    ("m", "Reply", "!glad next Question"),
    ("m", "Ask one with @", "!glad @A Question"),
    ("m", "Ask both", "!glad next Question"),
    ("m", "Ask all", "!glad next Question"),
    ("c", "Cross-check", "!glad quote B 2.1"),
    ("@", "Ask...", "!glad @A Question"),
    ("@", "Mention", "!glad @A Question"),
    ("f", "Ask C", "!glad c Question"),
    ("a", "Ask A", "!glad a Question"),
    ("b", "Ask B", "!glad b Question"),
    ("!", "Forseti", "!glad forseti A"),
    ("!", "Stop decision step", "!glad step stop"),
    ("w", "D20 round", "!glad d20 Question"),
    ("h", "Moderator", "!glad guide NAME"),
    ("h", "Next question", "!glad guide NAME"),
    ("j", "Points", "!glad points"),
    ("8", "Implementation", "!glad work"),
    ("1", "Evidence history", "!glad why"),
    ("C", "Continue from decision", "!glad continue Question"),
    ("K", "Linked rooms", "!glad continue"),
    ("y", "Draft ADR", "!glad adr P1 P2"),
    (",", "Catch up", "!glad catch-up"),
    ("2", "Change group", "!glad change-group NAME"),
    ("N", "Names", "!glad name B Skeptic"),
    ("O", "Order", "!glad order round-robin"),
    ("V", "Answer in VMs", "!glad vm on"),
    ("V", "Answer without VM", "!glad vm off"),
    (";", "Highlights", "!glad highlights"),
    ("=", "Compare revisions", "!glad compare"),
    ("7", "Waiting for me", "!glad inbox"),
    ("5", "Status & evidence", "!glad status"),
    ("6", "Notebook", "Notebook access is local"),
    (".", "Private notes", "Private notes stay on this computer"),
    ("n", "Git review", "!glad source NAME Question"),
    ("G", "Git chat", "!glad repos"),
    ("t", "Topic review", "!glad review Proposal"),
    ("g", "Chat", "!glad chat Question"),
    ("i", "Brainstorm", "!glad brainstorm Topic"),
    ("o", "Ask one", "!glad solo Question"),
    ("z", "Groups", "!glad groups"),
    ("R", "Repositories", "!glad repos"),
    (
        "M",
        "Share to Mattermost",
        "Preview local history before sharing",
    ),
    ("m", "Review draft", "Unsent drafts are local"),
    ("+", "Edit draft", "Unsent drafts are local"),
    ("F2", "rename", "Local title"),
    ("F3", "favorite", "Local preference"),
    ("F4", "archive", "Local archive"),
    ("Del", "delete", "Confirm deletion on this computer"),
    ("F5", "full text", "Local search"),
    ("Ctrl+U", "Clear search", "Local search"),
    ("F9", "Last read answer", "Local reading position"),
    ("F4", "Roles and sources", "Local draft settings"),
    ("F6", "Inspect context", "!glad context"),
    ("Enter", "open", "Local navigation"),
    ("Esc", "back", "Local navigation"),
    ("/", "Find threads", "Local search"),
    ("[ ]", "Jump between answers", "Local navigation"),
    ("L", "Last read answer", "Local reading position"),
    ("v", "Original text", "Local view"),
    ("Tab", "Select actions", "Local navigation"),
    ("Ctrl+P", "All actions", "Local navigation"),
    ("q", "Leave", "Close the terminal window"),
    ("?", "Help", "!glad help all"),
    ("F1", "Help", "!glad help all"),
    ("Tab", "Edit settings", "Local settings"),
    ("attach", "Read only", "Local viewer"),
];

fn equivalent(key: &str, label: &str) -> Option<&'static str> {
    ROOM_KEYS
        .iter()
        .find(|row| row.0 == key && row.1 == label)
        .map(|row| row.2)
}

pub(super) fn help_line(key: &str, aliases: &str, label: &str, linked: bool) -> String {
    let mut line = format!("{key}{aliases}   {label}");
    if linked && let Some(chat) = equivalent(key, label).filter(|s| s.starts_with("!glad ")) {
        line += "   ·   ";
        line += chat;
    }
    line + "\n"
}

#[test]
fn room_and_thread_keys_have_an_equivalent_or_a_reason() {
    for row in ROOM_KEYS {
        assert!(!row.2.trim().is_empty());
    }
    for action in browse::THREAD_KEYS.split("   ") {
        let (key, label) = action.split_once(' ').unwrap();
        assert!(equivalent(key, label).is_some(), "{action}");
    }
    let mut offered = std::collections::BTreeSet::new();
    for phase in ["blind", "open", "decided", "superseded"] {
        for count in 1..=3 {
            for state in ["done", "ready", "uncertain", "waiting"] {
                for remaining in [0, 1, 20] {
                    let mut view = json!({"id":"room","phase":phase,"can":{"partial":phase=="blind"},"remaining":remaining,"deadline":u64::MAX,
                        "paused":false,"points":[],"first":"a","previous":{"id":"old"},
                        "material":{"project_revision":"rev"},"participants":vec![json!({});count],
                        "jobs":[{"state":"done","answer":"Why?","shared":true},{"state":state}]});
                    let mut actions = commands(&view, true);
                    view["purpose"] = json!("chat");
                    view["setup"] = json!({"next":"why?"});
                    view["jobs"][1]["voice"] = json!({});
                    actions.extend(commands(&view, true));
                    view["jobs"] = json!([{"state":"ready"},{"state":"ready"},{"state":state}]);
                    actions.extend(commands(&view, true));
                    view["jobs"][0]["state"] = json!("waiting");
                    actions.extend(commands(&view, true));
                    view["jobs"][0]["omission"] = json!("missing");
                    view["jobs"][0]["state"] = json!("done");
                    view["jobs"][1]["state"] = json!("done");
                    actions.extend(commands(&view, false));
                    view["jobs"] = json!([{"job":"step","state":"done","shared":true,
                        "forseti":"step","question":"Step\n{}","answer":"FACT: Why?"}]);
                    actions.extend(commands(&view, false));
                    view["deadline"] = json!(0);
                    actions.extend(commands(&view, false));
                    view["paused"] = json!(true);
                    actions.extend(commands(&view, false));
                    offered.extend(actions);
                }
            }
        }
    }
    for (key, label) in offered {
        assert!(
            equivalent(&key.to_string(), label).is_some(),
            "{key} {label}"
        );
    }
    assert_eq!(
        help_line("l", "", "Limits", true),
        "l   Limits   ·   !glad extend 20\n"
    );
    assert_eq!(help_line("l", "", "Limits", false), "l   Limits\n");
}

#[test]
fn ready_question_allows_start_pass_and_reply() {
    let view = json!({"phase":"open","purpose":"chat","remaining":4,"deadline":u64::MAX,
        "jobs":[{"state":"done"},{"state":"ready","asked_by":"a","seat":"b"}]});
    let keys: String = commands(&view, true).iter().map(|(k, _)| *k).collect();
    assert!("skmdl".chars().all(|key| keys.contains(key)), "{keys}");
    let mut view = view;
    view["points"] = json!([{"number":1}]);
    view["paused"] = json!(false);
    let open = |view: &Value| commands(view, true).iter().any(|(k, _)| *k == 'j');
    assert!(open(&view));
    view["jobs"][1]["state"] = json!("reserved");
    assert!(!open(&view));
}

/// The owner's next message, check or decision replaces a participant's question
/// that nobody has started.
fn settled(jobs: &[Value]) -> bool {
    jobs.iter()
        .all(|j| j["state"] == "done" || j["asked_by"].is_string() && j["state"] == "ready")
}

/// A turn without an answer. One that was asked again leaves nothing open.
pub(super) fn missing(job: &Value) -> bool {
    job["omission"].is_string() && job["repeated"] != true
}

fn expired(view: &Value) -> bool {
    view["project_test"]["running"] != true && reading::seconds_left(view) == 0
}

/// The question before a blind review ends with the answers there are.
fn partial(view: &Value) -> (String, Vec<(String, String)>) {
    let count = |state: &str| {
        let jobs = view["jobs"].as_array().into_iter().flatten();
        jobs.filter(|j| j["state"] == state && j["omission"].is_null())
            .count()
    };
    let (ready, open) = (count("done"), count("ready"));
    let s = |n: usize| if n == 1 { "" } else { "s" };
    (
        format!("End blind review with {ready} opinion{}?", s(ready)),
        vec![
            (
                format!("Wait for {open} more reviewer{}", s(open)),
                "No answers will be revealed.".into(),
            ),
            (
                format!("Reveal {ready} available answer{}", s(ready)),
                format!(
                    "{open} unstarted opinion{} will be marked missing. This cannot be undone.",
                    s(open)
                ),
            ),
        ],
    )
}

#[test]
fn a_partial_reveal_counts_the_opinions() {
    let view = json!({"jobs":[{"state":"done"},{"state":"done"},{"state":"ready"},{"state":"ready"},
        {"state":"done","omission":"passed"}]});
    let (title, options) = partial(&view);
    assert_eq!(title, "End blind review with 2 opinions?");
    assert_eq!(options[0].0, "Wait for 2 more reviewers");
    assert!(options[1].1.starts_with("2 unstarted opinions "));
}

#[test]
fn an_expired_room_can_stop_its_decision_step() {
    let mut view = json!({"phase":"open","purpose":"chat","remaining":0,"paused":false,
        "deadline":0,"jobs":[{"job":"step","state":"done","shared":true,
        "forseti":"step","question":"Step\n{}","answer":"FACT: Why?"}]});
    let stop = ('!', "Stop decision step");
    assert!(commands(&view, true).contains(&stop));
    view["jobs"][0]["step_stopped"] = json!(true);
    assert!(!commands(&view, true).contains(&stop));
}

#[test]
fn a_running_one_off_request_can_be_withdrawn() {
    for state in ["ready", "queued", "reserved", "uncertain"] {
        let view = json!({"phase":"open","purpose":"chat","remaining":4,"deadline":u64::MAX,
            "can":{"interrupt":"ok"},
            "jobs":[{"state":"done"},{"state":state,"seat":"forseti1","voice":{"kind":"moderation"}}]});
        let keys = commands(&view, true);
        let k: Vec<_> = keys.iter().filter(|(key, _)| *key == 'k').collect();
        assert_eq!(k, [&('k', "Withdraw request")], "{state}");
    }
}

#[test]
fn a_review_offers_one_question_with_the_last_turn() {
    let mut view = json!({"phase":"open","purpose":"topic","remaining":1,"deadline":u64::MAX,
        "participants":[{"seat":"a"},{"seat":"b"}],"jobs":[{"state":"done"},{"state":"done"}]});
    assert!(commands(&view, true).contains(&('m', "Ask one with @")));
    view["remaining"] = json!(2);
    let keys = commands(&view, true);
    assert_eq!(keys.iter().filter(|(key, _)| *key == 'm').count(), 1);
}

#[test]
fn an_idle_independent_review_can_get_more_time() {
    let mut view = json!({"phase":"blind","purpose":"topic","remaining":2,"deadline":u64::MAX,
        "jobs":[{"state":"ready"},{"state":"done"}]});
    assert!(commands(&view, true).contains(&('l', "Limits")));
    view["jobs"][0]["state"] = json!("reserved");
    assert!(!commands(&view, true).iter().any(|(key, _)| *key == 'l'));
    // A refused last turn can be repeated before the reveal, once there is a turn for it.
    view["jobs"][0] = json!({"state":"done","omission":"missing"});
    view["remaining"] = json!(0);
    let keys = commands(&view, true);
    assert!(keys.contains(&('l', "Limits")) && keys.contains(&('r', "Reveal available")));
}

#[test]
fn a_turn_waits_only_for_its_own_seat() {
    let asked = |state: &str, seat: &str| json!({"job":format!("{seat}{state}"),"seat":seat,"state":state,"asked_by":"a"});
    let view = json!({"phase":"open","purpose":"chat","remaining":9,"deadline":u64::MAX,
        "participants":[{"seat":"a"},{"seat":"b"},{"seat":"c"},{"seat":"d","session":true}],
        "jobs":[{"job":"b0","seat":"b","state":"reserved"},asked("ready", "b"),asked("ready", "c"),
            {"job":"c1","seat":"c","state":"ready","asked_by":"a"},asked("ready", "d")]});
    let jobs = view["jobs"].as_array().unwrap();
    let ready: Vec<_> = jobs.iter().filter(|j| startable(&view, j)).collect();
    assert_eq!(ready, [&jobs[0], &jobs[2]]);
    assert!(commands(&view, true).contains(&('s', "Start turn")));
}

#[test]
fn a_session_that_ran_in_a_vm_is_never_resumed() {
    let view = json!({"vm":false});
    assert!(resumable(&view, &json!({})));
    assert!(!resumable(&view, &json!({"vm":true,"state":"done"})));
    assert!(resumable(&view, &json!({"vm":true,"state":"ready"})));
    // The engine refuses to continue any check.
    assert!(!resumable(&view, &json!({"reassessment":true})));
}

pub(super) fn commands(view: &Value, native_enabled: bool) -> Vec<(char, &'static str)> {
    let mut keys = vec![];
    let count = view["participants"].as_array().map_or(2, Vec::len);
    let phase = field(&view["phase"]);
    if view["continuation"].is_object() {
        keys.push(('U', "Cancel continuation"));
    } else if native_enabled && gladsheim_core::continuation::possible(view) {
        keys.push(('U', "Resume at reset"));
    }
    if phase == "decided" {
        keys.push(('e', "Export Markdown"));
        keys.push(('4', "Reader copy"));
    }
    if matches!(phase, "blind" | "open") {
        if view["jobs"]
            .as_array()
            .is_some_and(|jobs| jobs.iter().any(|j| j["state"] == "uncertain"))
        {
            if view["jobs"].as_array().is_some_and(|js| {
                js.iter()
                    .any(|j| j["state"] == "uncertain" && j["voice"].is_object())
            }) {
                keys.push(('k', "Withdraw request"));
            } else {
                keys.push(('k', "No answer received"));
            }
            keys.push(('x', "Stop thread"));
        } else if view["paused"] == true {
            keys.push(('u', "Resume"));
        } else {
            let jobs = view["jobs"].as_array().map_or(&[][..], Vec::as_slice);
            let finished = jobs.iter().all(|j| j["state"] == "done");
            let idle = jobs
                .iter()
                .all(|j| matches!(field(&j["state"]), "ready" | "waiting" | "done"));
            let owners_turn = phase == "open" && settled(jobs);
            if view["can"]["partial"] == true {
                keys.push(('y', "Reveal incomplete"));
            }
            let voice = jobs
                .iter()
                .find(|j| j["voice"].is_object() && j["state"] != "done");
            let running_voice = voice.is_some_and(|j| j["state"] != "ready");
            if phase == "open" && !running_voice && jobs.iter().any(|j| j["state"] == "ready") {
                keys.push((
                    'k',
                    if voice.is_some() {
                        "Withdraw request"
                    } else {
                        "Pass turn"
                    },
                ));
            }
            if view["can"]["interrupt"] == "ok" {
                keys.push(('x', "Interrupt"));
            }
            if jobs.iter().any(|j| {
                j["native"]["state"] == "started" || phase == "open" && j["state"] != "done"
            }) {
                keys.push(('+', "Add detail"));
            }
            if running_voice {
                keys.push(('k', "Withdraw request"));
            }
            if expired(view)
                && !jobs
                    .iter()
                    .all(|j| j["state"] == "done" && phase == "blind")
            {
                if idle {
                    keys.push(('l', "Extend time"));
                }
                if owners_turn {
                    if decide::open(view).is_some() {
                        keys.push(('!', "Stop decision step"));
                    }
                    keys.push(('d', "Decide"));
                }
                keys.push(('p', "Pause"));
            } else {
                let ready = jobs
                    .iter()
                    .filter(|j| j["state"] == "ready" && startable(view, j))
                    .count();
                if ready > 0
                    && native_enabled
                    && !jobs
                        .iter()
                        .any(|j| j["state"] == "ready" && j["voice"].is_object())
                {
                    keys.push((
                        's',
                        if jobs.iter().any(|j| j["state"] == "waiting") {
                            "Start round"
                        } else if ready > 2 {
                            "Start group"
                        } else if ready == 2 {
                            "Start pair"
                        } else {
                            "Start turn"
                        },
                    ));
                }
                if !jobs.is_empty() && (finished || owners_turn) {
                    if phase == "blind" {
                        keys.push((
                            'r',
                            if jobs.iter().any(missing) {
                                "Reveal available"
                            } else {
                                if count == 2 {
                                    "Reveal both"
                                } else {
                                    "Reveal answers"
                                }
                            },
                        ));
                    } else {
                        if view["remaining"].as_u64().unwrap_or(0) > 0 {
                            if count == 1 {
                                keys.push(('m', "Reply"));
                                if native_enabled
                                    && jobs
                                        .iter()
                                        .any(|j| j["shared"] == true && j["answer"].is_string())
                                {
                                    keys.push(('c', "Cross-check"));
                                }
                            } else if matches!(field(&view["purpose"]), "chat" | "brainstorm") {
                                // One button for any group size; the roster names the seats.
                                keys.push(('@', "Ask..."));
                                if view["remaining"].as_u64().unwrap_or(0) < count as u64 {
                                    keys.push(('m', "Ask one with @"));
                                }
                                if jobs.iter().any(|j| j["answer"].is_string()) {
                                    keys.push(('c', "Cross-check"));
                                }
                            } else {
                                if count >= 3 {
                                    keys.push(('f', "Ask C"));
                                }
                                keys.extend([('a', "Ask A"), ('b', "Ask B"), ('@', "Mention")]);
                                if view["remaining"].as_u64().unwrap_or(0) < count as u64 {
                                    keys.push(('m', "Ask one with @"));
                                }
                                if jobs.iter().any(|j| j["answer"].is_string()) {
                                    keys.push(('c', "Cross-check"));
                                }
                            }
                            if jobs.iter().any(|j| j["answer"].is_string()) {
                                keys.push(('r', "Reply to author"));
                                keys.push(('!', "Forseti"));
                            }
                        } else if decide::open(view).is_some() {
                            keys.push(('!', "Stop decision step"));
                        }
                        if count >= 2 && view["remaining"].as_u64().unwrap_or(0) >= count as u64 {
                            keys.extend([
                                ('m', if count >= 3 { "Ask all" } else { "Ask both" }),
                                ('w', "D20 round"),
                            ]);
                            keys.push((
                                'h',
                                if view["setup"]["next"].is_string() {
                                    "Next question"
                                } else {
                                    "Moderator"
                                },
                            ));
                        }
                        keys.push(('d', "Decide"));
                    }
                }
                if owners_turn || phase == "blind" && idle {
                    keys.push(('l', "Limits"));
                }
                keys.push(('p', "Pause"));
            }
        }
    }
    if phase == "open"
        && view["points"].is_array()
        && view["paused"] == false
        && settled(view["jobs"].as_array().unwrap())
    {
        keys.insert(0, ('j', "Points"));
    }
    if matches!(phase, "decided" | "open") && view["material"]["project_revision"].is_string() {
        keys.push(('8', "Implementation"));
    }
    if phase == "decided" || (matches!(phase, "open" | "superseded") && view["points"].is_array()) {
        keys.push(('1', "Evidence history"));
    }
    if phase == "decided" {
        keys.push(('C', "Continue from decision"));
    }
    if phase == "decided"
        || field(&view["setup"]["prior_context"]).starts_with("Successor of decision ")
    {
        keys.push(('K', "Linked rooms"));
    }
    if phase == "decided" || (phase == "open" && view["points"].is_array()) {
        // Keep the draft next to the points it records, even with many actions.
        let draft = ('y', "Draft ADR");
        if let Some(pos) = keys.iter().position(|(key, _)| *key == 'j') {
            keys.insert(pos + 1, draft);
        } else {
            keys.push(draft);
        }
    }
    if matches!(phase, "open" | "superseded" | "decided") {
        keys.push((',', "Catch up"));
        keys.push(('2', "Change group"));
        if phase == "open" && matches!(field(&view["purpose"]), "chat" | "brainstorm") {
            keys.push(('N', "Names"));
        }
        if phase == "open" && view["first"].is_string() {
            keys.push(('O', "Order"));
        }
        keys.push((';', "Highlights"));
        if view["previous"]["id"].is_string() {
            keys.push(('=', "Compare revisions"));
        }
    }
    if matches!(phase, "blind" | "open") && view["vm"] == true {
        keys.push(('V', "Answer without VM"));
    } else if matches!(phase, "blind" | "open")
        && native_enabled
        && crate::settings::installed("sbx")
    {
        keys.push(('V', "Answer in VMs"));
    }
    if view["id"].is_string() {
        keys.push(('7', "Waiting for me"));
        keys.push(('5', "Status & evidence"));
        keys.push(('6', "Notebook"));
        keys.push(('.', "Private notes"));
    }
    keys.push(('n', "Git review"));
    keys.push(('G', "Git chat"));
    keys.push(('t', "Topic review"));
    keys.push(('g', "Chat"));
    keys.push(('i', "Brainstorm"));
    keys.extend([('o', "Ask one"), ('z', "Groups"), ('R', "Repositories")]);
    keys
}

/// Keys and labels only: no draft, note or answer text ever shows in the list.
pub(super) fn palette(
    native: bool,
    actions: &[(char, &str)],
    shortcuts: &std::collections::BTreeMap<String, char>,
) -> Result<Option<char>> {
    let rows: Vec<String> = actions
        .iter()
        .map(|(key, label)| {
            let mut keys = if key.is_ascii_uppercase() {
                format!("Shift+{key}")
            } else {
                key.to_string()
            };
            for (name, _) in shortcuts.iter().filter(|(_, k)| *k == key) {
                keys += &format!(" / {name}");
            }
            let detail = match key {
                '!' => " · summary or step-by-step decision",
                'c' if native => " · check a statement or ask an independent reviewer",
                _ => "",
            };
            format!("{keys:<14}{label}{detail}")
        })
        .collect();
    // Views, menus and forms only: nothing here acts on the thread by itself.
    let opens: Vec<bool> = actions
        .iter()
        .map(|(key, _)| super::SIDE.contains(*key))
        .collect();
    Ok(setup::filter("All actions here", &rows, &opens)?.map(|i| actions[i].0))
}

mod editor;
pub(super) use editor::form;
use editor::{Submit, edit_fields};

fn retry_form(
    title: &str,
    hint: &str,
    fields: &mut [(&str, String)],
    submit: impl Fn(&[String]) -> Result<Value>,
) -> Result<Option<Value>> {
    let mut hint = hint.to_owned();
    loop {
        let Some(values) = form(title, &hint, fields)? else {
            return Ok(None);
        };
        match submit(&values) {
            Ok(result) => return Ok(Some(result)),
            Err(error) => hint = error.to_string(),
        }
        for ((_, value), input) in fields.iter_mut().zip(values) {
            *value = input;
        }
    }
}

pub(super) fn unsent(text: &str) -> Result<()> {
    setup::read(
        "Not sent",
        "This room is closed. Copy your message if you still need it.",
        text,
    )
}

pub(super) fn perform(
    home: &Path,
    view: &Value,
    key: char,
    native_enabled: bool,
    drafts: &mut Drafts,
    focus: Option<usize>,
) -> Result<Option<(String, String)>> {
    let id = field(&view["id"]).to_owned();
    let empty = String::new;
    let action = match key {
        'M' => return mattermost::share(home, view),
        'C' => return follow_up::open(home, view, native_enabled),
        'K' => return follow_up::linked(home, view),
        '8' => {
            let message = assignment::open(home, &id, view)?;
            return Ok(Some((id, message)));
        }
        '+' => return compose::supplement(home, view, drafts),
        RETURNED => return compose::review(home, view, native_enabled, drafts),
        '7' => return moderation::waiting(home, native_enabled),
        'R' => {
            repositories::manage(home)?;
            return Ok(None);
        }
        '6' => {
            notebook::open(home, view)?;
            return Ok(None);
        }
        '5' => {
            let progress = call(home, Action::Progress { id: id.clone() })?;
            let label = format!(
                "{} · {} turns left · {}{}",
                field(&progress["phase"]),
                progress["remaining"],
                field(&progress["step"]),
                if progress["paused"] == true {
                    " · paused"
                } else {
                    ""
                }
            );
            let mut text = format!(
                "Checkpoint {}\nRevision {}\nRoom time · {}\n\n",
                field(&progress["checkpoint"]),
                field(&progress["revision"]),
                reading::time_left(&progress)
            );
            let notes = call(home, Action::Notes { id })?;
            text += "Reviewer proposals · owner review required\n";
            let mut found = false;
            for n in notes["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|n| n["kind"] == "proposal")
            {
                if let Some(j) = view["jobs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|j| j["job"] == n["job"])
                {
                    let who = name(view, field(&j["seat"]));
                    text += &format!("\n{who}\n{}\n", field(&n["text"]));
                    found = true;
                }
            }
            if !found {
                text += if progress["phase"] == "blind" {
                    "Hidden until reveal."
                } else {
                    "None available."
                };
            }
            setup::read("Status & evidence", &label, &text)?;
            return Ok(None);
        }
        '1' => {
            let text = call(home, Action::Why { id })?;
            setup::read(
                "Evidence history",
                "Decision and original objections in order",
                text.as_str().context("missing reasons")?,
            )?;
            return Ok(None);
        }
        '.' => {
            let notes = call(home, Action::Notes { id: id.clone() })?;
            let saved = notes["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|n| n["kind"] == "private")
                .map(|n| field(&n["text"]))
                .collect::<Vec<_>>()
                .join("\n\n");
            if !saved.is_empty() {
                setup::read(
                    "Private notes",
                    "Only on this engine. Never sent to chat or models.",
                    &saved,
                )?;
            }
            let saved = retry_form(
                "Private note",
                "Only on this engine. Never sent to chat or models.",
                &mut [("New note", empty())],
                |v| {
                    if v[0].trim().is_empty() {
                        return Ok(Value::Null);
                    }
                    call(
                        home,
                        Action::PrivateNote {
                            id: id.clone(),
                            text: v[0].clone(),
                        },
                    )?;
                    Ok(json!(true))
                },
            )?;
            return Ok(saved
                .filter(|saved| !saved.is_null())
                .map(|_| (id, "Private note saved locally".into())));
        }
        '=' => {
            let report = call(home, Action::Compare { id, previous: None })?;
            setup::read(
                "Compare revisions",
                "- Earlier   + Current   ·   changed fields only",
                report.as_str().context("missing comparison")?,
            )?;
            return Ok(None);
        }
        ',' => {
            let recent = call(
                home,
                Action::CatchUp {
                    id: id.clone(),
                    through: None,
                },
            )?;
            let replies = recent["new"].as_array().context("missing replies")?;
            let points = recent["points"].as_array().context("missing points")?;
            let mut body = String::new();
            for p in points {
                body += &format!(
                    "P{} · {} · {}\n{}\n\n",
                    p["number"],
                    field(&p["status"]),
                    field(&p["question"]),
                    field(&p["excerpt"])
                );
            }
            for j in replies {
                body += &format!(
                    "{} · {}\n{}\n\n",
                    field(&j["author"]),
                    field(&j["question"]),
                    field(&j["answer"])
                );
            }
            let title = format!(
                "{} new replies   ·   {} unresolved points",
                replies.len(),
                points.len()
            );
            if let Some(last) = replies.last() {
                if setup::mark_read(&title, &body)? {
                    call(
                        home,
                        Action::CatchUp {
                            id: id.clone(),
                            through: Some(field(&last["job"]).into()),
                        },
                    )?;
                    return Ok(Some((id, "Reading position saved".into())));
                }
            } else {
                setup::read(
                    "Catch up",
                    &title,
                    if body.is_empty() {
                        "You are up to date."
                    } else {
                        &body
                    },
                )?;
            }
            return Ok(None);
        }
        ';' => {
            let items = moderation::highlights(view);
            ensure!(
                !items.is_empty(),
                "No questions, tagged objections, proposals or repeated lines yet"
            );
            let Some(i) = setup::choose("Highlights", items.clone())? else {
                return Ok(None);
            };
            if items[i].0.starts_with("Question")
                && commands(view, native_enabled)
                    .iter()
                    .any(|(k, _)| *k == 'm')
            {
                let suggestion = json!({"draft":items[i].1,"number":items[i].0});
                return compose::write(
                    home,
                    view,
                    'm',
                    native_enabled,
                    drafts,
                    None,
                    Some(&suggestion),
                );
            }
            setup::read("Contribution", &items[i].0, &items[i].1)?;
            return Ok(None);
        }
        '2' => {
            let Some(size) = setup::choose("Change group   ·   new chat",(1..=gladsheim_core::participants::SEATS.len()).map(|n|(format!("{n} participants"),"Edit recipients and roles before sending. The old thread stays intact.".into())).collect())? else{return Ok(None)};
            let Some(context) = setup::choose(
                "What should they see?",
                vec![
                    ("Start empty".into(), "No prior messages".into()),
                    (
                        "One paragraph".into(),
                        "Branch from one published contribution.".into(),
                    ),
                    (
                        "Published conversation".into(),
                        "Review the exact text first. Original files and sessions stay behind."
                            .into(),
                    ),
                ],
            )?
            else {
                return Ok(None);
            };
            let key = match size {
                0 => 'o',
                1 => 'g',
                _ => '3',
            };
            let mut group = json!({"roles":{}, "from":id, "size":size+1});
            if context != 0 {
                let source = if context == 1 {
                    let Some(s) = sources::paragraph(view)? else {
                        return Ok(None);
                    };
                    s
                } else {
                    sources::transcript(view)?
                };
                if !setup::preview(&source, false)? {
                    return Ok(None);
                }
                group["roles"]["sources"] = json!([source]);
                group["transcript"] = json!(context == 2);
            }
            return compose::write(home, view, key, native_enabled, drafts, None, Some(&group));
        }
        'z' => {
            let groups = call(home, Action::Lineups)?;
            let list = groups.as_array().context("missing groups")?;
            let mut items = list
                .iter()
                .map(|g| {
                    (
                        format!(
                            "{} · {} · {} seats",
                            field(&g["name"]),
                            if g["git_chat"] == true {
                                "Git chat"
                            } else {
                                field(&g["purpose"])
                            },
                            g["size"]
                        ),
                        gladsheim_core::participants::SEATS
                            .into_iter()
                            .take(g["size"].as_u64().unwrap_or(0) as usize)
                            .map(|s| {
                                format!(
                                    "{} {} {}",
                                    s.to_uppercase(),
                                    field(&g["roles"][s]["name"]),
                                    field(&g["profiles"][s])
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("   "),
                    )
                })
                .collect::<Vec<_>>();
            if !id.is_empty() {
                items.push(("Save this group".into(),"Roles, model profiles, effort and order only. New rooms start with empty history.".into()));
            }
            let build = items.len();
            items.push((
                "New group".into(),
                "Choose one to eight participants, then use F4 to assign roles.".into(),
            ));
            items.push((
                "Git review with a group".into(),
                "Choose a saved group or select the number of independent reviewers.".into(),
            ));
            let Some(i) = setup::choose("Groups   ·   start a fresh conversation", items)? else {
                return Ok(None);
            };
            if i >= build {
                let git = i > build;
                let mut choices = Vec::new();
                if git {
                    choices.extend(list.iter().map(|g| {
                        (
                            format!("{} · {} seats", field(&g["name"]), g["size"]),
                            "For this review only. The saved group stays unchanged.".into(),
                        )
                    }));
                }
                let saved = choices.len();
                choices.extend((1..=gladsheim_core::participants::SEATS.len()).map(|n| {
                    (
                        format!("{n} seats"),
                        "Choose roles with F4 and check recipients with F6.".into(),
                    )
                }));
                let Some(slot) =
                    setup::choose(if git { "Git review group" } else { "New group" }, choices)?
                else {
                    return Ok(None);
                };
                let group = if slot < saved {
                    list[slot].clone()
                } else {
                    json!({"size":slot-saved+1,"roles":{}})
                };
                let key = if git {
                    'n'
                } else {
                    match group["size"].as_u64() {
                        Some(1) => 'o',
                        Some(2) => 'g',
                        _ => '3',
                    }
                };
                return compose::write(home, view, key, native_enabled, drafts, None, Some(&group));
            }
            if let Some(group) = list.get(i) {
                let key = match (field(&group["purpose"]), group["size"].as_u64()) {
                    ("review", Some(2)) if group["git_chat"] == true => 'G',
                    ("review", _) => 'n',
                    ("topic", _) => 't',
                    ("brainstorm", _) => 'i',
                    (_, Some(1)) => 'o',
                    (_, Some(3..)) => '3',
                    _ => 'g',
                };
                return compose::write(home, view, key, native_enabled, drafts, None, Some(group));
            }
            let Some(v) = form(
                "Save group",
                "Reuses roles and completed profiles. Sources and permissions stay here.",
                &[("Name", empty())],
            )?
            else {
                return Ok(None);
            };
            call(
                home,
                Action::SaveLineup {
                    id: id.clone(),
                    name: v[0].clone(),
                },
            )?;
            return Ok(Some((id, format!("Saved {}. Press z to use it.", v[0]))));
        }
        'j' => {
            use gladsheim_core::Verdict;
            let Some(point) = moderation::select(view)? else {
                return Ok(None);
            };
            let number = point["number"].as_u64().unwrap() as usize;
            let mut actions = vec![];
            if matches!(field(&point["status"]), "open" | "deferred") {
                actions.extend(["Confirm", "Reject", "Defer"]);
                if moderation::newer(view, point) {
                    actions.push("Fixed at a newer commit");
                }
            }
            actions.push("Inspect source and replies");
            if point["check_job"].is_string()
                || point["finding"] == true
                || point["missing_source"].is_string()
            {
                actions.push("Recheck only this claim");
            }
            if view["phase"] == "open" {
                actions.push("Mark points to ask together");
            }
            if commands(view, native_enabled)
                .iter()
                .any(|(key, _)| *key == 'm')
            {
                actions.push("Ask the room again");
            }
            actions.push("Review at a new revision");
            let Some(i) = setup::choose(
                "Point action",
                actions
                    .iter()
                    .map(|a| (a.to_string(), field(&point["excerpt"]).into()))
                    .collect(),
            )?
            else {
                return Ok(None);
            };
            if actions[i] == "Mark points to ask together" {
                return moderation::ask_points(home, view, native_enabled);
            }
            if actions[i] == "Recheck only this claim" {
                return reassess::start(home, view, point, native_enabled);
            }
            if actions[i] == "Inspect source and replies" {
                moderation::inspect(view, point)?;
                return Ok(None);
            }
            if actions[i] == "Ask the room again" {
                return compose::write(home, view, 'm', native_enabled, drafts, None, Some(point));
            }
            if actions[i] == "Review at a new revision" {
                let Some(v) = form(
                    "Fresh independent review",
                    "Replaces this review. Every reviewer sees the selected claim and question. Type yes to leave out earlier rejections.",
                    &[
                        ("Repository", env::current_dir()?.display().to_string()),
                        ("Revision", "HEAD".into()),
                        ("Omit rejected points? (yes/no)", empty()),
                    ],
                )?
                else {
                    return Ok(None);
                };
                let sha = gladsheim_core::resolve_commit(Path::new(&v[0]), &v[1])?;
                let repeat =
                    gladsheim_core::recheck::repeated_review(view, Some(number), None, &sha);
                if let Some(n) = repeat
                    && !setup::confirm_revision(
                        "Review again?".into(),
                        format!("Nothing changed since turn {n}."),
                        "Enter review again, s starts the queued turns   Esc cancel",
                    )?
                {
                    return Ok(None);
                }
                let omit_rejected = match v[2].trim().to_lowercase().as_str() {
                    "yes" => true,
                    "" | "no" => false,
                    _ => anyhow::bail!("Choose yes or no."),
                };
                let repo = Path::new(&v[0]).canonicalize()?;
                let root = env::var_os("GLADSHEIM_WORK")
                    .map(fs::canonicalize)
                    .transpose()?;
                let revise = |approve| Action::Revise {
                    approve,
                    omit_rejected,
                    again: repeat.is_some(),
                    id: id.clone(),
                    repo: repo.clone(),
                    revision: sha.clone(),
                    root: root.clone(),
                    question: None,
                    point: Some(number),
                };
                let result = call(home, revise(None))?;
                let Some(code) = result["code"].as_str() else {
                    return Ok(Some((field(&result["id"]).to_owned(), empty())));
                };
                if !setup::confirm_revision(
                    field(&result["preview"]).into(),
                    format!(
                        "{}\n{}\n{}\n{}",
                        field(&result["secret_notice"]),
                        sha,
                        field(&result["question"]),
                        field(&result["context"])
                    ),
                    "Enter replace this review and queue its turns, s starts them   Esc cancel",
                )? {
                    return Ok(None);
                }
                revise(Some(code.into()))
            } else {
                let mut fields = vec![
                    ("Reason or evidence", empty()),
                    ("Remaining objection (optional)", empty()),
                ];
                if actions[i] == "Defer" {
                    fields.push(("Revisit YYYY-MM-DD (optional)", empty()));
                }
                let result = retry_form(
                    actions[i],
                    "This records just this point. The conversation stays open.",
                    &mut fields,
                    |v| {
                        call(
                            home,
                            Action::Resolve {
                                revisit: v.get(2).filter(|s| !s.is_empty()).cloned(),
                                guard: Some(gladsheim_core::inbox::guard(view, point)?),
                                id: id.clone(),
                                number,
                                verdict: [
                                    Verdict::Confirmed,
                                    Verdict::Rejected,
                                    Verdict::Deferred,
                                    Verdict::Fixed,
                                ][i],
                                evidence: v[0].clone(),
                                objection: (!v[1].is_empty()).then(|| v[1].clone()),
                            },
                        )
                    },
                )?;
                return Ok(result.map(|_| (id, empty())));
            }
        }
        'y' if view["phase"] == "blind" => {
            let (title, options) = partial(view);
            if setup::choose(&title, options)? != Some(1) {
                return Ok(None);
            }
            Action::RevealPartial { id }
        }
        'k' => {
            let job = view["jobs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|j| {
                    matches!(field(&j["state"]), "ready" | "uncertain")
                        || j["voice"].is_object() && j["state"] != "done"
                })
                .min_by_key(|j| (j["state"] != "uncertain", !j["voice"].is_object()))
                .context("No pending turn")?;
            call(
                home,
                Action::Pass {
                    job: field(&job["job"]).to_string(),
                },
            )?;
            return Ok(Some((id, String::new())));
        }
        's' => return launch(home, view),
        'x' if view["can"]["interrupt"] == "ok" => {
            let Some(v) = form(
                "Interrupt this round",
                "Keep spent turns. Cancel outstanding replies and pause. Remote work may continue.",
                &[("Type interrupt to confirm", empty())],
            )?
            else {
                return Ok(None);
            };
            ensure!(v[0] == "interrupt", "Round still active");
            // The owner's round, whatever participants said among themselves since.
            let last = view["jobs"]
                .as_array()
                .and_then(|jobs| jobs.iter().rev().find(|j| j["asked_by"].is_null()))
                .context("no pending turn")?;
            call(
                home,
                Action::Interrupt {
                    id: id.clone(),
                    after: field(&last["job"]).into(),
                },
            )?;
            return Ok(Some((
                id,
                "Interrupted. Resume with u, then send a correction.".into(),
            )));
        }
        'x' => {
            let Some(v) = form(
                "Stop thread",
                "Delivery is uncertain. Check gladsheim recover before closing.",
                &[("Type stop to close this thread", empty())],
            )?
            else {
                return Ok(None);
            };
            ensure!(v[0] == "stop", "Thread is still open");
            Action::Stop { id }
        }
        'r' if view["phase"] == "blind" => Action::Reveal { id },
        '!' if view["remaining"] == 0 => return decide::stop(home, view, "No turns left."),
        '!' if expired(view) => return decide::stop(home, view, "Time expired."),
        '!' | 'r' | '@' | 'o' | '3' | 'f' | 'g' | 'i' | 'n' | 'G' | 't' | 'a' | 'b' | 'm' | 'w'
        | 'h' | 'c' => {
            return compose::write(home, view, key, native_enabled, drafts, focus, None);
        }
        'l' => {
            let remaining = view["remaining"].as_u64().unwrap_or(0);
            let expired = expired(view);
            let Some(v) = form(
                "Extend this thread",
                &format!(
                    "{remaining} turns left, {}. One reply costs one turn. No messages will be sent.",
                    reading::time_left(view)
                ),
                // Only conversations route what participants say to each other.
                &[
                    (
                        "Add turns   ·   up to 100 remaining",
                        if remaining < 2 { "20" } else { "0" }.into(),
                    ),
                    (
                        "Add hours   ·   up to 30 days",
                        if expired { "24" } else { "0" }.into(),
                    ),
                    (
                        "Turns among participants per message   ·   0 to 8",
                        view["exchanges"].as_i64().unwrap_or(2).to_string(),
                    ),
                ][..if matches!(field(&view["purpose"]), "chat" | "brainstorm") {
                    3
                } else {
                    2
                }],
            )?
            else {
                return Ok(None);
            };
            let (turns, hours): (i64, i64) = (v[0].parse()?, v[1].parse()?);
            let exchanges = v
                .get(2)
                .map(|count| count.parse::<u8>())
                .transpose()?
                .filter(|&count| view["exchanges"] != count);
            Action::Limits {
                id,
                turns,
                hours,
                exchanges,
            }
        }
        'N' => {
            let people = view["participants"].as_array().context("missing roster")?;
            let fields: Vec<_> = people
                .iter()
                .map(|p| (field(&p["seat"]), field(&p["label"]).to_owned()))
                .collect();
            let saved = retry_form(
                "Names",
                "Shown in the history. @name asks one participant. Seats and history stay the same.",
                &mut fields.clone(),
                |v| {
                    let labels = fields
                        .iter()
                        .zip(v)
                        .filter(|((_, old), label)| old != *label)
                        .map(|((seat, _), label)| ((*seat).to_owned(), label.clone()))
                        .collect();
                    call(
                        home,
                        Action::Names {
                            id: id.clone(),
                            labels,
                        },
                    )
                },
            )?;
            return Ok(saved.map(|_| (id, "Names saved".into())));
        }
        'O' => {
            let order = match reading::order(view) {
                "together" => gladsheim_core::Order::RoundRobin,
                "round-robin" => gladsheim_core::Order::D20,
                _ => gladsheim_core::Order::Together,
            };
            let view = call(
                home,
                Action::SetOrder {
                    id: id.clone(),
                    order,
                },
            )?;
            return Ok(Some((
                id,
                format!(
                    "Order: {}. Applies to every shared question until you change it.",
                    reading::order_label(&view)
                ),
            )));
        }
        'V' => {
            let on = view["vm"] != true;
            let state = if on {
                gladsheim_core::Switch::On
            } else {
                gladsheim_core::Switch::Off
            };
            call(
                home,
                Action::Vm {
                    id: id.clone(),
                    state,
                },
            )?;
            let note = if on {
                "Turns that start from now on run in disposable VMs and may run commands there."
            } else {
                "Turns that start from now on run without a VM."
            };
            return Ok(Some((id, note.into())));
        }
        'p' => Action::Pause { id },
        'u' => Action::Resume { id },
        'U' => {
            let cancel = view["continuation"].is_object();
            let reset = continuation::Options {
                cancel,
                at_reset: !cancel,
            };
            let out = call(
                home,
                Action::ResumeWith {
                    id: id.clone(),
                    reset,
                },
            )?;
            return Ok(Some((id, provider_limits::scheduled(&out))));
        }
        'd' => {
            let confirmed = |n: &Value| {
                let points = view["points"].as_array().into_iter().flatten();
                points
                    .filter(|p| p["number"] == *n)
                    .any(|p| p["status"] == "confirmed")
            };
            let left: Vec<String> = view["unresolved"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|n| {
                    match view["points"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|p| p["number"] == *n)
                        .and_then(|p| p["missing_source"].as_str())
                    {
                        Some(source) => format!("P{n} not checkable · missing {source}"),
                        None if confirmed(n) => format!("P{n} confirmed, not fixed"),
                        None => format!("P{n}"),
                    }
                })
                .collect();
            let mut hint = if left.is_empty() {
                "This closes the thread. Include the reason or a reference.".to_owned()
            } else {
                format!(
                    "This closes the thread. Still unresolved: {}. Include the reason or a reference.",
                    left.join(", ")
                )
            };
            let mut coverage = field(&view["criterion_table"]).to_owned();
            if !coverage.is_empty() {
                coverage.push_str("\n\n");
            }
            for (i, j) in view["jobs"].as_array().into_iter().flatten().enumerate() {
                if let Some(summary) = j["coverage_text"].as_str() {
                    coverage += &format!(
                        "Turn {} · {}\n{summary}\n\n",
                        i + 1,
                        reading::author(view, j)
                    );
                }
            }
            if !coverage.is_empty() {
                setup::read("Review coverage before deciding", &hint, &coverage)?;
            }
            let mut fields = [
                ("Decision", empty()),
                ("Reason or evidence", empty()),
                ("Remaining objection (optional)", empty()),
                ("Revisit YYYY-MM-DD (optional)", empty()),
            ];
            let mut selected = 0;
            loop {
                let Some(v) = edit_fields(
                    "Record human decision",
                    &hint,
                    &fields,
                    Submit::Save(selected),
                )?
                else {
                    return Ok(None);
                };
                let record = serde_json::from_value(
                    json!({"revisit":(!v[3].is_empty()).then_some(&v[3]),"objection":(!v[2].trim().is_empty()).then_some(&v[2])}),
                )?;
                let action = Action::Decide {
                    id: id.clone(),
                    decision: v[0].clone(),
                    evidence: v[1].clone(),
                    record,
                };
                match call(home, action) {
                    Ok(_) => return Ok(Some((id, String::new()))),
                    Err(err) => hint = err.to_string(),
                }
                selected = if hint == gladsheim_core::inbox::INVALID_DATE {
                    3
                } else if v[0].trim().is_empty() {
                    0
                } else {
                    1
                };
                for ((_, value), input) in fields.iter_mut().zip(v) {
                    *value = input;
                }
            }
        }
        'e' | 'y' | '4' => {
            let (title, action, prefix) = if key == 'y' {
                let points = if view["points"].is_array() {
                    let Some(points) = setup::choose_points(view, false)? else {
                        return Ok(None);
                    };
                    points
                } else {
                    Vec::new()
                };
                (
                    "Save ADR draft",
                    Action::Adr {
                        id: id.clone(),
                        points,
                    },
                    "adr",
                )
            } else if key == '4' {
                (
                    "Save reader copy",
                    Action::ReadingCopy { id: id.clone() },
                    "reading",
                )
            } else {
                (
                    "Export decision",
                    Action::Export { id: id.clone() },
                    "decision",
                )
            };
            let Some(v) = form(
                title,
                if key == '4' {
                    "Includes all published replies. Review for sensitive text before sharing."
                } else {
                    "Markdown file in your current directory or an absolute path. Existing files are protected."
                },
                &[(
                    "File",
                    if key == '4' {
                        "reading.md".into()
                    } else {
                        format!("{prefix}-{id}.md")
                    },
                )],
            )?
            else {
                return Ok(None);
            };
            let markdown = call(home, action)?;
            let path = Path::new(&v[0]);
            let mut file = tempfile::NamedTempFile::new_in(
                path.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new(".")),
            )?;
            file.write_all(markdown.as_str().context("invalid export")?.as_bytes())?;
            file.as_file().sync_all()?;
            file.persist_noclobber(path)
                .context("Could not save new file")?;
            return Ok(Some((id, format!("Saved {}", v[0]))));
        }
        _ => return Ok(None),
    };
    let result = call(home, action)?;
    Ok(Some((
        result["id"]
            .as_str()
            .context("missing review id")?
            .to_owned(),
        String::new(),
    )))
}

use gladsheim_core::{
    channel::{previous_native, profile_spec},
    delivery::startable,
};
fn resumable(view: &Value, job: &Value) -> bool {
    // A session inside a VM ends with it, also when the room has left VMs since. A
    // start that failed there left no session.
    view["vm"] != true
        && !(job["vm"] == true && job["state"] == "done")
        && job["point"]["material"].is_null()
        && job["point_questions"].is_null()
        && job["reassessment"] != true
}

fn launch(home: &Path, view: &Value) -> Result<Option<(String, String)>> {
    let id = field(&view["id"]).to_owned();
    let jobs = view["jobs"].as_array().context("missing jobs")?;
    let mut ready: Vec<_> = jobs
        .iter()
        .filter(|j| j["state"] == "ready" && startable(view, j))
        .collect();
    let shared = ready
        .first()
        .is_some_and(|job| job["discussion"].is_object());
    let direct = ready.first().is_some_and(|job| {
        job["room_reply"] == true
            && job["point_questions"].is_null()
            && job["point"]["material"].is_null()
    });
    if shared
        && view["participants"]
            .as_array()
            .is_some_and(|p| p.len() == 2)
        && let Some(next) = gladsheim_core::mention::latest(jobs)
            .filter(|j| j["state"] == "waiting" && startable(view, j))
    {
        // The waiting seat may already have a client approved for automatic handoff.
        let approved: bool = crate::second::read_db(home)?.query_row(
            "SELECT EXISTS(SELECT 1 FROM round_profiles WHERE job=?)",
            [field(&next["job"])],
            |r| r.get(0),
        )?;
        if !approved {
            ready.push(next);
        }
        ready.sort_by_key(|j| field(&j["seat"]));
    }
    let config = crate::presets::Config::load(home)?;
    let defaults = call(home, Action::LastProfiles)
        .context("Cannot load profiles. Restart the engine after updating Gladsheim")?;
    let mut fields = Vec::new();
    let mut prior = None;
    for job in &ready {
        let seat = field(&job["seat"]);
        let previous = address::client(jobs, seat);
        let opening = view["participants"]
            .as_array()
            .and_then(|people| people.iter().position(|p| p["seat"] == seat))
            .and_then(|i| view["launch"]["pair"][i].as_str());
        let remembered = previous.is_none() && opening.is_none();
        let profile = if let Some(last) = previous {
            // A pass keeps the profile, but only the latest turn can be resumed.
            if !shared
                && ready.len() == 1
                && resumable(view, last)
                && resumable(view, job)
                && previous_native(jobs, seat).is_some()
            {
                prior = Some(field(&last["job"]).to_string());
            }
            profile_spec(&last["native"])
        } else if let Some(spec) = opening {
            spec.to_owned()
        } else {
            config.profile(seat, profile_spec(&defaults[seat]))
        };
        let label = match (seat, remembered && !profile.is_empty()) {
            ("a", true) => "Profile A   ·   Default",
            ("b", true) => "Profile B   ·   Default",
            ("c", _) => "Profile C",
            ("d", _) => "Profile D",
            ("e", _) => "Profile E",
            ("f", _) => "Profile F",
            ("g", _) => "Profile G",
            ("h", _) => "Profile H",
            ("a", false) => "Profile A",
            _ => "Profile B",
        };
        fields.push((label, profile));
    }
    if prior.is_some() {
        fields.push((
            if direct {
                "Session   fresh with shared history / resume previous session"
            } else {
                "Session   fresh (no prior answers) / resume (same audience only)"
            },
            "fresh".into(),
        ));
    }
    let seats = ready
        .iter()
        .map(|j| field(&j["seat"]).to_uppercase())
        .collect::<Vec<_>>()
        .join(" + ");
    let title = if shared {
        format!(
            "Send to {seats}   ·   {}",
            field(
                &gladsheim_core::mention::latest(jobs).context("missing turn")?["discussion"]["summary"]
            )
        )
    } else {
        format!("Send to {seats}   ·   {}", field(&view["revision"]))
    };
    let Some(values) = edit_fields(
        &title,
        if direct {
            "A fresh client receives the shared history, including published answers. F2 Claude   F3 Codex"
        } else if shared {
            "Fresh sessions share initial answers and shared rounds. F2 Claude   F3 Codex"
        } else {
            "F2 Claude   F3 Codex   or provider:model:effort   Ctrl-U clears"
        },
        &fields,
        Submit::Start(if ready.len() > 2 {
            "[ F5  Start remaining reviewers ]"
        } else if ready.len() == 2 {
            "[ F5  Start both reviewers ]"
        } else {
            "[ F5  Start reviewer ]"
        }),
    )?
    else {
        return Ok(None);
    };
    match ready.as_slice() {
        [job] => {
            let resume = if prior.is_some() {
                match values[1].as_str() {
                    "resume" => prior,
                    "fresh" => None,
                    _ => bail!("Choose fresh or resume"),
                }
            } else {
                None
            };
            call(home, run_request(field(&job["job"]), &values[0], resume)?)?;
        }
        [a, b]
            if a["state"] == "waiting"
                || b["state"] == "waiting"
                || (view["phase"] == "blind" && jobs.len() == 2) =>
        {
            // Bind the launch to the job IDs displayed before confirmation.
            run_pair(home, view, &values[0], &values[1])?;
        }
        batch if !batch.is_empty() => {
            let requests = batch
                .iter()
                .zip(values.iter())
                .map(|(job, profile)| run_request(field(&job["job"]), profile, None))
                .collect::<Result<Vec<_>>>()?;
            for request in requests {
                call(home, request)?;
            }
        }
        _ => bail!("No pending seats"),
    }
    Ok(Some((id, String::new())))
}

enum Selection {
    Fresh(
        usize,
        Option<usize>,
        gladsheim_core::MaterialChoice,
        Option<(usize, usize)>,
    ),
    Answer(usize, Option<usize>, Option<(usize, usize)>),
    Revisit(usize),
}

/// Review the exact attributed quotation before adding it to the other seat's prompt.
fn counterpoint(
    view: &Value,
    focus: Option<usize>,
    reply: bool,
    native: bool,
) -> Result<Option<Selection>> {
    ensure!(view["phase"] == "open", "Reveal answers first");
    let jobs: Vec<_> = view["jobs"]
        .as_array()
        .context("missing contributions")?
        .iter()
        .enumerate()
        .filter(|(_, job)| {
            job["answer"].is_string() && job["shared"] == true && (!reply || job["voice"].is_null())
        })
        .collect();
    let mut index = jobs
        .iter()
        .position(|(i, _)| Some(*i) == focus)
        .or_else(|| jobs.len().checked_sub(1))
        .context("no contributions")?;
    let mut offset = 0usize;
    let mut raw = false;
    let mut part: usize = 0;
    let mut first: Option<(usize, usize)> = None;
    loop {
        let job = jobs[index].1;
        let selected = first.map_or(job, |(i, _)| &view["jobs"][i]);
        let to = match field(&selected["seat"]) {
            "a" if view["participants"].as_array().is_some_and(|p| p.len() > 1) => "B",
            _ => "A",
        };
        let answer = job["answer"].as_str().context("missing published answer")?;
        let parts = gladsheim_core::paragraphs(answer);
        let answer = if part == 0 { answer } else { parts[part - 1] };
        let scope = if part == 0 {
            "Whole answer".into()
        } else {
            format!("Paragraph {part}/{}", parts.len())
        };
        let hint = format!(
            "{scope}   ·   [ ] select paragraph   0 whole   v {}",
            if raw { "format" } else { "original" }
        );
        let hint = if reply {
            hint
        } else if let Some((i, n)) = first {
            format!(
                "First {}.{n} · choose opposing paragraph · + undo · {scope} · [ ]",
                i + 1
            )
        } else {
            format!("+ compare paragraphs   {hint}")
        };
        let sender = reading::author(view, job);
        let target = name(view, &to.to_lowercase());
        let (w, h) = terminal::size()?;
        let width = usize::from(w.saturating_sub(6)).clamp(1, 108);
        let x = usize::from(w).saturating_sub(width + 4) / 2;
        let height = usize::from(h);
        let mut screen = Screen::new(w, h, env::var_os("NO_COLOR").is_none(), false);
        let page = height.saturating_sub(7).max(1);
        let lines = if raw {
            wrap(answer, width)
        } else {
            wrap(&prose(answer), width)
        };
        let last = lines.len().saturating_sub(page);
        offset = offset.min(last);
        screen.panel(
            x,
            0,
            width + 4,
            height,
            if reply {
                "Reply to author"
            } else {
                "Cross-check an answer"
            },
        );
        screen.put(
            x + 2,
            1,
            width,
            &format!(
                "{}   ·   answer {} of {}",
                if reply {
                    format!("Reply to {sender}")
                } else if first.is_some() {
                    format!("Ask {target} · opposing statement from {sender}")
                } else {
                    format!("Ask {target} to check {sender}")
                },
                jobs[index].0 + 1,
                view["jobs"].as_array().unwrap().len()
            ),
            GOLD,
        );
        screen.put(x + 2, 2, width, &hint, ACCENT);
        let revisit = !reply && job["point"]["material"].is_string() && job["voice"].is_null();
        let independent = !reply && native;
        let original = independent && view["purpose"] == "review";
        if independent {
            let more = if original { "   [I] with Git" } else { "" };
            let reuse = if revisit { "   [p] reuse claim" } else { "" };
            screen.put(
                x + 2,
                3,
                width,
                &format!("[i] Independent check · excerpt only{more}{reuse}"),
                GOLD,
            );
        } else if revisit {
            screen.put(
                x + 2,
                3,
                width,
                "[p] Reuse the original claim and question from this check",
                GOLD,
            );
        }
        for (i, line) in lines.iter().skip(offset).take(page).enumerate() {
            screen.put(x + 2, 4 + i, width, line, "");
        }
        screen.put(
            x + 2,
            height.saturating_sub(2),
            width,
            "Enter edit question   Left/Right answer   Up/Down scroll   Esc cancel",
            ACCENT,
        );
        let mut out = io::stdout().lock();
        out.write_all(screen.finish().as_bytes())?;
        out.flush()?;
        drop(out);
        let code = match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => k.code,
            Event::Mouse(m) => match m.kind {
                MouseEventKind::ScrollUp => KeyCode::Up,
                MouseEventKind::ScrollDown => KeyCode::Down,
                MouseEventKind::Down(MouseButton::Left)
                    if usize::from(m.row) == height.saturating_sub(2)
                        && (x + 2..x + 21).contains(&usize::from(m.column)) =>
                {
                    KeyCode::Enter
                }
                _ => continue,
            },
            _ => continue,
        };
        match code {
            KeyCode::Esc => return Ok(None),
            KeyCode::Char('+') if !reply => {
                if first.take().is_none() {
                    first = Some((jobs[index].0, part.max(1)));
                    index = (index + 1) % jobs.len();
                    part = 1;
                    offset = 0;
                }
            }
            KeyCode::Char(c @ ('[' | ']' | '0')) => {
                let count = parts.len() + 1;
                part = match c {
                    '0' => 0,
                    '[' => (part + count - 1) % count,
                    _ => (part + 1) % count,
                };
                offset = 0;
            }
            KeyCode::Char('v') => {
                raw = !raw;
                offset = 0;
            }
            KeyCode::Left | KeyCode::BackTab => {
                part = 0;
                index = (index + jobs.len() - 1) % jobs.len();
                offset = 0;
            }
            KeyCode::Right | KeyCode::Tab => {
                part = 0;
                index = (index + 1) % jobs.len();
                offset = 0;
            }
            KeyCode::Up => offset = offset.saturating_sub(1),
            KeyCode::Down => offset += 1,
            KeyCode::PageUp => offset = offset.saturating_sub(page),
            KeyCode::PageDown => offset += page,
            KeyCode::Home => offset = 0,
            KeyCode::End => offset = last,
            KeyCode::Enter | KeyCode::Char('i' | 'I' | 'p')
                if first.is_some()
                    && (part == 0
                        || first == Some((jobs[index].0, part))
                        || code == KeyCode::Char('p')) =>
            {
                continue;
            }
            KeyCode::Char(c @ ('i' | 'I'))
                if (c == 'i' && independent) || (c == 'I' && original) =>
            {
                let material = if c == 'I' {
                    gladsheim_core::MaterialChoice::Original
                } else {
                    gladsheim_core::MaterialChoice::Argument
                };
                return Ok(Some(Selection::Fresh(
                    first.map_or(jobs[index].0, |x| x.0),
                    first.map(|x| x.1).or((part > 0).then_some(part)),
                    material,
                    first.map(|_| (jobs[index].0, part)),
                )));
            }
            KeyCode::Char('p') if revisit => return Ok(Some(Selection::Revisit(jobs[index].0))),
            KeyCode::Enter => {
                return Ok(Some(Selection::Answer(
                    first.map_or(jobs[index].0, |x| x.0),
                    first.map(|x| x.1).or((part > 0).then_some(part)),
                    first.map(|_| (jobs[index].0, part)),
                )));
            }
            _ => (),
        }
    }
}

/// Leaving the owner UI affects only the displayed review. A disconnected
/// terminal never issues a pause, stop or restart on behalf of the operator.
pub(super) fn leave(home: &Path, view: &Value) -> Result<bool> {
    if !matches!(field(&view["phase"]), "blind" | "open")
        || env::var("GLADSHEIM_ROOM_EXIT").as_deref() == Ok("detach")
    {
        return Ok(true);
    }
    let id = field(&view["id"]).to_owned();
    let mut selected = 0usize;
    let mut choices = vec![
        ('b', "Back to the room"),
        ('k', "Keep state and detach"),
        ('p', "Pause new starts and detach"),
        ('x', "Stop this thread and detach"),
    ];
    if !commands(view, false).iter().any(|(c, _)| *c == 'p') {
        choices.retain(|(c, _)| *c != 'p');
    }
    let mut message = "Other rooms keep their state. Running turns may finish during a pause.";
    loop {
        let (w, h) = terminal::size()?;
        let width = usize::from(w.saturating_sub(6)).clamp(1, 86);
        let x = usize::from(w).saturating_sub(width + 4) / 2;
        let y = usize::from(h).saturating_sub(14) / 2;
        let mut screen = Screen::new(w, h, env::var_os("NO_COLOR").is_none(), false);
        screen.panel(x, y, width + 4, 14, "Leave active thread?");
        screen.put(x + 2, y + 2, width, field(&view["question"]), GOLD);
        screen.put(x + 2, y + 3, width, reading::phase(view), "");
        screen.put(x + 2, y + 4, width, message, "");
        for (i, (key, label)) in choices.iter().enumerate() {
            let mark = if selected == i { ">" } else { " " };
            screen.put(
                x + 2,
                y + 6 + i,
                width,
                &format!("{mark} [{key}] {label}"),
                if selected == i { ACTIVE } else { ACCENT },
            );
        }
        screen.put(
            x + 2,
            y + 11,
            width,
            "Tab select   Enter confirm   Esc back",
            ACCENT,
        );
        let mut out = io::stdout().lock();
        out.write_all(screen.finish().as_bytes())?;
        out.flush()?;
        drop(out);
        let choice = match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press && !chord(&k) => match k.code {
                KeyCode::Esc => return Ok(false),
                KeyCode::Tab | KeyCode::Down => {
                    selected = (selected + 1) % choices.len();
                    continue;
                }
                KeyCode::BackTab | KeyCode::Up => {
                    selected = (selected + choices.len() - 1) % choices.len();
                    continue;
                }
                KeyCode::Enter => choices[selected].0,
                KeyCode::Char(key) => key,
                _ => continue,
            },
            Event::Mouse(m)
                if m.kind == MouseEventKind::Down(MouseButton::Left)
                    && (x + 2..x + 2 + width).contains(&usize::from(m.column))
                    && (y + 6..y + 6 + choices.len()).contains(&usize::from(m.row)) =>
            {
                choices[usize::from(m.row) - y - 6].0
            }
            _ => continue,
        };
        match choice {
            'b' => return Ok(false),
            'k' => return Ok(true),
            'p' if choices.iter().any(|(c, _)| *c == 'p') => {
                call(home, Action::Pause { id })?;
                return Ok(true);
            }
            'x' => {
                let Some(values) = form(
                    "Stop this thread?",
                    "This closes the thread. Remote work may still finish.",
                    &[("Type stop to confirm", String::new())],
                )?
                else {
                    continue;
                };
                if values[0] == "stop" {
                    call(home, Action::Stop { id })?;
                    return Ok(true);
                }
                message = "Confirmation did not match. The thread remains open.";
            }
            _ => (),
        }
    }
}

pub(super) fn message_keys(native: bool) -> String {
    let action = if native { "Send" } else { "Queue for CLI" };
    let (send, newline) = if editor_input::lines().submits(false, true) {
        ("Enter", "Ctrl-N")
    } else {
        ("F2", "Enter")
    };
    format!("{send}   {action} from message field\n{newline}   New line")
}

pub(super) fn help(text: &str) -> Result<()> {
    setup::read(
        "Room shortcuts",
        "Available actions depend on this conversation.",
        text,
    )
}
