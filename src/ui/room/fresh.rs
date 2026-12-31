//! A one-off participant never takes over a seat. The room editor shows
//! recipients, input scope and cost, then sends one bound request.
use super::*;
use gladsheim_core::{
    MaterialChoice,
    forseti::choices,
    send::Submission,
    voice::{Request, Task},
};

#[derive(Clone)]
pub(super) enum Ask {
    Moderate,
    Check(usize, Option<usize>, MaterialChoice, Option<(usize, usize)>),
    Step,
    Answer(String),
}

pub(super) fn write(
    home: &Path,
    view: &Value,
    ask: Ask,
    drafts: &mut Drafts,
) -> Result<Option<(String, String)>> {
    let jobs = view["jobs"].as_array().context("missing turns")?;
    let latest = jobs.last().context("waiting for a first reply")?;
    let id = field(&view["id"]).to_owned();
    let mut seat = "a";
    let (title, label, hint) = match &ask {
        Ask::Check(index, part, material, other) => {
            let from = &jobs[*index];
            if from["seat"] == "a" && view["participants"].as_array().is_some_and(|p| p.len() > 1) {
                seat = "b";
            }
            let source = match material {
                MaterialChoice::Original => {
                    format!("Git {}", browse::short(field(&view["revision"]), 12))
                }
                MaterialChoice::Argument => "no files".into(),
            };
            let scope = part
                .map(|n| format!("paragraph {n}"))
                .unwrap_or_else(|| "whole answer".into());
            let scope = other.map_or_else(
                || scope.clone(),
                |(i, n)| format!("{scope} vs {}.{n}", i + 1),
            );
            (
                "Independent check",
                "Question for the new reviewer",
                format!(
                    "Answer {} · {scope} · {source} · no history or session · one turn",
                    index + 1
                ),
            )
        }
        Ask::Moderate => (
            "Forseti · independent moderator",
            "Focus · optional",
            "Published discussion. One fresh client, one turn, no seat or vote.".into(),
        ),
        Ask::Step => (
            "Decide step by step · independent moderator",
            "Question · optional",
            "Shared discussion and selected sources. One question at a time.".into(),
        ),
        Ask::Answer(hint) => (
            "Decision step · independent moderator",
            "Your answer",
            hint.clone(),
        ),
    };
    let checking = matches!(ask, Ask::Check(..));
    let profile = jobs
        .iter()
        .rev()
        .find(|j| {
            j["voice"].is_object()
                && (j["voice"]["kind"] == "check") == checking
                && j["answer"].is_string()
        })
        .and_then(|j| j["voice"]["profile"].as_str())
        .map(str::to_owned)
        .or_else(|| address::client(jobs, seat).map(|j| profile_spec(&j["native"])));
    let profile = match profile {
        Some(p) => p,
        None => crate::presets::Config::load(home)?
            .profile(seat, profile_spec(&call(home, Action::LastProfiles)?[seat])),
    };
    let bridge = view["mattermost"].as_str();
    let submit = if bridge.is_some() {
        "Enter send · shared with Mattermost   Tab profile"
    } else {
        "Enter send   Tab profile"
    };
    let mut fields = vec![(label, String::new()), ("Profile · fresh client", profile)];
    if !checking && view["purpose"] == "review" {
        fields.push((
            "Read Git checkout and history for this turn? Type yes to allow",
            String::new(),
        ));
    }
    let about = match ask {
        Ask::Answer(_) => field(&latest["job"]).to_owned(),
        _ => hint.clone(),
    };
    let key = (id.clone(), title, about);
    let (req, profile) = loop {
        if let Some((after, saved)) = drafts.fresh.get(&key) {
            for (i, ((_, field), value)) in fields.iter_mut().zip(saved).enumerate() {
                if i == 0 || after == &latest["job"] {
                    field.clone_from(value);
                }
            }
        }
        let mut keep = false;
        let Some(input) = edit_fields(title, &hint, &fields, Submit::Fresh(submit, &mut keep))?
        else {
            drafts.fresh.remove(&key);
            return Ok(None);
        };
        drafts
            .fresh
            .insert(key.clone(), (latest["job"].clone(), input.clone()));
        if keep {
            return Ok(None);
        }
        let question = input[0].trim().to_owned();
        let profile = input[1].clone();
        let focus = (!question.is_empty()).then_some(question.clone());
        let task = match ask.clone() {
            Ask::Check(index, paragraph, material, other) => Task::Check {
                against: other.map(|(i, n)| format!("{}:{n}", field(&jobs[i]["job"]))),
                source: field(&jobs[index]["job"]).into(),
                paragraph,
                material,
                question,
                role: None,
            },
            Ask::Moderate => Task::Moderation { focus },
            Ask::Step => Task::Step { focus },
            Ask::Answer(_) => {
                if let choices::Move::Stop(summary) = choices::reply(view, &question)? {
                    crate::decide::stop(home, view)?;
                    drafts.fresh.remove(&key);
                    return Ok(Some((id, choices::stopped(&summary))));
                }
                Task::Answer { answer: question }
            }
        };
        let mut req = Request {
            id: id.clone(),
            task,
            profile: Some(profile.clone()),
            template: None,
            again: false,
            checkout: input
                .get(2)
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("yes")),
            preview: true,
            guard: None,
        };
        let shown = call(home, Action::Voice(Box::new(req.clone())))?;
        let proof = &shown["voice"];
        ensure!(
            proof["after"] == latest["job"],
            "The room changed. Review the latest replies first. Nothing sent."
        );
        if let Some(n) = proof["repeat_turn"].as_u64() {
            if !setup::confirm_check(
                "Send again?".into(),
                format!(
                    "{}\nNothing changed since turn {n}.",
                    field(&proof["secret_notice"])
                ),
            )? {
                continue;
            }
            req.again = true;
        } else if !req.checkout
            && proof["secrets"]["count"].as_u64().unwrap_or(0) > 0
            && !setup::confirm_check(
                "Send the original text?".into(),
                field(&proof["secret_notice"]).into(),
            )?
        {
            continue;
        }
        if req.checkout
            && !setup::confirm_check(
                "Send to Forseti?".into(),
                format!(
                    "{}\nRead-only Git checkout and history at {}",
                    field(&proof["secret_notice"]),
                    field(&proof["revision"])
                ),
            )?
        {
            continue;
        }
        req.guard = Some(proof["guard"].as_str().context("missing preview")?.into());
        req.preview = false;
        break (req, profile);
    };
    let mut send = Submission {
        mattermost: bridge.map(str::to_owned),
        message: Action::Voice(Box::new(req)),
        profiles: vec![profile],
        resume: None,
        token: String::new(),
        label: Default::default(),
    };
    let hash = send.fingerprint()?;
    send.token = drafts
        .retries
        .entry(hash.clone())
        .or_insert_with(|| uuid::Uuid::new_v4().to_string())
        .clone();
    let view = call(home, Action::Send(Box::new(send)))?;
    drafts.retries.remove(&hash);
    drafts.fresh.remove(&key);
    Ok(Some((id, field(&view["notice"]).to_owned())))
}
