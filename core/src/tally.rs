//! Count recorded turns and revealed findings. Keep the original turn across revisions.
use super::*;
use std::collections::BTreeMap;

#[derive(Default, Serialize)]
struct Counts {
    turns: u64,
    writer: u64,
    reviewer: u64,
    pass: u64,
    fix: u64,
    question: u64,
    tool_issues: u64,
    unanswered: u64,
    input: Option<u64>,
    cached: Option<u64>,
    output: Option<u64>,
    reported_usd: Option<f64>,
    findings: u64,
    not_checkable: u64,
    confirmed: u64,
    fixed: u64,
    rejected: u64,
    deferred: u64,
    open: u64,
    alone: u64,
    no_location: u64,
}

/// `before` is the same counter at the end of the session's previous turn.
/// A smaller value now means the client started counting again.
fn add(sum: &mut Option<u64>, value: &Value, before: &Value) {
    if let Some(n) = value.as_u64() {
        let n = n
            .checked_sub(before.as_u64().unwrap_or_default())
            .unwrap_or(n);
        *sum = Some(sum.unwrap_or_default().saturating_add(n));
    }
}

impl Counts {
    // A resumed session goes on counting: all Codex totals, and the cost for Claude.
    // Claude reports tokens for each turn.
    fn usage(&mut self, profile: &str, data: &Value, before: &Value) {
        if profile.starts_with("claude:") {
            // Input includes cache writes and reads, as it does in Codex totals.
            for field in [
                "input_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ] {
                add(&mut self.input, &data[field], &Value::Null);
            }
            add(
                &mut self.cached,
                &data["cache_read_input_tokens"],
                &Value::Null,
            );
            add(&mut self.output, &data["output_tokens"], &Value::Null);
            if let Some(cost) = data["total_cost_usd"].as_f64().filter(|v| *v >= 0.) {
                let before = before["total_cost_usd"].as_f64().filter(|v| *v <= cost);
                *self.reported_usd.get_or_insert(0.) += cost - before.unwrap_or_default();
            }
        } else {
            let (total, before) = (&data["total"], &before["total"]);
            add(
                &mut self.input,
                &total["inputTokens"],
                &before["inputTokens"],
            );
            add(
                &mut self.cached,
                &total["cachedInputTokens"],
                &before["cachedInputTokens"],
            );
            add(
                &mut self.output,
                &total["outputTokens"],
                &before["outputTokens"],
            );
        }
    }
}

/// Keep per-turn usage when restoring without resumable client sessions.
pub fn clear_sessions(db: &Connection) -> Result<()> {
    let mut runs = db.prepare(
        "SELECT job,provider,usage,lag(usage) OVER (PARTITION BY session ORDER BY rowid)
         FROM native_runs WHERE session IS NOT NULL AND usage IS NOT NULL",
    )?;
    let mut rows = runs.query([])?;
    while let Some(row) = rows.next()? {
        let Some(previous) = row.get::<_, Option<String>>(3)? else {
            continue;
        };
        let provider: String = row.get(1)?;
        let mut data: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let mut delta = Counts::default();
        delta.usage(
            &format!("{provider}:"),
            &data,
            &serde_json::from_str(&previous)?,
        );
        if provider == "claude" {
            if let Some(cost) = delta.reported_usd {
                data["total_cost_usd"] = json!(cost);
            }
        } else {
            for (key, n) in [
                ("inputTokens", delta.input),
                ("cachedInputTokens", delta.cached),
                ("outputTokens", delta.output),
            ] {
                if let Some(n) = n {
                    data["total"][key] = json!(n);
                }
            }
        }
        db.execute(
            "UPDATE native_runs SET usage=? WHERE job=?",
            params![data.to_string(), row.get::<_, String>(0)?],
        )?;
    }
    db.execute("UPDATE native_runs SET session=NULL", [])?;
    db.execute("UPDATE work_steps SET session=NULL", [])?;
    Ok(())
}

// Only the location immediately after the severity is evidence. Ignore examples in the prose.
pub(super) fn location(excerpt: &str) -> Option<(String, u32, u32)> {
    let tail = excerpt
        .split_once("FINDING")?
        .1
        .trim_start_matches(|c: char| !c.is_alphanumeric());
    let place = tail
        .split_once(char::is_whitespace)?
        .1
        .split_whitespace()
        .next()?
        .trim_start_matches(['*', '`', '(', '['])
        .trim_end_matches(['*', '`', ')', ']', ',', '.', ':']);
    let (path, lines) = if let Some(anchor) = place.rsplit_once("#L") {
        anchor
    } else {
        let (path, lines) = place.rsplit_once(':')?;
        // A column after the line does not change the line used for comparison.
        path.rsplit_once(':')
            .filter(|(_, line)| line.parse::<u32>().is_ok() && lines.parse::<u32>().is_ok())
            .unwrap_or((path, lines))
    };
    let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
    let first = first.parse().ok()?;
    let last = last.parse().ok()?;
    (!path.is_empty() && first > 0 && last >= first).then(|| (path.to_owned(), first, last))
}

