//! A local draft. Never turn a reviewer's statement into a human decision.
use super::*;

/// The owner's evidence basis of a decision as one line, empty without one.
fn basis(view: &Value) -> String {
    let revisit = view["record"]["revisit"]
        .as_str()
        .map(|day| format!("Revisit {day}\n"))
        .unwrap_or_default();
    let basis = &view["record"]["basis"];
    if !basis.is_object() {
        return revisit;
    }
    let sources: Vec<&str> = basis["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str())
        .collect();
    let points: String = basis["points"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let skipped = recheck::unanswered(p);
            if p["revision"].is_null() && !skipped.is_empty() {
                return skipped;
            }
            match p["material"].as_str().unwrap_or("original") {
                // An argument check reads an excerpt, not the commit (R19).
                "original" => format!(
                    "P{} checked at {} (original)\n{skipped}",
                    p["point"],
                    p["revision"].as_str().unwrap_or("none (text review)")
                ),
                material => format!(
                    "P{} checked on the {material} only; no commit was checked (room commit {})\n{skipped}",
                    p["point"],
                    p["revision"].as_str().unwrap_or("none")
                ),
            }
        })
        .collect();
    let left: Vec<String> = basis["unresolved"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| format!("P{n}"))
        .collect();
    let left = if left.is_empty() {
        String::new()
    } else {
        format!("Unresolved when decided · {}\n", left.join(", "))
    };
    format!(
        "{revisit}Evidence basis · {} · commit {} · by {} via {}\n{points}{left}",
        if sources.is_empty() {
            "no source named".to_owned()
        } else {
            sources.join(", ")
        },
        basis["revision"].as_str().unwrap_or("none (text review)"),
        basis["by"].as_str().unwrap_or("owner"),
        basis["via"].as_str().unwrap_or("terminal"),
    )
}

