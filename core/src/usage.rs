//! Allowlist numeric provider counters. Session totals can span resumed turns.
use super::*;

pub(super) fn report(db: &Connection, id: &str) -> Result<Value> {
    let phase: String = db.query_row("SELECT phase FROM reviews WHERE id=?", [id], |r| r.get(0))?;
    ensure!(
        matches!(phase.as_str(), "open" | "decided" | "superseded"),
        "reveal answers first"
    );
    let mut query=db.prepare("SELECT job,seat,provider,model,usage FROM jobs JOIN native_runs USING(job) WHERE review=? ORDER BY jobs.rowid")?;
    let rows=query.query_map([id],|r|{
        let raw=r.get::<_,Option<String>>(4)?.unwrap_or_default();
        let data=serde_json::from_str::<Value>(&raw).unwrap_or_default();
        let provider=r.get::<_,String>(2)?;
        let mut row=json!({"job":r.get::<_,String>(0)?,"seat":r.get::<_,String>(1)?,"model":r.get::<_,String>(3)?,"provider":provider});
        row["counts"]=counters(&provider,&data);
        Ok(row)
    })?;
    Ok(
        json!({"native_turns":rows.collect::<rusqlite::Result<Vec<_>>>()?,"scope":"Provider reports. Session totals may overlap. Null means unavailable."}),
    )
}
pub(super) fn reported(provider: &str, raw: Option<String>) -> bool {
    raw.and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .is_some_and(|data| {
            counters(provider, &data)
                .as_object()
                .is_some_and(|fields| fields.values().any(Value::is_number))
        })
}
fn counters(provider: &str, data: &Value) -> Value {
    let cost = data["total_cost_usd"].as_f64().filter(|v| *v >= 0.);
    if provider == "claude" {
        json!({"input":data["input_tokens"].as_u64(),"output":data["output_tokens"].as_u64(),"cached":data["cache_read_input_tokens"].as_u64(),"cache_write":data["cache_creation_input_tokens"].as_u64(),"reported_usd":cost})
    } else {
        let last = &data["last"];
        json!({"input":last["inputTokens"].as_u64(),"output":last["outputTokens"].as_u64(),"cached":last["cachedInputTokens"].as_u64(),"last_request":last["totalTokens"].as_u64(),"session_total":data["total"]["totalTokens"].as_u64().or_else(||data["total"].as_u64()),"reported_usd":cost})
    }
}
#[test]
fn no_guesses() {
    assert!(!reported("claude", Some("{}".into())));
    assert!(!reported(
        "codex",
        Some(r#"{"last":{"inputTokens":-1}}"#.into())
    ));
    assert!(reported("claude", Some(r#"{"input_tokens":0}"#.into())));
    let v = counters(
        "codex",
        &json!({"total":{"totalTokens":42},"last":{"inputTokens":3},"other":"secret"}),
    );
    assert_eq!(v["session_total"], 42);
    assert_eq!(v["input"], 3);
    assert!(
        v["output"].is_null() && v["reported_usd"].is_null() && !v.to_string().contains("secret")
    );
}
