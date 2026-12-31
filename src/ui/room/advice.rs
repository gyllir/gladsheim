//! Optional advice while the owner is composing. The shared contract reads the
//! reply; this file only asks, shows and puts an accepted plan into the draft.
use super::*;
use gladsheim_core::{
    Order,
    forseti::{self, Opening},
    send::Submission,
};
use std::time::Duration;

/// One personal turn in a thread of its own. None when the owner leaves early.
fn turn(home: &Path, message: Action, profile: &str) -> Result<Option<Value>> {
    let submission = Submission {
        message,
        profiles: vec![profile.into()],
        resume: None,
        mattermost: None,
        token: uuid::Uuid::new_v4().to_string(),
        label: Default::default(),
    };
    let mut view = call(home, Action::Send(Box::new(submission)))?;
    let id = view["id"]
        .as_str()
        .context("missing advice thread")?
        .to_owned();
    setup::activity(profile)?;
    loop {
        let job = &view["jobs"][0];
        if job["answer"].is_string() {
            return Ok(Some(view));
        }
        if let Some(reason) = crate::clients::outcome(job) {
            bail!("{reason} Ask again here or in the Forseti thread.");
        }
        ensure!(
            view["paused"] != true
                && !job["omission"].is_string()
                && job["state"] != "uncertain"
                && view["phase"] == "open"
                && !view["notice"].is_string(),
            "Reply unavailable. Inspect the Forseti thread."
        );
        if event::poll(Duration::from_millis(300))? {
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press && k.code == KeyCode::Esc => {
                    return Ok(None);
                }
                Event::Resize(..) => setup::activity(profile)?,
                _ => (),
            }
        }
        view = call(home, Action::Show { id: id.clone() })?;
    }
}

/// The first message and order of an accepted plan. Roles go into the editor's plan.
pub(super) fn ask(
    editor: &mut setup::Editor<'_>,
    question: &str,
    profile: &str,
    count: usize,
    ordered: bool,
) -> Result<Option<(String, &'static str)>> {
    let Some(input) = edit_fields(
        "Forseti   ·   Which outcome are you aiming for?",
        "Shares your draft question and goal only. No project, notes or room history.",
        &[
            ("Goal for the discussion   ·   optional", String::new()),
            ("Profile for Forseti", profile.into()),
        ],
        Submit::Message("Enter ask once   Tab change model", None),
    )?
    else {
        return Ok(None);
    };
    let roles = crate::presets::Config::parse("")?.roles;
    let thought = forseti::thought(question, &input[0]);
    let mut clarified: Option<(String, String)> = None;
    // At most two turns: the contract accepts one clarifying question per thought.
    loop {
        let answered = clarified.as_ref().map(|(q, a)| (q.as_str(), a.as_str()));
        let root = compose::work_root()?;
        let request = forseti::opening_request(&thought, answered, count, &roles, root)?;
        let Some(view) = turn(editor.home, request, &input[1])? else {
            return Ok(None);
        };
        let opening = forseti::opening(&view, &roles);
        let mut text = String::new();
        for (label, line) in opening.outline() {
            text += &format!("{label}   {line}\n");
        }
        let answer = field(&view["jobs"][0]["answer"]);
        match opening {
            Opening::Clarify { question } => {
                // The answer form has one line for it.
                let width = usize::from(terminal::size()?.0.saturating_sub(8)).clamp(1, 96);
                if wrap(&question, width).len() > 1 {
                    setup::read(
                        "Forseti   ·   one question first",
                        "Enter goes on to your answer",
                        &question,
                    )?;
                }
                let Some(reply) = edit_fields(
                    "Forseti   ·   one question first",
                    &question,
                    &[("Your answer", String::new())],
                    Submit::Message("Enter answer and ask once more   Esc keep draft", None),
                )?
                else {
                    return Ok(None);
                };
                clarified = Some((question, reply[0].clone()));
            }
            Opening::Plan(plan) => {
                let before = setup::summary(&editor.plan, count);
                let advice = format!("Advice from {}\n{answer}", input[1]);
                text = format!("Current   {before}\n\n{text}\n{advice}");
                let label = if ordered {
                    "Roles, order and guiding question go to your draft. Edit there."
                } else {
                    "Roles and guiding question go to your draft. It has no speaking order."
                };
                if !setup::suggest(label.into(), text)? {
                    return Ok(None);
                }
                plan.apply(&mut editor.plan, &roles)?;
                let order = match plan.order {
                    Order::Together => "together",
                    Order::RoundRobin => "rotate",
                    Order::D20 => "d20",
                };
                return Ok(Some((plan.message(&thought), order)));
            }
            Opening::Unusable { .. } => {
                setup::read("Forseti", text.trim_end(), answer)?;
                return Ok(None);
            }
        }
    }
}
