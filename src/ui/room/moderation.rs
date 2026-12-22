//! Only points explicitly pinned by a person enter this view.
use super::*;

fn last(point: &Value) -> Option<&Value> {
    point["decisions"].as_array()?.last()
}
pub(super) fn select(view: &Value) -> Result<Option<&Value>> {
    let points = view["points"].as_array().context("missing points")?;
    let items = points
        .iter()
        .map(|p| {
            let reason = last(p).map_or("", |d| {
                d["objection"].as_str().unwrap_or(field(&d["evidence"]))
            });
            (
                format!(
                    "P{} · {} · {}",
                    p["number"],
                    if p["withdrawn"] == true {
                        format!("{} · check withdrawn", field(&p["status"]))
                    } else {
                        field(&p["status"]).into()
                    },
                    match p["missing_source"].as_str() {
                        Some(source) => format!("Not checkable · missing {source}"),
                        None => field(&p["excerpt"]).to_owned(),
                    }
                ),
                format!("{}\n{}", browse::short(field(&p["question"]), 90), reason),
            )
        })
        .collect();
    Ok(setup::choose("Points   ·   select a claim", items)?.map(|i| &points[i]))
}

pub(super) fn inspect(view: &Value, p: &Value) -> Result<()> {
    evidence(view, p, false).map(|_| ())
}
fn evidence(view: &Value, p: &Value, inbox: bool) -> Result<bool> {
    let source = field(&p["source"]);
    let jobs = view["jobs"].as_array().context("missing turns")?;
    let mut body = format!(
        "Question\n{}\n\nPinned text from {}\n{}\n",
        field(&p["question"]),
        jobs.iter()
            .find(|j| j["job"] == source)
            .map(gladsheim_core::channel::short_author)
            .unwrap_or_else(|| field(&p["author"]).to_uppercase()),
        field(&p["excerpt"])
    );
    if let Some(a) = p.get("against") {
        body += &format!(
            "Paragraph {}\n\nOpposing statement from {} · paragraph {}\n{}\n",
            p["paragraph"],
            field(&a["author"]).to_uppercase(),
            a["paragraph"],
            field(&a["excerpt"])
        );
    }
    if p["version"].as_u64().unwrap_or_default() > 1 {
        body += &format!(
            "\nCurrent v{}   {}\nCriterion   {}\nSupplement   {}\n",
            p["version"],
            field(&p["revision"]),
            field(&p["criterion"]),
            field(&p["supplement"])
        );
    }
    if let Some(reply) = jobs.iter().find(|j| j["job"] == p["check_job"]) {
        body += &format!(
            "\nResponse from {}\n{}\n",
            gladsheim_core::channel::short_author(reply),
            if p["withdrawn"] == true {
                "Check withdrawn."
            } else {
                field(&reply["answer"])
            }
        );
    }
    for record in std::iter::once(p).chain(p["past"].as_array().into_iter().flatten().rev()) {
        if record["review"].is_string() {
            body += &format!(
                "\nEarlier review at {}\n{}\n",
                field(&record["revision"]),
                field(&record["answer"])
            );
        }
        if let Some(b) = record["basis"].as_object() {
            body += &format!(
                "v{}   {}\nCriterion   {}\nSupplement   {}\n",
                record["version"],
                field(&b["question"]),
                field(&b["criterion"]),
                field(&b["material"])
            );
        }
        for r in record["requests"].as_array().into_iter().flatten() {
            body += &format!(
                "\n{}   ·   {}\n{}\n{}\n",
                field(&r["to"]),
                field(&r["kind"]),
                field(&r["reason"]),
                field(&r["next"])
            );
        }
        for d in record["decisions"].as_array().into_iter().flatten() {
            body += &format!("\n{} · {}\n", field(&d["verdict"]), field(&d["evidence"]));
            if let Some(text) = d["objection"].as_str() {
                body += &format!("Objection · {text}\n");
            }
        }
    }
    if p["paragraph"].is_number()
        && let Some(j) = jobs.iter().find(|j| j["job"] == source)
    {
        body += &format!("\nFull source\n{}", field(&j["answer"]));
    }
    setup::point_history(
        inbox,
        &format!(
            "P{} · {} · source {}",
            p["number"],
            field(&p["status"]),
            field(&p["revision"])
        ),
        &body,
    )
}

pub(super) fn question(p: &Value) -> String {
    // The local rationale and dissent may be private. Only reuse the published claim.
    format!(
        "Revisit P{}. What evidence would settle this claim?\n\nQuoted claim\n{}",
        p["number"],
        field(&p["excerpt"])
    )
}

