//! All clients submit one immutable message, with an optional native launch.
use super::*;
use gladsheim_core::send::Submission;

pub fn submit(
    home: &Path,
    db: &mut rusqlite::Connection,
    submission: Submission,
    enabled: bool,
    session: Option<&str>,
) -> Result<Value> {
    let profiles = submission.profiles.clone();
    let second = match submission.token.strip_prefix("second-") {
        Some(code) => db
            .prepare("SELECT 1 FROM approvals WHERE code=? AND scope='second' AND state='used'")?
            .exists([code])?,
        None => false,
    };
    let opening = second
        && matches!(
            submission.message,
            Action::Chat { .. } | Action::ProjectChat { .. }
        );
    if matches!(
        submission.message,
        Action::New { test: Some(_), .. } | Action::ProjectChat { test: Some(_), .. }
    ) {
        ensure!(
            opening || !profiles.is_empty(),
            "A project test needs native clients. Supply one --profile per seat."
        );
    }
    let resume = submission.resume.clone();
    ensure!(enabled || profiles.is_empty(), "native execution disabled");
    let mut approved = None;
    let (mut view, fresh) = if second && matches!(submission.message, Action::Challenge { .. }) {
        approved = Some(second::verify(home, db, &submission)?);
        submission.accept(db)?
    } else {
        submission.accept_with_preflight(db, |requested| {
            clients::required_all(requested.iter().map(String::as_str))
        })?
    };
    if opening && view["jobs"][0]["state"] != "done" {
        // Each event commits with its change. Resume only missing steps, even
        // if the owner has since released the seat or changed the limit.
        let id = view["id"].as_str().context("missing room")?.to_owned();
        if !db
            .prepare("SELECT 1 FROM events WHERE review=? AND kind LIKE 'exchanges %'")?
            .exists([&id])?
        {
            view = apply(
                db,
                Action::Exchanges {
                    id: id.clone(),
                    count: 0,
                },
            )?;
        }
        if !db
            .prepare("SELECT 1 FROM events WHERE review=? AND kind='seat a'")?
            .exists([&id])?
        {
            view = apply(
                db,
                Action::Seat {
                    id,
                    seat: "a".into(),
                    release: false,
                    session: session.map(str::to_owned),
                },
            )?;
        }
    }
    if !fresh {
        view["notice"] =
            json!("Already received. Check the existing turns before starting anything.");
    } else {
        start(home, db, &mut view, &profiles, resume, approved.as_ref());
    }
    Ok(view)
}

/// Start the clients of a message that was accepted just now. A failure
/// becomes a notice on the view; the saved turns stay.
pub fn start(
    home: &Path,
    db: &mut rusqlite::Connection,
    view: &mut Value,
    profiles: &[String],
    resume: Option<String>,
    approved: Option<&std::collections::BTreeMap<String, String>>,
) {
    if !profiles.is_empty() {
        let start = || -> Result<()> {
            let jobs = view["jobs"].as_array().context("missing turns")?;
            let last = jobs.last().context("missing turn")?;
            let job = |v: &Value| v["job"].as_str().map(String::from).context("missing job");
            // A seat held by a running session answers through `gladsheim turn`.
            let seated = |j: &Value| {
                view["participants"].as_array().is_some_and(|all| {
                    all.iter()
                        .any(|p| p["seat"] == j["seat"] && p["session"] == true)
                })
            };
            match profiles {
                [_] if seated(last) => (),
                [only] => {
                    native::launch_one(
                        home,
                        db,
                        run_request(&job(last)?, only, resume)?,
                        approved,
                        None,
                    )?;
                }
                batch if view["phase"] == "blind" => {
                    for (j, p) in jobs.iter().zip(batch).filter(|(j, _)| !seated(j)) {
                        native::launch(home, db, run_request(&job(j)?, p, None)?)?;
                    }
                }
                _ => {
                    let start = jobs
                        .len()
                        .checked_sub(profiles.len())
                        .context("incomplete round")?;
                    let round = &jobs[start..];
                    // Later turns keep their approved profiles until the previous answer.
                    for j in round.iter().filter(|j| j["state"] == "ready" && !seated(j)) {
                        let i = gladsheim_core::participants::SEATS
                            .iter()
                            .position(|s| j["seat"] == *s)
                            .context("unknown participant")?;
                        let profile = profiles.get(i).context("profile missing")?;
                        native::launch(home, db, run_request(&job(j)?, profile, None)?)?;
                    }
                }
            }
            Ok(())
        };
        if let Err(e) = start() {
            if view["project_test"]["running"] == true {
                let id = view["id"].as_str().unwrap_or_default().to_owned();
                if !db
                    .prepare("SELECT 1 FROM jobs WHERE review=? AND state='queued'")
                    .and_then(|mut q| q.exists([&id]))
                    .unwrap_or(true)
                {
                    let _ = gladsheim_core::delivery::abandon_test(db, &id);
                    if let Ok(updated) = apply(db, Action::Show { id }) {
                        *view = updated;
                    }
                }
            }
            view["notice"] = json!(format!("Saved. Check turns before retrying. {e:#}"));
        }
    }
}

/// Continue from a decision: the core previews, approves or cancels; only the
/// delivery that opened the room starts its clients, and only with profiles.
pub fn follow_up(
    home: &Path,
    db: &mut rusqlite::Connection,
    cmd: Action,
    enabled: bool,
) -> Result<Value> {
    let profiles = match &cmd {
        Action::Continue { profiles, .. } => profiles.clone(),
        _ => vec![],
    };
    let received = match &cmd {
        Action::Continue {
            approve: Some(code),
            ..
        } => db
            .prepare("SELECT 1 FROM sent_messages WHERE token=?")?
            .exists([format!("successor:{code}")])?,
        _ => false,
    };
    // A repeated approval only shows the room it opened. It needs no client.
    if !received {
        ensure!(enabled || profiles.is_empty(), "native execution disabled");
        clients::required_all(profiles.iter().map(String::as_str))?;
    }
    let mut answer = gladsheim_core::successor::command(db, cmd)?;
    if answer["fresh"] == true {
        start(home, db, &mut answer["room"], &profiles, None, None);
    }
    Ok(answer)
}
