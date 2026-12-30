use super::*;

/// The text without its address, also while no message follows yet.
pub(super) fn message(text: &str) -> &str {
    let Some(rest) = text.trim_start().strip_prefix('@') else {
        return text;
    };
    rest.strip_prefix('"')
        .and_then(|name| name.split_once('"'))
        .or_else(|| rest.split_once(char::is_whitespace))
        .map_or("", |(_, message)| {
            message.trim_start_matches([':', ',']).trim()
        })
}

/// The client working for a seat now, otherwise the one that last answered for it.
/// A pass keeps it, a lost answer does not. The form proposes its profile, and the
/// seat answers to its name.
pub(super) fn client<'a>(jobs: &'a [Value], seat: &str) -> Option<&'a Value> {
    // As in the engine: only a started client takes an addition. Questions may wait behind it.
    if let Some(job) = jobs.iter().rev().find(|j| {
        j["seat"] == seat && j["state"] == "reserved" && j["native"]["state"] == "started"
    }) {
        return Some(job);
    }
    let last = jobs
        .iter()
        .rposition(|j| j["seat"] == seat && j["state"] == "done" && j["omission"] != "passed")?;
    previous_native(&jobs[..=last], seat)
}

/// Another client is being started for the seat. The room already shows its name, so
/// the one before it no longer answers to its own.
fn replaced(jobs: &[Value], seat: &str, last: &Value) -> bool {
    jobs.iter()
        .rev()
        .find(|j| j["seat"] == seat && j["native"]["provider"].is_string())
        .is_some_and(|j| {
            matches!(field(&j["state"]), "queued" | "reserved")
                && j["native"]["state"] != "started"
                && j["native"]["provider"] != last["native"]["provider"]
        })
}