pub(super) fn report(db: &Connection, days: Option<u32>) -> Result<Value> {
    ensure!(days != Some(0), "days must be positive");
    let since: Option<i64> = db.query_row("SELECT unixepoch()-?*86400", [days], |r| r.get(0))?;
    let mut totals = BTreeMap::<String, Counts>::new();
    // Work history has one entry per recorded answer, in step order. A step refused by a
    // usage limit has none and can be repeated. Any other failure ends the assignment.
    // Its first deadline dates all steps: later ones include the wait for the owner.
    let mut turns = db.prepare(
        "SELECT provider||':'||model||':'||effort, 'room', usage, t.job IS NOT NULL,
                state='done' AND answer IS NOT NULL, NULL,
                answer IS NULL AND state IN ('uncertain','cancelled','done'),
                (SELECT p.usage FROM native_runs p WHERE p.session=native_runs.session
                 AND p.rowid<native_runs.rowid AND p.usage IS NOT NULL ORDER BY p.rowid DESC LIMIT 1)
         FROM native_runs JOIN jobs USING(job) LEFT JOIN tool_issues t USING(job)
         WHERE ?1 IS NULL OR (SELECT at FROM events e WHERE e.job=jobs.job
             AND kind IN ('reserved','done','uncertain','manual_recovery')
             ORDER BY kind='reserved' DESC, seq DESC LIMIT 1)>=?1
         UNION ALL
         SELECT profile,role,usage,tool_issue,0,
                CASE WHEN NOT limited THEN json_extract(result,'$.history['||(seq-1-refused)||'].verdict') END,
                outcome IN ('uncertain','cancelled') OR limited OR (outcome='held'
                    AND json_array_length(result,'$.history')<seq-refused), NULL
         FROM (SELECT *,min(deadline) OVER (PARTITION BY ticket) AS first_deadline,
                coalesce(sum(limited) OVER (PARTITION BY ticket ORDER BY seq
                    ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING),0) AS refused
              FROM (SELECT *,outcome='held' AND EXISTS(SELECT 1 FROM provider_limits l
                    WHERE l.job=work_steps.job AND l.status='rejected') AS limited FROM work_steps))
         JOIN work_orders USING(ticket)
         WHERE ?1 IS NULL OR coalesce(first_deadline-60*json_extract(plan,'$.minutes'),changed)>=?1",
    )?;
    let mut rows = turns.query([since])?;
    while let Some(row) = rows.next()? {
        let profile: String = row.get(0)?;
        let c = totals.entry(profile.clone()).or_default();
        match row.get::<_, String>(1)?.as_str() {
            "writer" => c.writer += 1,
            "reviewer" => {
                c.reviewer += 1;
                match row.get::<_, Option<String>>(5)?.as_deref() {
                    Some("pass") => c.pass += 1,
                    Some("fix") => c.fix += 1,
                    Some("question") => c.question += 1,
                    _ => {}
                }
            }
            _ => c.turns += row.get::<_, u64>(4)?,
        }
        c.tool_issues += row.get::<_, u64>(3)?;
        c.unanswered += row.get::<_, Option<u64>>(6)?.unwrap_or_default();
        if let Some(raw) = row.get::<_, Option<String>>(2)?
            && let Ok(data) = serde_json::from_str(&raw)
        {
            let before = row
                .get::<_, Option<String>>(7)?
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default();
            c.usage(&profile, &data, &before);
        }
    }

    // A recheck starts open at its decision offset. A blind copy cannot replace
    // the last revealed assessment. Compare places before applying the time window.
    let mut findings = db.prepare(
        "WITH versions AS (
            SELECT k.review,k.num,body->>'missing_source' AS missing,body->>'excerpt' AS excerpt,body->>'source' AS source,
                row_number() OVER (PARTITION BY body->>'source',body->>'paragraph'
                    ORDER BY coalesce(json_array_length(body,'$.past'),0) DESC,k.rowid DESC) AS version
            FROM kept_points k JOIN reviews r ON r.id=k.review
            WHERE (body->>'finding'=1 OR body->>'missing_source' IS NOT NULL) AND (phase IN ('open','decided','superseded')
                OR (phase='stopped' AND EXISTS (SELECT 1 FROM events WHERE review=k.review
                    AND kind IN ('reveal','partial reveal'))))
         ), decisions AS (
            SELECT review,num,verdict,row_number() OVER (PARTITION BY review,num ORDER BY rowid) AS n
            FROM point_decisions
         )
         SELECT j.review,coalesce(provider||':'||model||':'||effort,'running session'),
             excerpt,coalesce((SELECT verdict FROM decisions d
                 WHERE d.review=v.review AND d.num=v.num AND n>coalesce(
                     (SELECT max(offset) FROM reassessments a WHERE a.review=v.review AND a.num=v.num),0)
                 ORDER BY n DESC LIMIT 1),'open'),
             (SELECT count(*) FROM participants WHERE review=j.review)>=2,
             ?1 IS NULL OR (SELECT at FROM events e WHERE e.job=j.job
                AND kind IN ('reserved','done','uncertain','manual_recovery')
                ORDER BY kind='reserved' DESC, seq DESC LIMIT 1)>=?1,missing IS NOT NULL
         FROM versions v JOIN jobs j ON j.job=v.source LEFT JOIN native_runs USING(job)
         WHERE version=1 AND (native_runs.job IS NOT NULL OR EXISTS (
             SELECT 1 FROM events e WHERE e.kind='seat '||j.seat AND e.seq=(
                 SELECT max(seq) FROM events WHERE review=j.review AND kind IN ('seat '||j.seat,'seat released '||j.seat)
                 AND seq<(SELECT max(seq) FROM events WHERE job=j.job AND kind='done')))
             OR (NOT EXISTS (SELECT 1 FROM events WHERE job=j.job AND kind='done')
                 AND EXISTS (SELECT 1 FROM participants p WHERE p.review=j.review
                             AND p.seat=j.seat AND p.owner LIKE 'session:%')))
         ORDER BY j.review")?;
    let items = findings
        .query_map([since], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                location(&r.get::<_, String>(2)?),
                r.get::<_, String>(3)?,
                r.get::<_, bool>(4)?,
                r.get::<_, Option<bool>>(5)?,
                r.get::<_, bool>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for room in items.chunk_by(|a, b| a.0 == b.0) {
        for (_, profile, place, verdict, multi, recent, missing) in room {
            if *recent != Some(true) {
                continue;
            }
            let c = totals.entry(profile.clone()).or_default();
            if *missing {
                c.not_checkable += 1;
                continue;
            }
            c.findings += 1;
            c.no_location += u64::from(place.is_none());
            match verdict.as_str() {
                "confirmed" | "fixed" => {
                    c.confirmed += 1;
                    c.fixed += u64::from(verdict == "fixed");
                    if *multi
                        && let Some((path, start, end)) = place
                        && !room.iter().any(|(_, other, at, ..)| {
                            other != profile
                                && at.as_ref().is_some_and(|(file, a, b)| {
                                    path == file
                                        && *start <= b.saturating_add(1)
                                        && *a <= end.saturating_add(1)
                                })
                        })
                    {
                        c.alone += 1;
                    }
                }
                "rejected" => c.rejected += 1,
                "deferred" => c.deferred += 1,
                "open" => c.open += 1,
                _ => {}
            }
        }
    }
    let rows: Vec<_> = totals
        .into_iter()
        .map(|(profile, counts)| {
            let mut row = json!(counts);
            if profile == "running session" {
                row.as_object_mut().unwrap().retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "findings"
                            | "confirmed"
                            | "fixed"
                            | "rejected"
                            | "deferred"
                            | "open"
                            | "alone"
                            | "no_location"
                            | "not_checkable"
                    )
                });
            }
            row["profile"] = json!(profile);
            row
        })
        .collect();
    Ok(json!({"days":days,"rows":rows}))
}

