use super::*;
use crate::knowledge::{
    Operation,
    exchange::{Permission, request},
};
use gladsheim_core::Mode;

const MODES: [(Mode, &str, &str); 5] = [
    (
        Mode::Off,
        "off",
        "No new progress notes. Job receipts and existing notes remain.",
    ),
    (Mode::Manual, "manual", "Only you save checkpoints."),
    (
        Mode::Agent,
        "agent",
        "Reviewers may save a checkpoint from their job checkout.",
    ),
    (
        Mode::Automatic,
        "automatic",
        "Record status on pause, uncertainty, reveal, decision and stop.",
    ),
    (
        Mode::Hybrid,
        "hybrid",
        "Automatic status plus your notes and reviewer checkpoints.",
    ),
];

pub(super) fn open(home: &Path, view: &Value) -> Result<()> {
    let id = field(&view["id"]).to_string();
    loop {
        let v = request(home, Operation::Rights { id: id.clone() })?;
        let notes = call(home, Action::Notes { id: id.clone() })?;
        let mode = field(&notes["mode"]);
        let active = matches!(field(&view["phase"]), "open" | "blind");
        let manual = active && matches!(mode, "manual" | "hybrid");
        let mut items=vec![
          (format!("Checkpoints  ·  {mode}"),"Keep local progress separate from the external notebook. Existing notes stay here.".into()),
          ("Saved checkpoints".into(),"Read local progress. Reviewer notes stay private until reveal.".into()),
          ("Set note access".into(),format!("One seat and model profile in this room. Root  {}",field(&v["root"])))
        ];
        if manual {
            items.push((
                "Save checkpoint".into(),
                "Add a local note without contacting reviewers.".into(),
            ))
        }
        let offset = items.len();
        let pending: Vec<_> = v["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["status"] == "pending")
            .collect();
        for c in &pending {
            items.push((
                format!(
                    "Proposal from {}   {}",
                    field(&c["seat"]).to_uppercase(),
                    field(&c["note"])
                ),
                "Read the original and the proposed replacement before deciding.".into(),
            ));
        }
        let grants = v["grants"].as_array().context("missing rights")?;
        for g in grants {
            let right = match field(&g["permission"]) {
                "read" => "can read only",
                "propose" => "can propose",
                "append" => "can append after reveal",
                "write" => "can replace after reveal",
                _ => "disabled",
            };
            items.push((
                format!(
                    "{}   {}   {right}   {}",
                    field(&g["seat"]).to_uppercase(),
                    field(&g["profile"]),
                    field(&g["note"])
                ),
                format!(
                    "{} Select to change or remove access.  {}",
                    g["reason"].as_str().unwrap_or("Only this exact profile."),
                    field(&v["root"])
                ),
            ));
        }
        let Some(i) = setup::choose("Notebook access & checkpoints", items)? else {
            return Ok(());
        };
        match i {
            0 if active => {
                if let Some(n) = setup::choose(
                    "Save progress in this room",
                    MODES
                        .iter()
                        .map(|(_, m, h)| (m.to_string(), h.to_string()))
                        .collect(),
                )? {
                    call(
                        home,
                        Action::Checkpoints {
                            id: id.clone(),
                            mode: MODES[n].0,
                        },
                    )?;
                }
            }
            0 | 1 => {
                let text = notes["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|n| matches!(field(&n["kind"]), "status" | "manual" | "agent"))
                    .map(|n| format!("{}   {}\n{}", field(&n["kind"]), n["at"], field(&n["text"])))
                    .collect::<Vec<_>>()
                    .join("\n\n");
                setup::read(
                    "Local checkpoints",
                    mode,
                    if text.is_empty() {
                        "No checkpoints yet."
                    } else {
                        &text
                    },
                )?;
            }
            2 => edit(home, view, None)?,
            3 if manual => {
                retry_form(
                    "Save checkpoint",
                    "Only in this room",
                    &mut [("Progress", String::new())],
                    |s| {
                        call(
                            home,
                            Action::Checkpoint {
                                id: id.clone(),
                                text: s[0].clone(),
                            },
                        )
                    },
                )?;
            }
            _ if i < offset + pending.len() => {
                inspect(home, field(&pending[i - offset]["ticket"]))?
            }
            _ => edit(home, view, Some(&grants[i - offset - pending.len()]))?,
        }
    }
}

/// Only participants read a note. A one-off voice never does.
fn seats(view: &Value) -> Vec<&str> {
    view["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| field(&p["seat"]))
        .collect()
}
#[test]
fn one_off_voices_get_no_note_access() {
    let view = json!({"participants":[{"seat":"a"},{"seat":"b"}],
        "jobs":[{"seat":"a"},{"seat":"b"},{"seat":"forseti1","voice":{}}]});
    assert_eq!(seats(&view), ["a", "b"]);
}

fn edit(home: &Path, view: &Value, grant: Option<&Value>) -> Result<()> {
    let (seat, profile, note) = if let Some(g) = grant {
        (
            field(&g["seat"]).to_string(),
            field(&g["profile"]).to_string(),
            field(&g["note"]).to_string(),
        )
    } else {
        let jobs = view["jobs"].as_array().context("missing jobs")?;
        let seats = seats(view);
        let profile = |seat: &str| {
            address::client(jobs, seat)
                .map(|j| profile_spec(&j["native"]))
                .unwrap_or_default()
        };
        let Some(i) = setup::choose(
            "Choose a reviewer",
            seats
                .iter()
                .map(|s| (s.to_uppercase(), profile(s)))
                .collect(),
        )?
        else {
            return Ok(());
        };
        let Some(fields) = form(
            "Set note access",
            "Every eligible turn sends the full current note to the provider, even with read-only access.",
            &[
                ("Note under configured root", String::new()),
                ("Provider:model:effort", profile(seats[i])),
            ],
        )?
        else {
            return Ok(());
        };
        (seats[i].to_string(), fields[1].clone(), fields[0].clone())
    };
    let actions = [
        ("Remove access", Permission::None),
        ("Read only", Permission::Read),
        ("Propose replacements for my approval", Permission::Propose),
        (
            "Append without my approval after reveal",
            Permission::Append,
        ),
        (
            "Create or replace without my approval after reveal",
            Permission::Write,
        ),
    ];
    let Some(i) = setup::choose(
        "Allow this reviewer to",
        actions
            .iter()
            .map(|(label, _)| {
                (
                    label.to_string(),
                    format!("{}   {profile}   {note}", seat.to_uppercase()),
                )
            })
            .collect(),
    )?
    else {
        return Ok(());
    };
    request(
        home,
        Operation::Grant {
            id: field(&view["id"]).into(),
            seat,
            profile,
            note: note.into(),
            permission: actions[i].1,
        },
    )?;
    Ok(())
}

fn inspect(home: &Path, ticket: &str) -> Result<()> {
    let send = |approve, reject| {
        request(
            home,
            Operation::Inspect {
                ticket: ticket.into(),
                approve,
                reject,
            },
        )
    };
    let preview = send(None, false);
    let mut choices = vec![
        ("Keep pending".into(), "Return to the list.".into()),
        (
            "Reject proposal".into(),
            "Keep the original file unchanged.".into(),
        ),
    ];
    match &preview {
        Ok(v) => {
            let text = format!(
                "Target\n{}\n\nOriginal\n{}\n\nProposed replacement\n{}",
                field(&v["path"]),
                field(&v["before"]),
                field(&v["after"])
            );
            setup::read(
                "Review proposed note",
                "Compare both versions before saving",
                &text,
            )?;
            choices.push(("Save replacement".into(), field(&v["path"]).into()));
        }
        Err(e) => setup::read(
            "Proposal unavailable",
            "The original will stay unchanged",
            &e.to_string(),
        )?,
    }
    match setup::choose("What should happen to the note?", choices)? {
        Some(1) => {
            send(None, true)?;
        }
        Some(2) => {
            send(Some(field(&preview?["approve"]).into()), false)?;
        }
        _ => (),
    }
    Ok(())
}