/// A mention selects one speaker in a public conversation. Ambiguous names
/// must never fall back to broadcasting.
pub(super) fn resolve<'a>(
    view: &'a Value,
    text: &str,
) -> Result<(Option<(usize, &'a str)>, String)> {
    let Some(rest) = text.trim_start().strip_prefix('@') else {
        return Ok((None, text.into()));
    };
    let (to, question) = if let Some(name) = rest.strip_prefix('"') {
        name.split_once('"')
            .context("Close the quoted participant name")?
    } else {
        rest.split_once(char::is_whitespace)
            .context("Write a message after the mention")?
    };
    let to = to.trim_end_matches([':', ',']).to_lowercase();
    let question = question.trim_start_matches([':', ',']).trim();
    ensure!(
        !to.is_empty() && !question.is_empty() && !question.starts_with('@'),
        "Use one mention or @all and a message"
    );
    if to == "all" {
        return Ok((None, question.into()));
    }
    let people = view["participants"].as_array().context("missing roster")?;
    let jobs = view["jobs"].as_array().map_or(&[][..], Vec::as_slice);
    // As in the engine: a client's name counts only where nobody has it as their own.
    for by_client in [false, true] {
        let mut found = None;
        for (i, p) in people.iter().enumerate() {
            let seat = p["seat"].as_str().context("missing seat")?;
            let names = if by_client {
                let last = client(jobs, seat).filter(|j| !replaced(jobs, seat, j));
                [last.map_or("", |j| field(&j["native"]["provider"])), "", ""]
            } else {
                [seat, field(&p["label"]), field(&view["setup"][seat])]
            };
            if names.iter().any(|name| name.to_lowercase() == to) {
                ensure!(found.is_none(), "Ambiguous mention. Use the seat letter");
                found = Some((i, seat));
            }
        }
        if found.is_some() {
            return Ok((found, question.into()));
        }
    }
    bail!("Unknown participant. Check the name or use a seat letter")
}
/// Who gets a text, under which name, and what they get. Sending, saving and every
/// display read a recipient here. No seat means everyone.
#[derive(Debug, PartialEq)]
pub(super) struct Recipient {
    pub seat: Option<(usize, String)>,
    pub name: Option<String>,
    /// The participant's own name, also where a role stands in for it on screen.
    pub label: String,
    pub text: String,
}

/// With a chosen seat the text goes there as it is. Otherwise its address decides.
pub(super) fn recipient(view: &Value, text: &str, chosen: Option<&str>) -> Result<Recipient> {
    let (seat, text) = if let Some(chosen) = chosen {
        let chosen = chosen.to_lowercase();
        let people = view["participants"].as_array().context("missing roster")?;
        let i = people
            .iter()
            .position(|p| p["seat"] == chosen)
            .context("Nobody has that seat")?;
        (Some((i, chosen)), text.to_owned())
    } else {
        let (seat, text) = resolve(view, text)?;
        (seat.map(|(i, seat)| (i, seat.to_owned())), text)
    };
    let name = seat.as_ref().map(|(_, seat)| reading::name(view, seat));
    let label = seat
        .as_ref()
        .map_or("", |(i, _)| field(&view["participants"][*i]["label"]));
    Ok(Recipient {
        label: label.to_owned(),
        seat,
        name,
        text,
    })
}

/// The recipient as the owner reads it before sending. None means everyone.
pub(super) fn shown(view: &Value, text: &str, chosen: Option<&str>) -> Option<String> {
    // A complete name counts before the message follows. Sending still needs one.
    let named = format!("{} …", text.trim_end());
    let text = if message(text).is_empty() {
        &named
    } else {
        text
    };
    recipient(view, text, chosen).map_or(Some("an unclear recipient".into()), |to| to.name)
}

#[test]
fn a_working_client_gives_its_seat_the_name() {
    let turn = |seat: &str, provider: &str, state: &str, native: &str| json!({"seat":seat,"state":state,"native":{"provider":provider,"state":native}});
    let mut v = json!({"participants":[{"seat":"a","label":"A"},{"seat":"b","label":"B"}],"jobs":[
        turn("a", "claude", "done", "done"), turn("b", "codex", "done", "done"),
        turn("a", "codex", "reserved", "started"), turn("b", "claude", "reserved", "started")]});
    let to = recipient(&v, "@Claude check", None).unwrap();
    assert_eq!(to.seat, Some((1, "b".into())));
    assert_eq!(to.name.as_deref(), Some("Claude (B)"));
    // Two seats show the name. Neither is a guess.
    v["jobs"].as_array_mut().unwrap().remove(2);
    assert!(recipient(&v, "@Claude check", None).is_err());
    assert_eq!(
        shown(&v, "@Claude check", None).as_deref(),
        Some("an unclear recipient")
    );
    assert_eq!(shown(&v, "@all check", None), None);
    assert_eq!(shown(&v, "", None), None);
    assert_eq!(shown(&v, "@B ", None).as_deref(), Some("Claude (B)"));
    assert!(recipient(&v, "@B ", None).is_err());
}
#[test]
fn every_started_turn_of_a_seat_counts() {
    let turn = |seat: &str, provider: &str, native: &str| json!({"seat":seat,"state":"reserved","native":{"provider":provider,"state":native}});
    let mut v = json!({"participants":[{"seat":"a","label":"A"},{"seat":"b","label":"B"}],
        "jobs":[turn("a", "codex", "started"), turn("b", "codex", "started")]});
    // A question waiting for A does not hide the client at work there.
    v["jobs"]
        .as_array_mut()
        .unwrap()
        .push(json!({"seat":"a","state":"ready"}));
    assert!(recipient(&v, "@Codex check", None).is_err());
    // A client that is only being started takes no addition yet.
    v["jobs"] = json!([turn("a", "codex", "claimed"), turn("b", "codex", "started")]);
    let to = recipient(&v, "@Codex check", None).unwrap();
    assert_eq!(to.seat, Some((1, "b".into())));
}
#[test]
fn a_new_name_changes_the_recipient_behind_a_role() {
    let v = json!({"participants":[{"seat":"a","label":"Ada"},{"seat":"b","label":"Bo"}],
        "setup":{"a":"QA","b":"Writer"}});
    let mut now = v.clone();
    now["participants"][0]["label"] = json!("Eve");
    for (text, chosen) in [("@A check", None), ("check", Some("a"))] {
        let seen = recipient(&v, text, chosen).unwrap();
        assert_eq!(recipient(&v, text, chosen).unwrap(), seen);
        assert_ne!(recipient(&now, text, chosen).unwrap(), seen);
    }
}
#[test]
fn unique_only() {
    let v = json!({"participants":[{"seat":"a","label":"Ada"},{"seat":"b","label":"Jean Luc"}],"setup":{"a":"QA","b":"QA"}});
    for (s, n) in [
        ("@ada check", "a"),
        ("@B: check", "b"),
        ("@\"Jean Luc\" check", "b"),
    ] {
        assert_eq!(resolve(&v, s).unwrap().0.unwrap().1, n);
    }
    assert!(resolve(&v, "@all check").unwrap().0.is_none());
    let v = json!({"participants":[{"seat":"a","label":"A"},{"seat":"b","label":"B"}],
        "jobs":[{"seat":"a","state":"done","native":{"state":"done","provider":"claude"}},
            {"seat":"b","state":"done","native":{"state":"done","provider":"codex"}}]});
    assert_eq!(resolve(&v, "@Codex: check").unwrap().0, Some((1, "b")));
    let mut same = v.clone();
    same["jobs"][0]["native"]["provider"] = json!("codex");
    assert!(resolve(&same, "@codex check").is_err());
    same["participants"][0]["label"] = json!("Codex");
    assert_eq!(resolve(&same, "@codex check").unwrap().0, Some((0, "a")));
    // A client that ended without an answer gives no name. A pass keeps it.
    let mut lost = v.clone();
    lost["jobs"][1]["omission"] = json!("missing");
    assert!(resolve(&lost, "@codex check").is_err());
    let mut passed = v.clone();
    let turn = json!({"seat":"b","state":"done","omission":"passed"});
    passed["jobs"].as_array_mut().unwrap().push(turn);
    assert_eq!(resolve(&passed, "@codex check").unwrap().0, Some((1, "b")));
}
#[test]
fn message_drops_any_address() {
    for (text, rest) in [
        ("plain @B text", "plain @B text"),
        ("@", ""),
        ("@B", ""),
        ("@B ", ""),
        ("@ghost: check", "check"),
        ("@\"Jean Luc\", check", "check"),
        ("@\"Jean check", "check"),
    ] {
        assert_eq!(message(text), rest, "{text}");
    }
}
#[test]
fn bad_addresses_reach_nobody() {
    let v = json!({"participants":[{"seat":"a","label":"Ada"},{"seat":"b","label":"Jean Luc"}],"setup":{"a":"QA","b":"QA"}});
    for bad in ["@QA now", "@ghost now", "@a @b now", "@a"] {
        assert!(resolve(&v, bad).is_err())
    }
}

#[test]
fn a_client_being_started_takes_the_name_from_the_one_before() {
    let mut view = serde_json::json!({
        "participants":[{"seat":"a"},{"seat":"b"}],
        "jobs":[
            {"seat":"a","state":"done","native":{"provider":"claude","state":"done"}},
            {"seat":"a","state":"reserved","native":{"provider":"codex","state":"claimed"}}
        ]
    });
    assert!(resolve(&view, "@Claude hello").is_err());
    view["jobs"][1]["state"] = "queued".into();
    view["jobs"][1]["native"]["state"] = "queued".into();
    assert!(resolve(&view, "@Claude hello").is_err());
    view["jobs"][1]["native"]["provider"] = "claude".into();
    assert_eq!(resolve(&view, "@Claude hello").unwrap().0, Some((0, "a")));
}
