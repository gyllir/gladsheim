//! Continue from a decision without retyping it. The engine builds the
//! preview and opens the room; this module only asks, shows and confirms.
use super::*;

fn request(view: &Value, question: &str, take: Value, profiles: &[String]) -> Result<Action> {
    let members: Vec<&str> = view["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| field(&p["label"]))
        .collect();
    Ok(serde_json::from_value(json!({"Continue":{
        "id": view["id"], "question": question, "take": take, "members": members,
        "budget": 20, "seconds": 86400, "profiles": profiles, "root": compose::work_root()?,
    }}))?)
}

/// The profiles this room last answered with, else the configured defaults.
/// None of them start before the preview is approved.
fn profiles(home: &Path, view: &Value, native_enabled: bool) -> Result<Vec<String>> {
    if !native_enabled {
        return Ok(vec![]);
    }
    let jobs = view["jobs"].as_array().context("missing turns")?;
    let config = crate::presets::Config::load(home)?;
    let defaults = call(home, Action::LastProfiles)?;
    let found: Vec<String> = view["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let seat = field(&p["seat"]);
            match address::client(jobs, seat) {
                Some(last) => profile_spec(&last["native"]),
                None => config.profile(seat, profile_spec(&defaults[seat])),
            }
        })
        .collect();
    Ok(if found.iter().any(String::is_empty) {
        vec![]
    } else {
        found
    })
}

fn refused(hint: &str, e: &anyhow::Error) -> Result<()> {
    setup::read("Continue from decision", hint, &format!("{e:#}"))
}

pub(super) fn open(
    home: &Path,
    view: &Value,
    native_enabled: bool,
) -> Result<Option<(String, String)>> {
    let profiles = profiles(home, view, native_enabled)?;
    let mut typed = String::new();
    let offer = loop {
        let Some(v) = form(
            "Continue from decision",
            "A new linked room opens after a preview. The decision is taken along; you do not retype it.",
            &[("What changed? Your question for the new room", typed)],
        )?
        else {
            return Ok(None);
        };
        typed = v[0].trim().to_owned();
        // The first preview only tells what this decision recorded.
        match request(view, &typed, json!({}), &profiles).and_then(|action| call(home, action)) {
            Ok(mut preview) => break preview["available"].take(),
            Err(e) => refused("No preview. Your question stays.", &e)?,
        }
    };
    let question = typed.as_str();
    let mut items: Vec<(&str, String, Value, bool)> = Vec::new();
    for (key, label) in [
        ("evidence", "Reason or evidence"),
        ("objection", "Remaining objection"),
        ("follow_up", "Follow-up"),
        (
            "revision",
            "Reviewed commit and named evidence (reference only)",
        ),
    ] {
        if offer[key] == true {
            items.push((key, label.into(), json!(true), true));
        }
    }
    for point in offer["points"].as_array().into_iter().flatten() {
        items.push((
            "points",
            format!("Point P{point} with your finding"),
            point.clone(),
            false,
        ));
    }
    for source in offer["sources"].as_array().into_iter().flatten() {
        items.push((
            "sources",
            format!("Shared source {}", field(source)),
            source.clone(),
            false,
        ));
    }
    // Needs neither a client nor the working folder.
    let cancel = || {
        let action =
            json!({"Continue":{"id":view["id"],"cancel":true,"budget":20,"seconds":86400}});
        call(home, serde_json::from_value(action)?)?;
        Ok(None)
    };
    let mut cursor = items.len();
    let (take, preview) = loop {
        let mut rows = vec![("[x] Decision".to_owned(), "always taken along".to_owned())];
        for (_, label, _, on) in &items {
            rows.push((
                format!("[{}] {label}", if *on { 'x' } else { ' ' }),
                "Enter to switch".into(),
            ));
        }
        rows.push(("Show preview".into(), "nothing starts yet".into()));
        match setup::choose_at(
            "Continue from decision · what to take along",
            rows,
            cursor + 1,
        )? {
            None => return cancel(),
            Some(0) => continue,
            Some(i) if i <= items.len() => {
                items[i - 1].3 = !items[i - 1].3;
                cursor = i - 1;
                continue;
            }
            Some(_) => cursor = items.len(),
        }
        let mut take = json!({"points":[],"sources":[]});
        for (key, _, value, on) in items.iter().filter(|item| item.3) {
            match *key {
                "points" | "sources" => take[*key].as_array_mut().unwrap().push(value.clone()),
                _ => take[*key] = json!(on),
            }
        }
        match request(view, question, take.clone(), &profiles).and_then(|action| call(home, action))
        {
            Ok(preview) => break (take, preview),
            Err(e) => refused("No preview. Your question and selection stay.", &e)?,
        }
    };
    if !setup::follow_up(field(&preview["text"]), !profiles.is_empty())? {
        return cancel();
    }
    let mut approve = serde_json::to_value(request(view, question, take, &profiles)?)?;
    approve["Continue"]["approve"] = preview["code"].clone();
    let opened = call(home, serde_json::from_value(approve)?)?;
    let room = &opened["room"];
    let mut message = field(&opened["text"]).to_owned();
    if let Some(notice) = room["notice"].as_str() {
        message = format!("{message} {notice}");
    }
    Ok(Some((field(&room["id"]).to_owned(), message)))
}

/// Jump to the decision this room continues from, or to a room that continues it.
pub(super) fn linked(home: &Path, view: &Value) -> Result<Option<(String, String)>> {
    let found = call(
        home,
        Action::Linked {
            id: field(&view["id"]).to_owned(),
            scope: None,
        },
    )?;
    let mut rooms = Vec::new();
    if found["origin"].is_object() {
        rooms.push(("Decision this room continues from", &found["origin"]));
    }
    for room in found["successors"].as_array().into_iter().flatten() {
        rooms.push(("Follow-up room", room));
    }
    if rooms.is_empty() {
        return Ok(Some((
            field(&view["id"]).to_owned(),
            "No linked rooms yet.".into(),
        )));
    }
    let rows = rooms
        .iter()
        .map(|(kind, room)| {
            (
                field(&room["question"])
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
                format!("{kind} · {}", field(&room["phase"])),
            )
        })
        .collect();
    Ok(setup::choose("Linked rooms", rows)?.map(|i| {
        (
            field(&rooms[i].1["id"]).to_owned(),
            format!("{}.", rooms[i].0),
        )
    }))
}
