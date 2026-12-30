use super::*;
use gladsheim_core::{recheck::Request, send::Submission};

pub(super) fn start(
    home: &Path,
    view: &Value,
    p: &Value,
    native: bool,
) -> Result<Option<(String, String)>> {
    let jobs = view["jobs"].as_array().context("missing jobs")?;
    let prior = jobs.iter().find(|j| j["job"] == p["check_job"]);
    let mut seat = prior.map_or("a", |j| field(&j["seat"]));
    let mut independent = false;
    if p["finding"] == true
        || p["missing_source"].is_string()
        || prior.is_some_and(|j| j["voice"].is_object())
    {
        let seats = view["participants"]
            .as_array()
            .context("missing participants")?;
        let mut options = seats
            .iter()
            .map(|person| {
                (
                    name(view, field(&person["seat"])),
                    "Ask this seat for one assessment.".into(),
                )
            })
            .collect::<Vec<_>>();
        if native {
            options.push((
                "Independent fresh client".into(),
                "One turn without a seat.".into(),
            ));
        }
        let Some(index) = setup::choose("Who should check this point?", options)? else {
            return Ok(None);
        };
        independent = index == seats.len();
        seat = seats
            .get(index)
            .map_or("a", |person| field(&person["seat"]));
    }
    let reviewer = if independent {
        "Independent fresh client".to_owned()
    } else {
        name(view, seat)
    };
    let number = p["number"].as_u64().context("missing point")? as usize;
    let id = field(&view["id"]).to_owned();
    let mut fields = vec![
        ("Question", field(&p["question"]).to_owned()),
        ("Criterion", field(&p["criterion"]).to_owned()),
        (
            "Additional text shared in this room",
            field(&p["supplement"]).to_owned(),
        ),
    ];
    let git = view["purpose"] == "review";
    if git {
        fields.push(("Revision   ·   empty keeps current scope", String::new()));
        fields.push((
            "Repository for a changed revision",
            env::current_dir()?.display().to_string(),
        ));
    }
    if native {
        let config = crate::presets::Config::load(home)?;
        let profile = previous_native(jobs, seat)
            .map(|j| profile_spec(&j["native"]))
            .unwrap_or_else(|| config.profile(seat, String::new()));
        fields.push(("Profile for this check", profile));
    }
    loop {
        let Some(v) = form(
            &format!("Update P{number}   ·   {reviewer}"),
            "Only this claim will reopen. Tab changes fields. Review the changes before sending.",
            &fields,
        )?
        else {
            return Ok(None);
        };
        for ((_, value), input) in fields.iter_mut().zip(&v) {
            value.clone_from(input);
        }
        let git = git && !v[3].trim().is_empty();
        let mut req = Request {
            id: id.clone(),
            number,
            seat: (!independent).then(|| seat.to_owned()),
            independent,
            client: native.then(|| v.last().unwrap().clone()),
            question: Some(v[0].clone()),
            criterion: Some(v[1].clone()),
            material: Some(v[2].clone()),
            repo: if git {
                Some(Path::new(&v[4]).canonicalize()?)
            } else {
                None
            },
            revision: git.then(|| v[3].clone()),
            again: false,
            approve: None,
        };
        let preview = call(home, Action::Recheck(Box::new(req.clone())))?;
        let Some(hash) = preview["approve"].as_str() else {
            return Ok(Some((id, "No change to the claim. No turn spent.".into())));
        };
        let profiles: Vec<_> = req.client.iter().cloned().collect();
        let profile = profiles.first().map_or_else(
            || "Manual turn".into(),
            |spec| format!("Fresh client · {spec}"),
        );
        let mut body = format!(
            "P{number}   {} → open   ·   {}   ·   {profile}\nOther points keep their verdicts. The room keeps its original revision.\nThe question and answer are visible in this room.\n\nClaim\n{}\n\n",
            field(&p["status"]),
            reviewer,
            field(&preview["excerpt"])
        );
        if let Some(other) = preview.get("against").filter(|p| p.is_object()) {
            body += &format!("Opposing statement\n{}\n\n", field(&other["excerpt"]));
        }
        for key in ["question", "criterion", "material", "commit"] {
            let before = &preview["previous"][key];
            let after = &preview["proposed"][key];
            if before != after {
                body += &format!(
                    "Changed {key}\nBefore   {}\nAfter    {}\n\n",
                    field(before),
                    field(after)
                );
            } else if after.is_string() && !field(after).is_empty() {
                body += &format!("{key}   {}\n", field(after));
            }
        }
        if preview["proposed"]["commit"].is_null() {
            body += "No Git checkout included.\n";
        }
        if !setup::confirm_check(
            format!(
                "P{number} only   ·   1 turn   ·   {} remaining before this check",
                preview["remaining"]
            ),
            format!("{}\n{body}", field(&preview["secret_notice"])),
        )? {
            continue;
        }
        if let Some(n) = preview["repeat_turn"].as_u64() {
            if !setup::confirm_check(
                "Send again?".into(),
                format!("Nothing changed since turn {n}."),
            )? {
                continue;
            }
            req.again = true;
        }
        req.approve = Some(hash.into());
        let reply = call(
            home,
            Action::Send(Box::new(Submission {
                message: Action::Recheck(Box::new(req)),
                profiles,
                token: uuid::Uuid::new_v4().to_string(),
                resume: None,
                mattermost: None,
                label: Default::default(),
            })),
        )?;
        return Ok(Some((id, field(&reply["notice"]).to_owned())));
    }
}
