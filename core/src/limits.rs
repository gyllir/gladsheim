//! Only structured provider signals belong here. A warning never changes delivery,
//! authorization, turn accounting or whether a received answer is accepted.
use super::*;

struct Notice {
    window: &'static str,
    status: &'static str,
    reset: Option<i64>,
}

fn reset(v: &Value) -> Option<i64> {
    // Epoch seconds only. Millisecond timestamps must not produce a fictional date.
    v["resetsAt"]
        .as_i64()
        .filter(|n| (1..=253402300799).contains(n))
}

fn claude_window(kind: &str) -> &'static str {
    match kind {
        "five_hour" => "five_hour",
        "seven_day" => "seven_day",
        "seven_day_overage_included" => "seven_day_overage_included",
        "seven_day_opus" => "seven_day_opus",
        "seven_day_sonnet" => "seven_day_sonnet",
        "overage" | "credits" => "credits",
        _ => "usage",
    }
}

fn claude_notices(info: &Value, refused: bool) -> Vec<Notice> {
    let mut list = Vec::new();
    let primary = info["rateLimitType"].as_str().unwrap_or_default();
    let windows = &info["unifiedWindows"];
    for (name, data) in [
        (primary, info),
        ("five_hour", &windows["five_hour"]),
        ("seven_day", &windows["seven_day"]),
        ("seven_day_sonnet", &windows["seven_day_sonnet"]),
        ("seven_day_opus", &windows["seven_day_opus"]),
        (
            "seven_day_overage_included",
            &windows["seven_day_overage_included"],
        ),
    ] {
        // An exhausted window may still allow the turn with extra usage.
        // Only a terminal rate_limit error confirms refusal of this request.
        let status = match data["status"].as_str() {
            Some("allowed_warning") => "warning",
            Some("rejected") if refused && name == primary => "rejected",
            Some("rejected") => "exhausted",
            _ => continue,
        };
        let window = claude_window(name);
        let reset = reset(data).or_else(|| reset(&windows[name]));
        list.push(Notice {
            window,
            status,
            reset,
        });
    }
    list
}

fn codex_notices(snapshot: &Value) -> Vec<Notice> {
    let mut list = Vec::new();
    if snapshot["limitId"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s != "codex")
    {
        return list;
    }
    for (field, other) in [
        ("primary", "other_primary"),
        ("secondary", "other_secondary"),
    ] {
        let data = &snapshot[field];
        let status = match data["usedPercent"].as_i64() {
            Some(100..) => "exhausted",
            Some(90..=99) => "warning",
            _ => continue,
        };
        let window = match data["windowDurationMins"].as_i64() {
            Some(300) => "five_hour",
            Some(10080) => "seven_day",
            _ => other,
        };
        list.push(Notice {
            window,
            status,
            reset: reset(data),
        });
    }
    let kind = snapshot["rateLimitReachedType"].as_str();
    if matches!(
        kind,
        Some("workspace_owner_credits_depleted" | "workspace_member_credits_depleted")
    ) {
        list.push(Notice {
            window: "credits",
            status: "exhausted",
            reset: None,
        });
    } else if matches!(
        kind,
        Some(
            "rate_limit_reached"
                | "workspace_owner_usage_limit_reached"
                | "workspace_member_usage_limit_reached"
        )
    ) && !list.iter().any(|n| n.status == "exhausted")
    {
        list.push(Notice {
            window: "usage",
            status: "exhausted",
            reset: None,
        });
    }
    list
}

