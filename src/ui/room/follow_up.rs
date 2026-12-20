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
        "budget": 20, "seconds": 86400, "profiles": profiles,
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
            match previous_native(jobs, seat) {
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

pub(super) fn open(
    home: &Path,
    view: &Value,
    native_enabled: bool,
) -> Result<Option<(String, String)>> {
    let Some(v) = form(
        "Continue from decision",
        "A new linked room opens after a preview. The decision is taken along; you do not retype it.",
        &[(
            "What changed? Your question for the new room",
            String::new(),
        )],
    )?
    else {
        return Ok(None);
    };
    let question = v[0].trim();
    let profiles = profiles(home, view, native_enabled)?;
    // The first preview only tells what this decision recorded.
    let offer = call(home, request(view, question, json!({}), &profiles)?)?["available"].take();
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
    let cancel = |home: &Path| {
        let _ = call(
            home,
            serde_json::from_value(json!({"Continue":{"id":view["id"],"cancel":true}}))?,
        );
        Ok(None)
    };
    let mut cursor = items.len();
    loop {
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
            None => return cancel(home),
            Some(0) => (),
            Some(i) if i <= items.len() => {
                items[i - 1].3 = !items[i - 1].3;
                cursor = i - 1;
            }
            Some(_) => break,
        }
    }
    let mut take = json!({"points":[],"sources":[]});
    for (key, _, value, on) in items.iter().filter(|item| item.3) {
        match *key {
            "points" | "sources" => take[*key].as_array_mut().unwrap().push(value.clone()),
            _ => take[*key] = json!(on),
        }
    }
    let preview = call(home, request(view, question, take.clone(), &profiles)?)?;
    if !setup::follow_up(field(&preview["text"]))? {
        return cancel(home);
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
