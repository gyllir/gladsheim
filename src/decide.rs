//! Command-line adapter for Forseti's decision steps. The contract lives in
//! `gladsheim_core::forseti::choices`; this only picks the call.
use anyhow::{Context, Result, bail, ensure};
use gladsheim_core::{
    Action,
    forseti::{
        self,
        choices::{self, Move},
    },
    meeting::Role,
};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Mode {
    /// Start in this conversation. The text is your question, or empty for the room's.
    Begin,
    /// Answer the open step: a number, a short text, ok, unknown or again.
    Answer,
}

pub fn stop(home: &std::path::Path, view: &Value) -> Result<()> {
    let step = choices::read(view, None)?;
    crate::call(
        home,
        Action::StopStep {
            id: view["id"].as_str().context("missing room")?.into(),
            job: step["job"].as_str().context("missing step")?.into(),
        },
    )?;
    Ok(())
}

/// `gladsheim forseti ROOM`: the latest Forseti turn, read by its kind. With
/// an answer, preview the next step or record a stop.
pub fn shown(
    home: &std::path::Path,
    view: &Value,
    roles: &[Role],
    job: Option<&str>,
    answer: Option<&str>,
) -> Result<Value> {
    let jobs = view["jobs"].as_array().context("missing turns")?;
    let turn = match job {
        Some(id) => jobs.iter().find(|j| j["job"] == id),
        None => jobs.iter().rev().find(|j| j["forseti"].is_string()),
    };
    let step = turn.is_some_and(|j| j["forseti"] == "step");
    if let Some(answer) = answer {
        ensure!(step && job.is_none(), "No decision step to answer here.");
        return Ok(match choices::reply(view, answer)? {
            Move::Stop(summary) => {
                stop(home, view)?;
                json!({"move":"stop","text":choices::stopped(&summary),"summary":summary})
            }
            Move::Step(action) => match *action {
                Action::Challenge { seat, .. } => json!({"move":"step","seat":seat}),
                Action::Voice(req) => json!({"move":"step","profile":req.profile}),
                _ => bail!("unexpected step"),
            },
        });
    }
    if step {
        return choices::read(view, turn.and_then(|j| j["job"].as_str()));
    }
    forseti::read(view, roles, job)
}

/// `--step`: turn a shared challenge bound to the latest reply into the step
/// request. The engine's brief replaces the text; a changed room is refused.
pub fn request(view: &Value, cmd: &Action, mode: Mode) -> Result<Action> {
    let Action::Challenge {
        seat,
        question,
        shared_context: true,
        criterion: false,
        after: Some(after),
        ..
    } = cmd
    else {
        bail!("a decision step requires a shared challenge bound to the latest reply");
    };
    let request = match mode {
        Mode::Begin => choices::begin(view, seat, Some(question))?,
        Mode::Answer => match choices::reply(view, question)? {
            Move::Step(action) => *action,
            Move::Stop(summary) => bail!("{}", choices::stopped(&summary)),
        },
    };
    ensure!(
        matches!(&request, Action::Challenge { after: latest, seat: to, .. }
            if latest.as_ref() == Some(after) && to == seat),
        "Conversation changed. Check the latest replies before sending."
    );
    Ok(request)
}
