use super::*;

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
    let mut found = None;
    for (i, p) in view["participants"]
        .as_array()
        .context("missing roster")?
        .iter()
        .enumerate()
    {
        let seat = p["seat"].as_str().context("missing seat")?;
        if [seat, field(&p["label"]), field(&view["setup"][seat])]
            .iter()
            .any(|name| name.to_lowercase() == to)
        {
            ensure!(found.is_none(), "Ambiguous mention. Use the seat letter");
            found = Some((i, seat));
        }
    }
    ensure!(
        found.is_some(),
        "Unknown participant. Check the name or use a seat letter"
    );
    Ok((found, question.into()))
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
    for bad in ["@QA now", "@ghost now", "@a @b now", "@a"] {
        assert!(resolve(&v, bad).is_err())
    }
}
