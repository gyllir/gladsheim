//! Forseti's decision steps in the room, reached through `!`. The contract
//! is `gladsheim_core::forseti::choices`: this module only asks and shows.
use super::*;
use gladsheim_core::forseti::choices::{self, Move};

pub(super) enum Mode {
    Begin,
    /// Holds the form's hint: the open question and the answers on offer.
    Answer(String),
}

const BEGIN: &str = "Decide step by step";
const ANSWER: &str = "Answer the open decision step";

pub(super) fn open(view: &Value) -> Option<Value> {
    choices::read(view, None)
        .ok()
        .filter(|step| step["open"] == true)
}

/// Why nobody can answer the open step. The owner can still stop it.
pub(super) fn stuck(view: &Value, step: &Value, native: bool) -> Option<&'static str> {
    if step["voice"].is_object() {
        (!native).then_some("Its fresh client needs an engine with --enable-native.")
    } else {
        let people = view["participants"].as_array();
        people?
            .iter()
            .any(|p| p["seat"] == step["seat"] && p["session"] == true)
            .then_some("A running session holds the seat of its moderator, so it takes no answer.")
    }
}

/// Stopping needs no client, turn or time.
pub(super) fn stop(home: &Path, view: &Value, why: &str) -> Result<Option<(String, String)>> {
    if !repositories::confirm(
        "Stop the open decision step?",
        "Stop",
        &format!("{why} Nothing will be sent."),
    )? {
        return Ok(None);
    }
    crate::decide::stop(home, view)?;
    Ok(Some((
        field(&view["id"]).to_owned(),
        "Decision step stopped. Nothing sent.".into(),
    )))
}

/// Entries below the seats in the `!` list.
pub(super) fn entries(view: &Value) -> Vec<(String, String)> {
    let mut items = vec![];
    if open(view).is_some() {
        items.push((
            ANSWER.into(),
            "A number, a short text or stop. Stopping sends nothing.".into(),
        ));
    }
    items.push((
        BEGIN.into(),
        "Forseti asks only the next question you can decide, with a recommendation. One turn per step."
            .into(),
    ));
    items
}

/// The owner picked entry `index` below the seats: who moderates, and how.
pub(super) fn pick(
    view: &Value,
    index: usize,
    seats: &[&'static str],
    native: bool,
) -> Result<Option<(Mode, Option<&'static str>)>> {
    if let Some(step) = open(view).filter(|_| index == 0) {
        let seat = seats.iter().find(|s| step["seat"] == **s);
        let seat = if step["voice"].is_object() {
            None
        } else {
            Some(*seat.context("This moderator is now in a session. Start a fresh step.")?)
        };
        let first = step["outline"][0][1].as_str().unwrap_or_default();
        let answers: Vec<&str> = step["answers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        // The answers lead: the form cuts a long hint, and the step itself is in the room.
        let hint = format!(
            "Answer with {} or your own text. Esc sends nothing.   {first}",
            answers.join(", ")
        );
        return Ok(Some((Mode::Answer(hint), seat)));
    }
    if seats.is_empty() {
        return Ok(Some((Mode::Begin, None)));
    }
    let mut items: Vec<_> = seats
        .iter()
        .map(|s| {
            (
                name(view, s),
                "Moderates the steps. Fresh session, published replies only.".into(),
            )
        })
        .collect();
    if native {
        items.push((
            "Independent moderator".into(),
            "One fresh client. No seat needed.".into(),
        ));
    }
    let title = "Decide step by step   ·   choose the moderator";
    Ok(setup::choose(title, items)?.map(|i| (Mode::Begin, seats.get(i).copied())))
}

/// Title, hint and field label of the form.
pub(super) fn form(mode: &Mode) -> (&'static str, &str, &'static str) {
    match mode {
        Mode::Begin => (
            BEGIN,
            // One line: the form cuts a longer hint.
            "The next question you can decide, with a recommendation. One step per turn. You decide.",
            "Your question   ·   optional, empty continues or uses the room's question",
        ),
        Mode::Answer(hint) => ("Decision step", hint, "Your answer"),
    }
}

/// Keeps a step's unsent text apart from a moderation focus for the same seat. An
/// open step is the room's last turn.
pub(super) fn draft(seat: &str, mode: &Option<Mode>, jobs: &[Value]) -> String {
    match mode {
        None => seat.into(),
        Some(Mode::Begin) => format!("{seat}:begin"),
        Some(Mode::Answer(_)) => {
            let step = jobs.last().map_or("", |j| field(&j["job"]));
            format!("{seat}:answer:{step}")
        }
    }
}

/// The text a step would send. Nothing for a stop or an answer still missing.
pub(super) fn request(view: &Value, seat: &str, mode: &Mode, text: &str) -> Result<Option<String>> {
    if matches!(mode, Mode::Answer(_)) && text.trim().is_empty() {
        return Ok(None);
    }
    Ok(match action(view, seat, mode, text)? {
        Ok(Action::Challenge { question, .. }) => Some(question),
        _ => None,
    })
}

/// The request to send, or the notice for a stop, which sends nothing.
pub(super) fn action(
    view: &Value,
    seat: &str,
    mode: &Mode,
    text: &str,
) -> Result<std::result::Result<Action, String>> {
    Ok(match mode {
        Mode::Begin => Ok(choices::begin(view, seat, Some(text))?),
        Mode::Answer(_) => match choices::reply(view, text)? {
            Move::Step(action) => Ok(*action),
            Move::Stop(summary) => {
                let settled = summary["settled"].as_array().map_or(0, Vec::len);
                Err(format!(
                    "{} {settled} answered so far. Nothing is decided: record your decision yourself.",
                    field(&summary["reason"])
                ))
            }
        },
    })
}
