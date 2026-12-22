//! Allowlist provider counters and reported model names. Session totals can span resumed turns.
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
        models(&mut row,&data);
        Ok(row)
    })?;
    Ok(
        json!({"native_turns":rows.collect::<rusqlite::Result<Vec<_>>>()?,"scope":"Provider reports. Session totals may overlap. Null means unavailable."}),
    )
}
fn family(model: &str) -> Option<&str> {
    model
        .split(['-', '.', '_'])
        .find(|s| matches!(*s, "sonnet" | "opus" | "haiku" | "fable"))
}

/// The models that wrote the replies. The initial selection is only a fallback.
pub fn models(run: &mut Value, data: &Value) {
    let Some(requested) = run["model"]
        .as_str()
        .filter(|_| run["provider"] == "claude")
    else {
        return;
    };
    let valid = |m: &&str| defaults::validate_profile("claude", m, "low").is_ok();
    let init = data["init_model"].as_str().filter(valid);
    let mut used: Vec<_> = data["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(valid)
        .collect();
    if used.is_empty() {
        used.extend(init);
    }
    if used.is_empty() {
        return;
    }
    let different = used != [requested];
    let mismatch = family(requested)
        .is_some_and(|want| used.iter().filter_map(|m| family(m)).any(|got| got != want));
    if different {
        let warning = if mismatch {
            "Warning: different model family · "
        } else {
            ""
        };
        run["model_note"] = json!(format!("{warning}answered by {}", used.join(", ")));
    }
    run["family_mismatch"] = json!(mismatch);
    run["models"] = json!(used);
    if let Some(model) = init {
        run["init_model"] = json!(model);
    }
}

#[test]
fn distinguish_aliases_and_families() {
    let show = |data: Value| {
        let mut run = json!({"provider":"claude","model":"sonnet"});
        models(&mut run, &data);
        run
    };
    assert!(show(json!({}))["model_note"].is_null());
    assert!(show(json!({"init_model":"sonnet"}))["model_note"].is_null());
    let alias = show(json!({"init_model":"claude-sonnet-5-6"}));
    assert_eq!(alias["model_note"], "answered by claude-sonnet-5-6");
    assert_eq!(alias["family_mismatch"], false);
    let mixed = show(
        json!({"init_model":"sonnet","models":["claude-3-opus","claude-sonnet-5-6","bad\nname"]}),
    );
    assert_eq!(mixed["family_mismatch"], true);
    assert_eq!(mixed["models"].as_array().unwrap().len(), 2);
    assert_eq!(mixed["init_model"], "sonnet");
}

pub(super) fn reported(provider: &str, data: &Value) -> bool {
    counters(provider, data)
        .as_object()
        .is_some_and(|fields| fields.values().any(Value::is_number))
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
    assert!(!reported("claude", &json!({})));
    assert!(!reported("codex", &json!({"last":{"inputTokens":-1}})));
    assert!(reported("claude", &json!({"input_tokens":0})));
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