pub(super) fn draft(view: &Value, numbers: &[usize]) -> Result<String> {
    ensure!(
        matches!(view["phase"].as_str(), Some("open" | "decided")),
        "reveal the review before drafting"
    );
    ensure!(
        !numbers.is_empty()
            || (view["phase"] == "decided"
                && view["points"].as_array().is_none_or(|all| all
                    .iter()
                    .all(|p| p["finding"] == true || p["missing_source"].is_string()))),
        "select at least one point"
    );
    let mut selected = vec![];
    let mut seen = std::collections::BTreeSet::new();
    for &n in numbers {
        ensure!(seen.insert(n), "duplicate point P{n}");
        selected.push(points::find(view, n)?);
    }
    let mut out = format!(
        "# Architecture decision record (draft)\n\nRoom {} · revision {}\n\n## Question\n\n{}\n",
        view["id"].as_str().unwrap(),
        view["revision"].as_str().unwrap(),
        block(&view["question"])
    );
    let undecided = if view["phase"] == "decided" {
        "Decision expired"
    } else {
        "Pending human decision"
    };
    for (heading, value, missing) in [
        (
            "Decision owner (declared)",
            &view["record"]["owner"],
            "Unassigned",
        ),
        ("Decision", &view["decision"], undecided),
        ("Rationale", &view["evidence"], "Pending"),
        (
            "Consequences and follow-up",
            &view["record"]["follow_up"],
            "To evaluate",
        ),
        (
            "Dissent",
            &view["record"]["objection"],
            "See individual points. Overall dissent has not been recorded.",
        ),
    ] {
        out += &format!("## {heading}\n\n");
        if value.is_string() {
            out += &block(value);
        } else {
            out += missing;
            out += "\n";
        }
        if heading == "Rationale" {
            out += &basis(view);
        }
        out += "\n";
    }
    out += "## Options to evaluate\n\n";
    for p in &selected {
        out += &format!(
            "P{} · {}\n\n{}\n",
            p["number"],
            p["status"].as_str().unwrap(),
            block(&p["excerpt"])
        );
    }
    out += "## Open questions\n\n";
    let mut pending = false;
    for (key, title) in [
        ("objection", "Remaining objection"),
        ("follow_up", "Follow-up"),
    ] {
        if view["record"][key].is_string() {
            out += &format!("{title}\n\n{}\n", block(&view["record"][key]));
            pending = true;
        }
    }
    for p in &selected {
        if points::unsettled(p) {
            pending = true;
            out += &format!(
                "P{} · {}\n\n{}\n",
                p["number"],
                p["status"].as_str().unwrap(),
                block(&p["question"])
            );
        }
        if let Some(d) = p["decisions"].as_array().and_then(|ds| ds.last())
            && d["objection"].is_string()
        {
            pending = true;
            if !points::unsettled(p) {
                out += &format!("P{} · {}\n\n", p["number"], p["status"].as_str().unwrap());
            }
            out += &format!("Remaining objection\n\n{}\n", block(&d["objection"]));
        }
    }
    if !pending {
        out += "No unresolved points in this selection.\n\n";
    }
    out += "## Evidence and objections\n\n";
    for (i, job) in view["jobs"].as_array().into_iter().flatten().enumerate() {
        if job["shared"] == true
            && let Some(summary) = job.get("coverage_text")
        {
            out += &format!("Coverage · Turn {}\n\n{}\n", i + 1, block(summary));
        }
    }
    for p in &selected {
        out += &points::report(
            &json!({"id":view["id"],"points":[p],"jobs":view["jobs"]}),
            block,
            true,
        );
        // M13: the commit this point was last checked at, apart from the room's.
        let last = recheck::checked(p, view);
        let skipped = recheck::unanswered(&last);
        let checked = last["revision"]
            .as_str()
            .or(view["revision"].as_str().filter(|_| skipped.is_empty()))
            .unwrap_or("none");
        out += &if checked == "none" {
            "Evidence revision none\n\n".to_owned()
        } else if Some(checked) == view["revision"].as_str() {
            format!("Evidence revision {checked} (room revision)\n\n")
        } else {
            format!(
                "Evidence revision {checked} (rechecked; room revision {})\n\n",
                view["revision"].as_str().unwrap_or("none")
            )
        };
        // N25: a recheck on an argument alone did not look at a commit again.
        if !skipped.is_empty() {
            out += &format!("{skipped}\n");
        }
        if last["material"] == "argument" {
            out += "Last check used an argument, not the commit\n\n";
        }
        out += &format!("Question\n\n{}\n", block(&p["question"]));
        if let Some(j) = view["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|j| j["job"] == p["check_job"])
        {
            out += "Reviewer response\n\n";
            if j["answer"].is_string() && j["omission"].is_null() {
                out += &block(&j["answer"]);
            } else {
                out += "No response recorded.\n";
            }
            out += "\n";
        }
    }
    Ok(out)
}

/// The decision, owner additions, selected excerpts and human findings.
/// No provider sessions, workspace paths or private scratch notes.
pub(super) fn reasons(view: &Value) -> Result<String> {
    let mut out = String::new();
    if let Some(rev) = view["material"]["project_revision"].as_str() {
        out += &format!("Reviewed commit {rev}\n\n");
    }
    if view["decision"].is_string() {
        out += &format!(
            "Decision\n{}\nEvidence\n{}\n",
            block(&view["decision"]),
            block(&view["evidence"])
        );
        out += &basis(view);
    } else if view["phase"] == "decided" {
        out += "Decision expired\n\n";
        if view["evidence"].is_string() {
            out += &format!("Evidence\n{}\n", block(&view["evidence"]));
        }
    } else {
        out += "Pending human decision\n\n";
    }
    for (field, title) in [
        ("objection", "Remaining objection"),
        ("follow_up", "Follow-up"),
        ("scope", "Scope"),
        ("acceptance", "Acceptance criteria"),
    ] {
        if view["record"][field].is_string() {
            out += &format!("{title}\n{}\n", block(&view["record"][field]));
        }
    }
    for (i, job) in view["jobs"].as_array().into_iter().flatten().enumerate() {
        if job["shared"] == true {
            out += &corrections::record(job, i + 1);
        }
    }
    for p in view["points"].as_array().into_iter().flatten() {
        out += &format!(
            "P{} · {} · {}\n",
            p["number"],
            p["status"].as_str().context("missing verdict")?,
            p["author"]
                .as_str()
                .map_or("Evidence expired".into(), str::to_uppercase)
        );
        if let Some(n) = p["paragraph"].as_u64() {
            out += &format!("Paragraph {n}\n");
        }
        out += &block(&p["excerpt"]);
        if let Some(other) = p.get("against") {
            out += &format!(
                "Opposing statement · {} · paragraph {}\n{}",
                other["author"].as_str().unwrap_or_default().to_uppercase(),
                other["paragraph"],
                block(&other["excerpt"])
            );
        }
        out += &block(&p["question"]);
        let past = p["past"].as_array().map_or(&[][..], Vec::as_slice);
        // Versions start again in each review.
        let rechecked = past
            .iter()
            .chain([p])
            .any(|a| a["version"].as_u64() > Some(1));
        for entry in past.iter().chain([p]) {
            let previous = recheck::assessed_at(entry).filter(|_| entry["review"].is_string());
            if let Some(previous) = previous {
                out += &format!("Earlier assessment at {previous}\n");
            } else if entry["decisions"].is_array() && p["past"].is_array() {
                out += "Current assessment\n";
            }
            if rechecked {
                let b = if entry["basis"].is_object() {
                    &entry["basis"]
                } else {
                    entry
                };
                out += &format!(
                    "v{} at {}\n{}",
                    entry["version"],
                    previous
                        .or(recheck::seen_at(view, p).as_str())
                        .unwrap_or_default(),
                    block(&b["question"])
                );
                if b["criterion"].as_str().is_some_and(|s| !s.is_empty()) {
                    out += &format!("Criterion\n{}", block(&b["criterion"]));
                }
            }
            out += &inbox::describe(entry, block);
            for d in entry["decisions"].as_array().into_iter().flatten() {
                out += &format!(
                    "{} · evidence\n{}",
                    d["verdict"].as_str().context("missing verdict")?,
                    block(&d["evidence"])
                );
                if let Some(day) = d["revisit"].as_str() {
                    out += &format!("Revisit {day}\n\n");
                }
                if d["objection"].is_string() {
                    out += &format!("Objection\n{}", block(&d["objection"]));
                }
            }
        }
        out += "\n";
    }
    for (i, job) in view["jobs"].as_array().into_iter().flatten().enumerate() {
        if job["shared"] == true
            && let Some(summary) = job.get("coverage_text")
        {
            out += &format!("Coverage · Turn {}\n{}", i + 1, block(summary));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod basis_tests {
    use super::*;
    #[test]
    fn reasons_omit_private_additions() {
        let view = json!({"phase":"open","jobs":[
            {"shared":false,"additions":[{"text":"private detail"}]},
            {"shared":true,"additions":[{"text":"shared detail"}]}]});
        let text = reasons(&view).unwrap();
        assert!(!text.contains("private detail"));
        assert!(text.contains("shared detail") && text.contains("Turn 2"));
    }

    #[test]
    fn an_original_check_of_an_excerpt_answer_names_the_checked_commit() {
        let mut view = json!({"id":"r","revision":"room","phase":"open","question":"q","jobs":[
            {"job":"c","answer":"checked"}],"points":[{"number":1,"status":"rejected","author":"b",
            "revision":"excerpt","excerpt":"claim","question":"ok?","version":1,"material":"original",
            "input_revision":"room","check_job":"c",
            "decisions":[{"verdict":"rejected","evidence":"e","objection":"untested"}]}]});
        let text = draft(&view, &[1]).unwrap();
        for part in [
            "Source B at excerpt",
            "Current assessment at room",
            "Evidence revision room (room revision)",
            "## Open questions\n\nP1 · rejected\n\nRemaining objection\n\n    untested\n",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(!text.contains("No unresolved points"), "{text}");
        view["points"][0]["past"] =
            json!([{"revision":"excerpt","answer":"a","basis":{"commit":"room"}}]);
        view["jobs"][0] = json!({"job":"c","omission":"missing"});
        let last = recheck::checked(&view["points"][0], &view);
        assert_eq!(last["revision"], "room");
        assert_eq!(last["unanswered"]["revision"], "room");
    }

    #[test]
    fn a_waiting_recheck_is_no_evidence() {
        let mut view = json!({"id":"r","revision":"a","phase":"open","question":"q","jobs":[
            {"job":"f","state":"done","answer":"checked"},{"job":"s","state":"ready"}],
            "points":[{"number":1,"status":"open","author":"b","revision":"b","excerpt":"claim",
            "question":"ok?","version":2,"material":"original","input_revision":"b","check_job":"s",
            "past":[{"review":"r","version":1,"revision":"a","answer":"checked","check_job":"f",
                "basis":{"commit":"a","question":"ok?"}}],"decisions":[]}]});
        let text = draft(&view, &[1]).unwrap();
        assert!(
            text.contains("Evidence revision a (room revision)"),
            "{text}"
        );
        assert!(
            text.contains("P1 · last check without an answer · b"),
            "{text}"
        );
        view["jobs"][1] = json!({"job":"s","state":"done","answer":"no"});
        let text = draft(&view, &[1]).unwrap();
        assert!(text.contains("Evidence revision b (rechecked"), "{text}");
    }

    #[test]
    fn an_expired_decision_is_named_and_keeps_its_evidence() {
        let view =
            json!({"id":"r","revision":"a","question":"q","phase":"decided","evidence":"kept"});
        let text = reasons(&view).unwrap();
        assert!(
            text.contains("Decision expired\n\nEvidence\n    kept"),
            "{text}"
        );
        assert!(draft(&view, &[]).unwrap().contains("Decision expired"));
        assert!(!text.contains("Pending human decision"));
    }

    #[test]
    fn an_earlier_criterion_stays_after_the_point_is_carried() {
        let view = json!({"phase":"open","revision":"new","points":[{"number":1,"status":"open",
            "version":1,"revision":"old","question":"Now?","decisions":[],"past":[
            {"review":"r","version":2,"revision":"old","decisions":[],
             "basis":{"question":"Portable?","criterion":"Windows"}}]}]});
        let text = reasons(&view).unwrap();
        assert!(
            text.contains("v2 at old\n    Portable?\nCriterion\n    Windows"),
            "{text}"
        );
        assert!(text.contains("Current assessment\nv1 at new"), "{text}");
        // The commit that was checked counts, not the one of the quotation.
        let mut view = view;
        view["points"][0]["past"][0]["checked"] = json!({"revision":"mid","material":"original"});
        let text = reasons(&view).unwrap();
        assert!(
            text.contains("Earlier assessment at mid\nv2 at mid\n"),
            "{text}"
        );
    }

    #[test]
    fn reasons_survive_expired_evidence() {
        let view = json!({"phase":"decided","decision":"go","points":[
            {"number":1,"status":"confirmed","version":1,
             "decisions":[{"verdict":"confirmed","evidence":"[removed]","objection":"slow"}]}]});
        let text = reasons(&view).unwrap();
        assert!(text.contains("P1 · confirmed · Evidence expired"), "{text}");
        assert!(text.contains("slow") && text.contains("Decision"), "{text}");
    }

    #[test]
    fn an_argument_check_names_no_checked_commit() {
        // R19: a point checked on an argument excerpt is not "checked at" the room commit.
        let view = json!({"record":{"basis":{"revision":"abc","points":[
            {"point":1,"revision":"abc","material":"argument"},
            {"point":2,"revision":"def","material":"original"}]}}});
        let text = basis(&view);
        assert!(!text.contains("P1 checked at"), "{text}");
        assert!(
            text.contains("P1 checked on the argument only; no commit was checked"),
            "{text}"
        );
        assert!(text.contains("P2 checked at def (original)"), "{text}");
    }
}
