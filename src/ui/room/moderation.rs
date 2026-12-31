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
                format!(
                    "{}\n{}\n{}",
                    field(&p["place_note"]),
                    browse::short(field(&p["question"]), 90),
                    reason
                ),
            )
        })
        .collect();
    Ok(setup::choose("Points   ·   select a claim", items)?.map(|i| &points[i]))
}

pub(super) fn ask_points(
    home: &Path,
    view: &Value,
    native: bool,
) -> Result<Option<(String, String)>> {
    let Some(numbers) = setup::choose_points(view, true)? else {
        return Ok(None);
    };
    let people = view["participants"]
        .as_array()
        .context("missing participants")?;
    let choices = people
        .iter()
        .map(|p| {
            (
                name(view, field(&p["seat"])),
                "One turn on the marked points.".into(),
            )
        })
        .collect();
    let Some(i) = setup::choose("Ask one participant", choices)? else {
        return Ok(None);
    };
    let seat = field(&people[i]["seat"]);
    let source = numbers
        .iter()
        .map(|n| format!("P{n}"))
        .collect::<Vec<_>>()
        .join(",");
    let id = field(&view["id"]).to_owned();
    let check = |question: &str, approve| Action::Check {
        id: id.clone(),
        seat: seat.into(),
        question: question.into(),
        source: source.clone(),
        approve,
        material: Some(gladsheim_core::MaterialChoice::Argument),
        paragraph: None,
        against: None,
        again: false,
        after: None,
    };
    let profiles = if native && people[i]["session"] != true {
        gladsheim_core::launch::recipients(view, Some(seat), "")?
    } else {
        vec![]
    };
    let mut question = String::new();
    let preview = loop {
        let mut fields = [("Question", question)];
        let Some(preview) = retry_form(
            "Ask about the marked points",
            "Leave the question empty to keep each point's question.",
            &mut fields,
            |v| {
                let mut preview = call(home, check(&v[0], None))?;
                preview["asked"] = json!(v[0]);
                Ok(preview)
            },
        )?
        else {
            return Ok(None);
        };
        question = field(&preview["asked"]).to_owned();
        let mut body = format!(
            "{}\n{}\n",
            field(&preview["secret_notice"]),
            profiles.join("")
        );
        for p in preview["points"].as_array().into_iter().flatten() {
            body += &format!(
                "\nP{} · {}\n{}\n{}\n",
                p["number"],
                field(&p["question"]),
                field(&p["excerpt"]),
                field(&p["opposing"])
            );
        }
        if setup::confirm_check(
            format!("{} · one turn · quoted material only", name(view, seat)),
            body,
        )? {
            break preview;
        }
    };
    let sent = call(
        home,
        Action::Send(Box::new(gladsheim_core::send::Submission {
            token: uuid::Uuid::new_v4().to_string(),
            profiles,
            resume: None,
            mattermost: view["mattermost"].as_str().map(str::to_owned),
            label: Default::default(),
            message: check(&question, Some(field(&preview["approve"]).into())),
        })),
    )?;
    Ok(Some((
        id,
        sent["notice"]
            .as_str()
            .unwrap_or("One turn queued.")
            .to_owned(),
    )))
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
    if let Some(note) = p["place_note"].as_str() {
        body += &format!("{note}\n");
    }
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
    for link in p["replies"].as_array().into_iter().flatten() {
        if let Some(reply) = jobs.iter().find(|j| j["job"] == link["job"]) {
            let text = field(&reply["answer"]);
            let part = link["paragraph"]
                .as_u64()
                .and_then(|n| {
                    gladsheim_core::paragraphs(text)
                        .get(n as usize - 1)
                        .copied()
                })
                .unwrap_or(text);
            body += &format!(
                "\nTurn {} · {}\n{part}\n",
                link["turn"],
                reading::author(view, reply)
            );
        }
    }
    for record in std::iter::once(p).chain(p["past"].as_array().into_iter().flatten().rev()) {
        if record["review"].is_string() {
            body += &format!(
                "\nEarlier review at {}\n{}\n",
                read_at(record),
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
            if let Some(day) = d["revisit"].as_str() {
                body += &format!("Revisit {day}\n");
            }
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
            field(gladsheim_core::recheck::reported_at(p))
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
    gladsheim_core::channel::highlights(view)
        .into_iter()
        .map(|(i, label, text)| {
            let j = &view["jobs"][i];
            let mut origin = format!("{label} · {} · answer {}", reading::author(view, j), i + 1);
            if !matches!(field(&j["forseti"]), "moderation" | "step") {
                origin += &format!(" · {}", browse::short(&text, 42));
            }
            (origin, text)
        })
        .collect()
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

pub(super) fn waiting(home: &Path, native_enabled: bool) -> Result<Option<(String, String)>> {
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
        let mut list: Vec<Value> = mine.into_iter().chain(others).collect();
        list.sort_by_key(|row| row["due"] != true);
        let items = list
            .iter()
            .map(|row| {
                let date = match row["revisit"].as_str() {
                    Some(day) if row["due"] == true => format!("Due {day}   "),
                    Some(day) => format!("Revisit {day}   "),
                    None => String::new(),
                };
                if row["kind"] == "decision" {
                    return (
                        format!("{date}Decision   {}", field(&row["room"])),
                        format!(
                            "{}\nEnter to open, continue or change the date",
                            field(&row["decision"])
                        ),
                    );
                }
                let age = age(row["age"].as_i64().unwrap_or(0));
                if matches!(field(&row["kind"]), "assignment" | "forseti" | "reveal") {
                    let (kind, hint) = if row["kind"] == "assignment" {
                        ("Assignment", "Press 8 to inspect the assignment.")
                    } else if row["kind"] == "reveal" {
                        ("Review", "Press r to reveal the answers.")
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
                    "{date}P{}{}   {}   {age}   {}   {}{with}",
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
        if item["kind"] == "decision" {
            match setup::choose(
                "Decision due",
                vec![
                    ("Open room".into(), field(&item["room"]).into()),
                    (
                        "Continue from decision".into(),
                        "Preview a linked room.".into(),
                    ),
                    ("Change date".into(), "Set a new date or clear it.".into()),
                ],
            )? {
                Some(0) => return Ok(Some((id, String::new()))),
                Some(1) => {
                    return follow_up::open(
                        home,
                        &call(home, Action::Show { id })?,
                        native_enabled,
                    );
                }
                Some(2) => {
                    retry_form(
                        "Change date",
                        "Leave blank to clear the date.",
                        &mut [("Revisit YYYY-MM-DD", String::new())],
                        |fields| {
                            call(
                                home,
                                Action::Revisit {
                                    id: id.clone(),
                                    date: if fields[0].is_empty() {
                                        "none".into()
                                    } else {
                                        fields[0].clone()
                                    },
                                },
                            )
                        },
                    )?;
                }
                _ => (),
            }
            continue;
        }
        if item["kind"] == "assignment" {
            return Ok(Some((id, "Press 8 to inspect the assignment.".into())));
        }
        if item["kind"] == "reveal" {
            return Ok(Some((id, "Press r to reveal the answers.".into())));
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
            decide(home, item, &view, p)?;
        }
    }
}

/// The engine accepts "fixed" only for a point seen on another commit than the reported one.
pub(super) fn newer(view: &Value, point: &Value) -> bool {
    use gladsheim_core::recheck::{reported_at, seen_at};
    reported_at(point) != seen_at(view, point)
}

fn verdicts(ready: bool, newer: bool) -> Vec<(&'static str, &'static str)> {
    let mut options = vec![
        ("Back to list", "Leave this point unchanged."),
        (
            "Record a request",
            "Record who needs to act and why. No message or model call.",
        ),
    ];
    if ready {
        options.extend([
            ("Confirm", "Accept this claim and remove only this item."),
            (
                "Reject",
                "Record why the claim fails and remove only this item.",
            ),
            ("Defer", "Keep this item here and explain what is missing."),
        ]);
        if newer {
            options.push(("Fixed", "Record how the newer commit fixes it."));
        }
    } else {
        options[0].1 = "Finish or resume the round before deciding.";
    }
    options
}
/// The commit an earlier review was read at. Its quotation can come from another one.
fn read_at(record: &Value) -> &str {
    [
        &record["checked"]["revision"],
        &record["basis"]["commit"],
        &record["revision"],
    ]
    .into_iter()
    .find_map(Value::as_str)
    .unwrap_or_default()
}
#[test]
fn an_earlier_review_names_the_commit_it_read() {
    let mut record = json!({"revision":"quoted"});
    assert_eq!(read_at(&record), "quoted");
    record["basis"] = json!({"commit":"basis"});
    assert_eq!(read_at(&record), "basis");
    record["checked"] = json!({"revision":"checked"});
    assert_eq!(read_at(&record), "checked");
}
#[test]
fn fixed_needs_a_newer_commit() {
    let fixed = |view: &Value, point: &Value| {
        verdicts(true, newer(view, point))
            .iter()
            .any(|(name, _)| *name == "Fixed")
    };
    let view = json!({"revision":"new"});
    assert!(!fixed(&view, &json!({"revision":"new"})));
    assert!(fixed(&view, &json!({"revision":"old"})));
    // A recheck on the reported commit is no newer one, whatever it asked.
    let mut again = json!({"revision":"new","version":2,"past":[{"revision":"new"}]});
    assert!(!fixed(&view, &again));
    again["past"][0]["revision"] = json!("old");
    assert!(fixed(&view, &again));
    // Still checked on the old commit only, although the room moved on.
    again["revision"] = json!("old");
    assert!(!fixed(&view, &again));
    assert_eq!(verdicts(false, true).len(), 2);
}

fn decide(home: &Path, item: &Value, view: &Value, point: &Value) -> Result<()> {
    use gladsheim_core::{Verdict, inbox::Cause};
    let id = field(&item["id"]).to_string();
    let number = item["number"].as_u64().context("missing point")? as usize;
    let guard = Some(field(&item["guard"]).to_string());
    let options = verdicts(item["ready"] == true, newer(view, point));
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
        retry_form(
            title,
            cause.route().1,
            &mut [("Reason or evidence", String::new())],
            |fields| {
                call(
                    home,
                    Action::Flag {
                        id: id.clone(),
                        number,
                        cause,
                        reason: fields[0].clone(),
                        guard: guard.clone(),
                    },
                )
            },
        )?;
    } else {
        retry_form(
            options[i].0,
            options[i].1,
            &mut [
                ("Reason or evidence", String::new()),
                ("Revisit YYYY-MM-DD (optional)", String::new()),
            ][..if i == 4 { 2 } else { 1 }],
            |fields| {
                call(
                    home,
                    Action::Resolve {
                        revisit: fields.get(1).filter(|s| !s.is_empty()).cloned(),
                        id: id.clone(),
                        number,
                        guard: guard.clone(),
                        verdict: [
                            Verdict::Confirmed,
                            Verdict::Rejected,
                            Verdict::Deferred,
                            Verdict::Fixed,
                        ][i - 2],
                        evidence: fields[0].clone(),
                        objection: None,
                    },
                )
            },
        )?;
    }
    Ok(())
}
