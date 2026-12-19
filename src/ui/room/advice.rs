//! Optional advice while the owner is composing. Only the names of built-in
//! roles may be proposed. No profile, source or decision comes from an answer.
use super::*;
use gladsheim_core::{
    guide::{advice_request, proposed_roles as proposal},
    send::Submission,
};
use std::time::Duration;

pub(super) fn ask(
    editor: &mut setup::Editor<'_>,
    question: &str,
    profile: &str,
    count: usize,
) -> Result<()> {
    let Some(input) = edit_fields(
        "Forseti   ·   Which outcome are you aiming for?",
        "Shares your draft question and goal only. No project, notes or room history.",
        &[
            ("Goal for the discussion", String::new()),
            ("Profile for Forseti", profile.into()),
        ],
        Submit::Message("Enter ask once   Tab change model", None),
    )?
    else {
        return Ok(());
    };
    let builtins = crate::presets::Config::parse("")?;
    let submission = Submission {
        message: advice_request(
            question,
            &input[0],
            count,
            &builtins.roles,
            compose::work_root()?,
        )?,
        profiles: vec![input[1].clone()],
        resume: None,
        mattermost: None,
        token: uuid::Uuid::new_v4().to_string(),
    };
    let mut view = call(editor.home, Action::Send(Box::new(submission)))?;
    let id = view["id"]
        .as_str()
        .context("missing advice thread")?
        .to_owned();
    setup::activity(&input[1])?;
    let answer = loop {
        let job = &view["jobs"][0];
        if let Some(text) = job["answer"].as_str() {
            break text;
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
                    return Ok(());
                }
                Event::Resize(..) => setup::activity(&input[1])?,
                _ => (),
            }
        }
        view = call(editor.home, Action::Show { id: id.clone() })?;
    };
    let Some(roles) = proposal(answer, &builtins.roles, count) else {
        return setup::read(
            "Forseti",
            "No exact role match. Use F4 to choose roles yourself.",
            answer,
        );
    };
    let mut next = editor.plan.clone();
    for (slot, role) in next.roles_mut().into_iter().zip(&roles) {
        *slot = Some(role.clone());
    }
    let mut text = format!("Current   {}\n\n", setup::summary(&editor.plan, count));
    for (seat, r) in gladsheim_core::participants::SEATS.into_iter().zip(&roles) {
        text += &format!("{}   {}   {}\n", seat.to_uppercase(), r.name, r.brief);
    }
    text += &format!("\nAdvice from {}\n{answer}", input[1]);
    if setup::suggest(
        "Only roles change. F4 edits individual roles in your draft.".into(),
        text,
    )? {
        editor.plan = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accept_only_a_single_exact_assignment() -> Result<()> {
        let roles = crate::presets::Config::parse("")?.roles;
        assert!(proposal("ROLES: Architect | Skeptic", &roles, 2).is_some());
        for v in [
            "ROLES: Architect",
            "ROLES: Architect | LocalRole",
            "ROLES: Architect | Skeptic\nROLES: Architect | Operations",
            "PROPOSAL: ship",
        ] {
            assert!(proposal(v, &roles, 2).is_none());
        }
        Ok(())
    }
}
