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

/// Record the stop and say what is settled.
fn stopped(home: &std::path::Path, view: &Value, summary: &Value) -> Result<Value> {
    stop(home, view)?;
    Ok(json!({"move":"stop","text":choices::stopped(summary),"summary":summary}))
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
            Move::Stop(summary) => stopped(home, view, &summary)?,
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

/// The room as it was when this turn was the latest. The same command after a lost
/// reply builds the same request, so its send ID leads to the saved turn. The engine
/// still refuses a new send that is not bound to the latest reply.
pub fn as_of(mut view: Value, after: &str) -> Value {
    if let Some(jobs) = view["jobs"].as_array_mut()
        && let Some(at) = jobs.iter().position(|j| j["job"] == after)
        && at + 1 < jobs.len()
    {
        jobs.truncate(at + 1);
        // The saved turn already paid for itself.
        view["remaining"] = json!(view["remaining"].as_i64().unwrap_or_default() + 1);
    }
    view
}

/// `--step`: turn a shared challenge bound to the latest reply into the step
/// request. The engine's brief replaces the text; a changed room is refused.
/// A stop is recorded here and sends nothing.
pub fn request(home: &std::path::Path, view: Value, cmd: &Action, mode: Mode) -> Result<Move> {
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
    let view = as_of(view, after);
    let jobs = view["jobs"].as_array().context("missing turns")?;
    ensure!(
        jobs.last().is_some_and(|j| j["job"] == *after),
        "Conversation changed. Check the latest replies before sending."
    );
    let owner = |seat: &str| {
        format!(
            "This step belongs to seat {}. Answer it with that seat.",
            seat.to_uppercase()
        )
    };
    let action = match mode {
        Mode::Begin => choices::begin(&view, seat, Some(question))?,
        Mode::Answer => match choices::reply(&view, question)? {
            Move::Step(action) => *action,
            Move::Stop(summary) => {
                let step = choices::read(&view, None)?;
                let to = step["seat"].as_str().context("missing seat")?;
                ensure!(step["voice"].is_object() || to == seat, "{}", owner(to));
                return Ok(Move::Stop(stopped(home, &view, &summary)?));
            }
        },
    };
    match &action {
        Action::Challenge { seat: to, .. } if to == seat => (),
        Action::Challenge { seat: to, .. } => bail!("{}", owner(to)),
        Action::Voice(req) => bail!(
            "This step belongs to the independent profile {profile}. Answer it with gladsheim voice {} --client {profile} answer TEXT",
            req.id,
            profile = req.profile.as_deref().unwrap_or("PROFILE")
        ),
        _ => bail!("unexpected step"),
    }
    Ok(Move::Step(Box::new(action)))
}

#[test]
fn only_the_seat_of_a_step_can_stop_it() {
    let mut view = json!({"id":"r","phase":"open","paused":false,"remaining":3,
        "participants":[{"seat":"a"},{"seat":"b"}],"jobs":[
        {"job":"answer","seat":"a","state":"done","shared":true,"question":"q","answer":"x"}]});
    let Action::Challenge { question, .. } = choices::begin(&view, "b", None).unwrap() else {
        panic!()
    };
    let step = json!({"job":"step","seat":"b","state":"done","shared":true,"forseti":"step",
        "question":question,"answer":"FACT: Which one?\nBLOCKS: The choice."});
    view["jobs"].as_array_mut().unwrap().push(step);
    let cmd = Action::Challenge {
        id: "r".into(),
        seat: "a".into(),
        question: "stop".into(),
        criterion: false,
        shared_context: true,
        after: Some("step".into()),
    };
    let home = std::path::Path::new("");
    let error = request(home, view, &cmd, Mode::Answer).unwrap_err();
    assert!(error.to_string().contains("belongs to seat B"), "{error}");
}

#[test]
fn a_step_is_bound_to_the_named_turn() {
    let view = json!({"id":"r","phase":"open","paused":false,"remaining":3,
        "participants":[{"seat":"a"},{"seat":"b"}],"jobs":[
        {"job":"answer","seat":"a","state":"done","shared":true,"question":"q","answer":"x"},
        {"job":"report","seat":"a","asked_by":"a","state":"done","shared":true,"question":"r","answer":"y"}]});
    for after in ["answer", "report"] {
        let cmd = Action::Challenge {
            id: "r".into(),
            seat: "b".into(),
            question: "Next?".into(),
            criterion: false,
            shared_context: true,
            after: Some(after.into()),
        };
        let home = std::path::Path::new("");
        let Move::Step(action) = request(home, view.clone(), &cmd, Mode::Begin).unwrap() else {
            panic!()
        };
        assert!(matches!(*action, Action::Challenge { after: Some(bound), .. } if bound == after));
    }
}
