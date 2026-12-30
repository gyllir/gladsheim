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
    for client in [false, true] {
        let mut found = None;
        for (i, p) in people.iter().enumerate() {
            let seat = p["seat"].as_str().context("missing seat")?;
            let names = if client {
                let last = jobs
                    .iter()
                    .rev()
                    .find(|j| j["seat"] == seat && j["native"]["state"] == "done");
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
