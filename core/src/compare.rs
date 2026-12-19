//! Read-only comparison. Point numbers are local, source IDs carry across revisions.
use super::*;

pub(super) fn compare(db: &Connection, id: &str, prior: Option<&str>) -> Result<String> {
    let new = state(db, id)?;
    ensure!(
        matches!(
            new["phase"].as_str(),
            Some("open" | "superseded" | "decided")
        ),
        "reveal current room first"
    );
    let linked = new["previous"]["id"].as_str();
    let before = prior
        .or(linked)
        .context("no previous revision, specify a related decision with --previous")?;
    ensure!(before != id, "choose two different records");
    let old = state(db, before)?;
    ensure!(
        linked == Some(before)
            || (old["phase"] == "decided"
                && new["phase"] == "decided"
                && old["question"] == new["question"]),
        "compare linked revisions or two human decisions on the same question"
    );
    let mut out = format!(
        "Previous {before} at {}\nCurrent  {id} at {}\n",
        old["revision"].as_str().unwrap(),
        new["revision"].as_str().unwrap()
    );
    for (field, title) in [
        ("question", "Question"),
        ("decision", "Decision"),
        ("evidence", "Evidence"),
    ] {
        difference(&mut out, title, &old[field], &new[field]);
    }
    for (field, title) in [
        ("owner", "Owner"),
        ("scope", "Scope"),
        ("objection", "Objection"),
        ("follow_up", "Follow-up"),
        ("acceptance", "Acceptance"),
    ] {
        difference(
            &mut out,
            title,
            &old["record"][field],
            &new["record"][field],
        );
    }
    let points = |v: &Value| v["points"].as_array().cloned().unwrap_or_default();
    let earlier = points(&old);
    let mut current = points(&new);
    for a in &earlier {
        if let Some(i) = current.iter().position(|b| {
            a["source"] == b["source"]
                && a["paragraph"] == b["paragraph"]
                && a["number"] == b["number"]
        }) {
            let b = current.remove(i);
            let name = format!("P{}", a["number"]);
            difference(
                &mut out,
                &format!("{name} status"),
                &a["status"],
                &b["status"],
            );
            for (key, title) in [("evidence", "evidence"), ("objection", "objection")] {
                difference(
                    &mut out,
                    &format!("{name} {title}"),
                    latest(a, key),
                    latest(&b, key),
                );
            }
        } else {
            point(&mut out, "Earlier only", a);
        }
    }
    for p in &current {
        point(&mut out, "Current only", p);
    }
    if !out.contains("\n\n") {
        out += "\nNo changes to the recorded fields.\n";
    }
    Ok(out)
}

fn latest<'a>(point: &'a Value, key: &str) -> &'a Value {
    point["decisions"]
        .as_array()
        .and_then(|list| list.last())
        .map_or(&Value::Null, |d| &d[key])
}

fn difference(out: &mut String, label: &str, a: &Value, b: &Value) {
    if a == b {
        return;
    }
    *out += &format!("\n{label} changed\n");
    for (prefix, text) in [("-", a), ("+", b)] {
        for line in text.as_str().unwrap_or("(unrecorded)").lines() {
            *out += &format!("{prefix} {line}\n");
        }
    }
}
fn point(out: &mut String, label: &str, p: &Value) {
    *out += &format!(
        "\n{label} · P{} · {}\n{}",
        p["number"],
        p["status"].as_str().unwrap(),
        block(&p["excerpt"])
    );
    for field in ["evidence", "objection"] {
        let v = latest(p, field);
        if v.is_string() {
            *out += &format!("{field}\n{}", block(v));
        }
    }
}