fn save(
    db: &Connection,
    job: &str,
    provider: &str,
    notices: Vec<Notice>,
    refused: bool,
) -> Result<()> {
    if notices.is_empty() && !refused {
        return Ok(());
    }
    let tx = rusqlite::Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    let id: String = tx.query_row(
        if job.starts_with("impl-") {
            "SELECT review FROM work_orders JOIN work_steps USING(ticket) WHERE job=?"
        } else {
            "SELECT review FROM jobs WHERE job=?"
        },
        [job],
        |r| r.get(0),
    )?;
    let put = |n: Notice| -> Result<()> {
        tx.execute(
            "INSERT INTO provider_limits(review,job,provider,window,status,resets_at)
             VALUES(?,?,?,?,?,?)
             ON CONFLICT(job,window) DO UPDATE SET status=excluded.status,
               resets_at=CASE WHEN excluded.window='usage' AND excluded.status!=status
                              THEN excluded.resets_at ELSE coalesce(excluded.resets_at,resets_at) END
             WHERE status='warning' OR excluded.status='rejected'
                OR (status='exhausted' AND excluded.status='exhausted')",
            params![id, job, provider, n.window, n.status, n.reset],
        )?;
        Ok(())
    };
    for notice in notices {
        put(notice)?;
    }
    if refused {
        // A terminal error often follows the precise event. Preserve its
        // window and deadline. A warning alone never identifies the blocker.
        let known: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM provider_limits WHERE job=? AND status='rejected')",
            [job],
            |row| row.get(0),
        )?;
        // A full window alone does not establish which limit blocked this request.
        if !known {
            put(Notice {
                window: "usage",
                status: "rejected",
                reset: None,
            })?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Claude also embeds the same structured details in a terminal error.
pub fn claude(db: &Connection, job: &str, session: &str, event: &Value) -> Result<()> {
    if event["session_id"] != session {
        return Ok(());
    }
    let (info, refused) = match event["type"].as_str() {
        Some("rate_limit_event") => (&event["rate_limit_info"], false),
        Some("assistant" | "result") if event["error"] == "rate_limit" => {
            (&event["api_error_params"]["rate_limit_info"], true)
        }
        _ => return Ok(()),
    };
    save(db, job, "claude", claude_notices(info, refused), refused)
}

/// Account events are emitted on the dedicated app-server process for
/// this job. Turn errors additionally have to match both identifiers.
pub fn codex(db: &Connection, job: &str, session: &str, turn: &str, event: &Value) -> Result<()> {
    let p = &event["params"];
    if event["method"] == "account/rateLimits/updated" {
        return save(db, job, "codex", codex_notices(&p["rateLimits"]), false);
    }
    if p["threadId"] != session {
        return Ok(());
    }
    let error = match event["method"].as_str() {
        Some("turn/completed") if p["turn"]["id"] == turn && p["turn"]["status"] == "failed" => {
            &p["turn"]["error"]
        }
        Some("error") if p["turnId"] == turn && p["willRetry"] == false => &p["error"],
        _ => return Ok(()),
    };
    save(
        db,
        job,
        "codex",
        vec![],
        error["codexErrorInfo"] == "usageLimitExceeded",
    )
}

fn read(db: &Connection, room: &str, ticket: Option<&str>) -> Result<Vec<(String, Value)>> {
    let mut q = db.prepare(
        "SELECT job,provider,window,status,resets_at,
         strftime('%Y-%m-%d %H:%M UTC',resets_at,'unixepoch') FROM provider_limits
         WHERE review=?1 AND (?2 IS NULL OR job IN (SELECT job FROM work_steps WHERE ticket=?2))
         ORDER BY job,window",
    )?;
    let rows = q.query_map(params![room, ticket], |r| {
        Ok((
            r.get(0)?,
            json!({"provider":r.get::<_,String>(1)?, "window":r.get::<_,String>(2)?,
            "status":r.get::<_,String>(3)?, "resets_at":r.get::<_,Option<i64>>(4)?,
            "reset_utc":r.get::<_,Option<String>>(5)?}),
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn annotate(db: &Connection, room: &str, jobs: &mut [Value]) -> Result<()> {
    for (id, notice) in read(db, room, None)? {
        if let Some(job) = jobs.iter_mut().find(|j| j["job"] == id) {
            if !job["limits"].is_array() {
                job["limits"] = json!([]);
            }
            job["limits"].as_array_mut().unwrap().push(notice);
        }
    }
    Ok(())
}

/// Keep historical warnings on their own turns. Waiting and channel status
/// concern the latest round, plus any unresolved delivery.
pub fn round_start(jobs: &[Value], seats: usize) -> usize {
    // The opening answers form one group, including simultaneous turns.
    if jobs.len() <= seats {
        0
    } else {
        jobs.iter()
            .rposition(|j| {
                j["asked_by"].is_null()
                    && j["repeat"] != true
                    && (j["discussion"].is_null() || j["discussion"]["first"] == true)
            })
            .filter(|&i| i >= seats)
            .unwrap_or(0)
    }
}

/// Whether a later turn repeats this opening answer. Its failure is settled then.
pub fn replaced(jobs: &[Value], index: usize) -> bool {
    let own = |j: &Value| j["seat"] == jobs[index]["seat"];
    let opening = jobs[index]["repeat"] == true || !jobs[..index].iter().any(own);
    opening
        && jobs[index + 1..]
            .iter()
            .any(|j| j["repeat"] == true && own(j))
}

pub(super) fn current(jobs: &[Value], seats: usize) -> Vec<Value> {
    let first = round_start(jobs, seats);
    let mut out = vec![];
    for (index, job) in jobs.iter().enumerate() {
        if (index < first && job["state"] != "uncertain") || replaced(jobs, index) {
            continue;
        }
        for item in job["limits"].as_array().into_iter().flatten() {
            let mut alert = item.clone();
            alert["seat"] = job["seat"].clone();
            alert["job"] = job["job"].clone();
            out.push(alert);
        }
    }
    out
}

pub(super) fn work(db: &Connection, room: &str, ticket: &str) -> Result<Vec<Value>> {
    let mut limits = vec![];
    for (job, mut notice) in read(db, room, Some(ticket))? {
        let (role, seq): (String, i64) =
            db.query_row("SELECT role,seq FROM work_steps WHERE job=?", [&job], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        notice["role"] = json!(role);
        notice["step"] = json!(seq);
        limits.push(notice);
    }
    Ok(limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn db() -> Connection {
        let db = open(Path::new(":memory:")).unwrap();
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','v',3,9999999999);
            INSERT INTO jobs(job,review) VALUES('a','r'),('b','r');
            INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES('t','r','running','{}','abc');
            INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome)
                VALUES('impl-a','t',1,'writer','claude:fixture:low','','',9999999999,'running');").unwrap();
        db
    }
    fn event(info: Value) -> Value {
        json!({"session_id":"owner","type":"rate_limit_event","rate_limit_info":info})
    }
    fn shown(db: &Connection) -> Vec<Value> {
        let mut jobs = vec![json!({"job":"a"}), json!({"job":"b"})];
        annotate(db, "r", &mut jobs).unwrap();
        jobs
    }
    #[test]
    fn prewarning_keeps_the_answer_and_terminal_error_preserves_the_window() -> Result<()> {
        let db = db();
        let mut data = json!({"rateLimitType":"five_hour","status":"allowed_warning","resetsAt":1797772200,
            "overageStatus":"rejected","overageDisabledReason":"out_of_credits",
            "unifiedWindows":{"five_hour":{"status":"allowed_warning"},"seven_day":{"status":"allowed"}}});
        claude(&db, "a", "owner", &event(data.clone()))?;
        assert_eq!(shown(&db)[0]["limits"][0]["status"], "warning");
        data["status"] = json!("rejected");
        claude(&db, "a", "owner", &event(data.clone()))?;
        claude(
            &db,
            "a",
            "owner",
            &json!({"type":"assistant","error":"rate_limit","session_id":"owner","api_error_params":{"rate_limit_info":data}}),
        )?;
        let jobs = shown(&db);
        assert!(jobs[1].get("limits").is_none());
        assert_eq!(
            jobs[0]["limits"],
            json!([{"status":"rejected","provider":"claude","window":"five_hour",
            "resets_at":1797772200,"reset_utc":"2026-12-20 13:10 UTC"}])
        );
        Ok(())
    }
    #[test]
    fn separates_windows_and_never_uses_an_unrelated_reset() -> Result<()> {
        let db = db();
        let signal = event(json!({"status":"rejected","rateLimitType":"seven_day",
            "unifiedWindows":{"five_hour":{"status":"allowed_warning","resetsAt":1797772200},
                              "seven_day":{"status":"rejected","resetsAt":1798246800}}}));
        claude(&db, "a", "other", &signal)?;
        claude(
            &db,
            "a",
            "owner",
            &json!({"type":"assistant","session_id":"owner",
            "message":"rate_limit rejected","error":"authentication_failed"}),
        )?;
        assert!(shown(&db)[0].get("limits").is_none());
        claude(&db, "b", "owner", &signal)?;
        let jobs = shown(&db);
        assert_eq!(jobs[1]["limits"][0]["status"], "warning");
        assert_eq!(jobs[1]["limits"][1]["resets_at"], 1798246800_i64);
        assert_eq!(jobs[1]["limits"][1]["status"], "exhausted");
        let error = json!({"type":"assistant","session_id":"owner","error":"rate_limit",
            "api_error_params":{"rate_limit_info":{"status":"rejected","rateLimitType":"private-provider-name","resetsAt":1798246800000_i64}}});
        claude(&db, "a", "owner", &error)?;
        let jobs = shown(&db);
        assert_eq!(jobs[0]["limits"][0]["window"], "usage");
        assert!(jobs[0]["limits"][0]["resets_at"].is_null());
        assert!(!json!(jobs).to_string().contains("private-provider-name"));
        Ok(())
    }
    #[test]
    fn codex_exhaustion_is_separate_from_a_failed_turn() -> Result<()> {
        let db = db();
        let mut event = json!({"method":"account/rateLimits/updated","params":{"rateLimits":{
            "credits":{"hasCredits":false,"balance":"private-balance"},
            "primary":{"usedPercent":89,"windowDurationMins":300},
            "secondary":{"usedPercent":92,"windowDurationMins":10080}}}});
        codex(&db, "b", "o", "t", &event)?;
        assert_eq!(shown(&db)[1]["limits"].as_array().unwrap().len(), 1);
        assert_eq!(shown(&db)[1]["limits"][0]["status"], "warning");
        event["params"]["rateLimits"]["secondary"]["usedPercent"] = json!(100);
        codex(&db, "b", "o", "t", &event)?;
        let failed = json!({"method":"turn/completed","params":{"threadId":"o","turn":{"id":"t",
            "status":"failed","error":{"codexErrorInfo":"usageLimitExceeded","message":"private"}}}});
        codex(&db, "b", "o", "other", &failed)?;
        codex(&db, "b", "other", "t", &failed)?;
        assert_eq!(shown(&db)[1]["limits"][0]["status"], "exhausted");
        codex(&db, "b", "o", "t", &failed)?;
        let jobs = shown(&db);
        assert_eq!(jobs[1]["limits"][0]["status"], "exhausted");
        assert_eq!(jobs[1]["limits"][1]["status"], "rejected");
        assert!(jobs[1]["limits"][1]["resets_at"].is_null());
        assert_eq!(jobs[1]["limits"][0]["window"], "seven_day");
        assert!(!json!(jobs).to_string().contains("private"));
        Ok(())
    }
    #[test]
    fn no_time_from_an_unrelated_warning_or_retryable_error() -> Result<()> {
        let db = db();
        let snapshot = json!({"method":"account/rateLimits/updated","params":{"rateLimits":{
            "primary":{"usedPercent":90,"windowDurationMins":60,"resetsAt":1797772200}}}});
        codex(&db, "a", "o", "t", &snapshot)?;
        let mut err = json!({"method":"error","params":{"threadId":"o","turnId":"t","willRetry":true,
            "error":{"codexErrorInfo":"usageLimitExceeded"}}});
        codex(&db, "a", "o", "t", &err)?;
        assert_eq!(shown(&db)[0]["limits"][0]["status"], "warning");
        err["params"]["willRetry"] = json!(false);
        codex(&db, "a", "o", "t", &err)?;
        let jobs = shown(&db);
        let items = jobs[0]["limits"].as_array().unwrap();
        let rejection = items
            .iter()
            .find(|item| item["status"] == "rejected")
            .unwrap();
        assert!(rejection["resets_at"].is_null());
        assert_eq!(rejection["window"], "usage");
        err["params"]["error"]["codexErrorInfo"] = json!("rateLimitExceeded");
        codex(&db, "b", "o", "t", &err)?;
        assert!(shown(&db)[1].get("limits").is_none());
        Ok(())
    }
    #[test]
    fn included_overage_uses_the_weekly_reset() -> Result<()> {
        let db = db();
        let data = json!({"status":"allowed_warning","rateLimitType":"seven_day_overage_included",
            "resetsAt":1798246800,"unifiedWindows":{
                "five_hour":{"status":"allowed","resetsAt":1797790200},
                "seven_day":{"status":"allowed","resetsAt":1798246800},
                "seven_day_overage_included":{"status":"allowed_warning","resetsAt":1798246800}}});
        claude(&db, "a", "owner", &event(data))?;
        let jobs = shown(&db);
        assert_eq!(jobs[0]["limits"].as_array().unwrap().len(), 1);
        assert_eq!(jobs[0]["limits"][0]["window"], "seven_day_overage_included");
        assert_eq!(jobs[0]["limits"][0]["status"], "warning");
        assert_eq!(jobs[0]["limits"][0]["resets_at"], 1798246800_i64);
        Ok(())
    }
    #[test]
    fn windows_do_not_borrow_resets_or_cross_usage_pools() -> Result<()> {
        let db = db();
        claude(
            &db,
            "a",
            "owner",
            &event(
                json!({"rateLimitType":"seven_day_opus","resetsAt":1797772200,"status":"rejected","isUsingOverage":true}),
            ),
        )?;
        claude(
            &db,
            "a",
            "owner",
            &json!({"type":"assistant","error":"rate_limit","session_id":"owner",
            "api_error_params":{"rate_limit_info":{"rateLimitType":"seven_day","status":"rejected"}}}),
        )?;
        let mut snapshot = json!({"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":"other",
            "primary":{"usedPercent":97,"windowDurationMins":299},"secondary":{"usedPercent":92,"windowDurationMins":10079}}}});
        codex(&db, "b", "s", "t", &snapshot)?;
        let jobs = shown(&db);
        assert!(jobs[1].get("limits").is_none());
        assert_eq!(jobs[0]["limits"][0]["status"], "rejected");
        assert!(jobs[0]["limits"][0]["resets_at"].is_null());
        assert_eq!(jobs[0]["limits"][1]["status"], "exhausted");
        snapshot["params"]["rateLimits"]["limitId"] = json!("codex");
        codex(&db, "b", "s", "t", &snapshot)?;
        assert_eq!(shown(&db)[1]["limits"].as_array().unwrap().len(), 2);
        Ok(())
    }
    #[test]
    fn mentions_remain_part_of_the_current_round() {
        let mut jobs = vec![
            json!({"job":"a","limits":[{"window":"five_hour"}]}),
            json!({"job":"b"}),
            json!({"job":"c","asked_by":"b","limits":[{"window":"seven_day"}]}),
            json!({"job":"d","asked_by":"a"}),
        ];
        assert_eq!(current(&jobs, 2).len(), 2);
        jobs.push(json!({"job":"e"}));
        assert!(current(&jobs, 2).is_empty());
    }
    #[test]
    fn assignment_limits_stay_with_their_ticket() -> Result<()> {
        let db = db();
        claude(
            &db,
            "impl-a",
            "owner",
            &event(json!({"rateLimitType":"overage","status":"rejected"})),
        )?;
        assert!(shown(&db).iter().all(|j| j.get("limits").is_none()));
        assert!(work(&db, "r", "other")?.is_empty());
        let limits = work(&db, "r", "t")?;
        assert_eq!(limits[0]["window"], "credits");
        assert_eq!(limits[0]["role"], "writer");
        assert_eq!(limits[0]["step"], 1);
        Ok(())
    }
}