#[test]
fn line_anchors_and_columns() {
    for place in ["file.rs#L41", "file.rs:41:5"] {
        assert_eq!(
            location(&format!("FINDING low {place} broken")),
            Some(("file.rs".into(), 41, 41))
        );
    }
}

#[test]
fn explicit_places_only() {
    assert_eq!(
        location("FINDING low .env:9 broken"),
        Some((".env".into(), 9, 9))
    );
    assert_eq!(
        location("**FINDING high** `src/lib.rs:18-21` lost"),
        Some(("src/lib.rs".into(), 18, 21))
    );
    for text in [
        "FINDING low see src/lib.rs:8",
        "FINDING medium a:0",
        "FINDING high f:9-2",
        "FINDING high",
    ] {
        assert_eq!(location(text), None);
    }
}

#[test]
fn resumed_sessions_count_once() {
    let mut codex = Counts::default();
    let at = |n: u64| json!({"total":{"inputTokens":n,"cachedInputTokens":n,"outputTokens":n}});
    codex.usage("codex:a:low", &at(10), &Value::Null);
    codex.usage("codex:a:low", &at(25), &at(10));
    codex.usage("codex:a:low", &at(4), &at(25)); // counting started again
    assert_eq!(codex.input, Some(29));
    let mut claude = Counts::default();
    let at = |usd: f64| json!({"input_tokens":2,"total_cost_usd":usd});
    claude.usage("claude:a:low", &at(1.), &Value::Null);
    claude.usage("claude:a:low", &at(1.5), &at(1.));
    assert_eq!((claude.input, claude.reported_usd), (Some(4), Some(1.5)));
}