pub(super) fn highlights(view: &Value) -> Vec<(String, String)> {
    let mut items = vec![];
    let mut seen = std::collections::BTreeMap::new();
    for (i, j) in view["jobs"].as_array().into_iter().flatten().enumerate() {
        if j["room_reply"] != true
            && j["discussion"].is_null()
            && (i >= view["participants"].as_array().map_or(2, Vec::len)
                || view["jobs"][0]["discussion"].is_object())
        {
            continue;
        }
        // A moderation turn is read through the shared contract, never line by line.
        if j["forseti"] == "moderation" || j["forseti"] == "step" {
            let outline = if j["forseti"] == "step" {
                gladsheim_core::forseti::choices::step(view, field(&j["job"])).outline()
            } else {
                gladsheim_core::forseti::review(view, field(&j["job"])).outline()
            };
            for (label, text) in outline {
                let origin = format!("{label} · {} · answer {}", reading::author(view, j), i + 1);
                items.push((origin, text));
            }
            continue;
        }
        let mut fence = None;
        for l in field(&j["answer"]).lines() {
            let l = l.trim();
            if let Some(mark) = ["\x60\x60\x60", "~~~"].iter().find(|m| l.starts_with(**m)) {
                if fence.is_none() {
                    fence = Some(mark)
                } else if fence == Some(mark) {
                    fence = None
                }
                continue;
            }
            if fence.is_some() || l.is_empty() {
                continue;
            }
            let (kind, body) = [
                "QUESTION",
                "FRAGE",
                "OBJECTION",
                "EINWAND",
                "PROPOSAL",
                "VORSCHLAG",
            ]
            .iter()
            .find_map(|tag| {
                let rest = l.strip_prefix(tag)?.strip_prefix(':')?.trim();
                Some((
                    match *tag {
                        "QUESTION" | "FRAGE" => "Question",
                        "OBJECTION" | "EINWAND" => "Objection",
                        _ => "Proposal",
                    },
                    rest,
                ))
            })
            .unwrap_or((if l.ends_with('?') { "Question" } else { "" }, l));
            if body.is_empty() || body.len() > 2048 || body.chars().any(char::is_control) {
                continue;
            }
            let repeated = body.chars().count() >= 24
                && seen
                    .insert(body.to_lowercase(), i)
                    .is_some_and(|earlier| earlier != i);
            let kind = if repeated { "Repeated" } else { kind };
            if !kind.is_empty() {
                items.push((
                    format!(
                        "{kind} · {} · answer {} · {}",
                        reading::author(view, j),
                        i + 1,
                        browse::short(body, 42)
                    ),
                    body.to_owned(),
                ));
            }
        }
    }
    items
}
#[test]
fn revealed_group_highlights() {
    let view = json!({"participants":[{"seat":"a"},{"seat":"b"},{"seat":"c"}],
        "jobs":[{}, {}, {"seat":"c","answer":"OBJECTION: Missing evidence"},
            {"seat":"a","answer":"QUESTION: Private?"}]});
    let hits = highlights(&view);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].0.starts_with("Objection"));
}

#[test]
fn signals_keep_origin() {
    let v = json!({"jobs":[{"seat":"a","answer":"QUESTION: Why?\nOBJECTION: Need tests\nA long statement that appears twice."},{"seat":"b","answer":"PROPOSAL: Wait\nA long statement that appears twice.\n~~~\nQUESTION: Ignore?\n~~~"},{"seat":"a","answer":"FRAGE: private?"}]});
    let hits = highlights(&v);
    assert_eq!(hits.len(), 4);
    for ((label, _), tag) in hits
        .iter()
        .zip(["Question", "Objection", "Proposal", "Repeated"])
    {
        assert!(label.starts_with(tag))
    }
}

fn pending(home: &Path) -> Result<Vec<Value>> {
    let mut list = Vec::new();
    let mut after = 0;
    loop {
        let mut batch = call(home, Action::Waiting { id: None, after })?;
        for item in batch["items"].as_array_mut().context("missing decisions")? {
            list.push(item.take());
        }
        let Some(next) = batch["next"].as_i64() else {
            break;
        };
        ensure!(next > after, "invalid cursor");
        after = next;
    }
    Ok(list)
}

fn age(seconds: i64) -> String {
    match seconds {
        ..=3599 => format!("{} min", seconds / 60),
        3600..=172_799 => format!("{} h", seconds / 3600),
        _ => format!("{} days", seconds / 86400),
    }
}

pub(super) fn waiting(home: &Path) -> Result<Option<(String, String)>> {
    let mut cursor = 0;
    loop {
        // Points returned to the operator or implementer wait on them, not on the owner.
        // They stay listed after the owner's own points, marked, so a returned
        // point can still be found when one person holds every role.
        let (mine, others): (Vec<Value>, Vec<Value>) = pending(home)?
            .into_iter()
            .partition(|row| row["with"].as_str().is_none_or(|w| w == "me"));
        if mine.is_empty() && others.is_empty() {
            setup::read("Waiting for me", "All caught up", "No pending decisions.")?;
            return Ok(None);
        }
        let title = if others.is_empty() {
            format!("Waiting for me · {}", mine.len())
        } else {
            format!(
                "Waiting for me · {} · {} with operator or implementer",
                mine.len(),
                others.len()
            )
        };
        let list: Vec<Value> = mine.into_iter().chain(others).collect();
        let items = list
            .iter()
            .map(|row| {
                let age = age(row["age"].as_i64().unwrap_or(0));
                if matches!(field(&row["kind"]), "assignment" | "forseti") {
                    let (kind, hint) = if row["kind"] == "assignment" {
                        ("Assignment", "Press 8 to inspect the assignment.")
                    } else {
                        ("Forseti", "Press ! to answer the open question.")
                    };
                    return (
                        format!(
                            "{kind}   {}   {age}   {}   {}",
                            field(&row["status"]),
                            browse::short(field(&row["room"]), 32),
                            field(&row["question"])
                        ),
                        format!("Enter opens the room. {hint}"),
                    );
                }
                let routes = row["routes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(field)
                    .collect::<Vec<_>>()
                    .join(", ");
                let changes = row["changes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(field)
                    .collect::<Vec<_>>()
                    .join(", ");
                let revision = match row["version"].as_u64() {
                    Some(v) if v > 1 => format!("v{v}"),
                    _ => String::new(),
                };
                let with = match row["with"].as_str() {
                    Some("operator") => "   [with operator]",
                    Some("implementer") => "   [with implementer]",
                    _ => "",
                };
                let label = format!(
                    "P{}{}   {}   {age}   {}   {}{with}",
                    row["number"],
                    revision,
                    field(&row["status"]),
                    browse::short(field(&row["room"]), 32),
                    field(&row["question"])
                );
                let detail = format!(
                    "{}  ·  {}  {}\nEnter for evidence and options",
                    field(&row["claim"]),
                    routes,
                    field(&row["reason"])
                );
                let detail = if changes.is_empty() {
                    detail
                } else {
                    format!("Changed: {changes}\n{detail}")
                };
                (label, detail)
            })
            .collect();
        let Some(n) = setup::choose_at(&title, items, cursor)? else {
            return Ok(None);
        };
        cursor = n;
        let item = &list[n];
        let id = field(&item["id"]).to_string();
        if item["kind"] == "assignment" {
            return Ok(Some((id, "Press 8 to inspect the assignment.".into())));
        }
        if item["kind"] == "forseti" {
            return Ok(Some((id, "Press ! to answer the open question.".into())));
        }
        let view = call(home, Action::Show { id: id.clone() })?;
        let Some(p) = view["points"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["number"] == item["number"])
        else {
            continue;
        };
        if gladsheim_core::inbox::guard(&view, p)? != item["guard"] {
            continue;
        }
        if evidence(&view, p, true)? {
            decide(home, item)?;
        }
    }
}

fn decide(home: &Path, item: &Value) -> Result<()> {
    use gladsheim_core::{Verdict, inbox::Cause};
    let id = field(&item["id"]).to_string();
    let number = item["number"].as_u64().context("missing point")? as usize;
    let guard = Some(field(&item["guard"]).to_string());
    let mut options = vec![
        ("Back to list", "Leave this point unchanged."),
        (
            "Record a request",
            "Record who needs to act and why. No message or model call.",
        ),
    ];
    if item["ready"] == true {
        options.extend([
            ("Confirm", "Accept this claim and remove only this item."),
            (
                "Reject",
                "Record why the claim fails and remove only this item.",
            ),
            ("Defer", "Keep this item here and explain what is missing."),
            ("Fixed", "Record how the newer commit fixes it."),
        ]);
    } else {
        options[0].1 = "Finish or resume the round before deciding.";
    }
    let Some(i) = setup::choose(
        "What needs to happen?",
        options
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
    )?
    else {
        return Ok(());
    };
    if i == 0 {
        return Ok(());
    }
    if i == 1 {
        let causes = [
            ("Missing environment", Cause::Environment),
            ("Unclear criterion", Cause::Criterion),
            ("Change in scope", Cause::Scope),
            ("Observed defect", Cause::Defect),
        ];
        let Some(k) = setup::choose(
            "Who needs to act?",
            causes
                .iter()
                .map(|(s, c)| {
                    let (to, next) = c.route();
                    (format!("{s}   ·   {to}"), next.into())
                })
                .collect(),
        )?
        else {
            return Ok(());
        };
        let (title, cause) = causes[k];
        if let Some(fields) = form(
            title,
            cause.route().1,
            &[("Reason or evidence", String::new())],
        )? {
            call(
                home,
                Action::Flag {
                    id,
                    number,
                    cause,
                    reason: fields[0].clone(),
                    guard,
                },
            )?;
        }
    } else if let Some(fields) = form(
        options[i].0,
        options[i].1,
        &[("Reason or evidence", String::new())],
    )? {
        call(
            home,
            Action::Resolve {
                id,
                number,
                guard,
                verdict: [
                    Verdict::Confirmed,
                    Verdict::Rejected,
                    Verdict::Deferred,
                    Verdict::Fixed,
                ][i - 2],
                evidence: fields[0].clone(),
                objection: None,
            },
        )?;
    }
    Ok(())
}
