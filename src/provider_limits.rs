//! Only render structured provider signals. Never interpret a model's answer.
use serde_json::Value;

pub fn refused(job: &Value) -> bool {
    job["limits"]
        .as_array()
        .is_some_and(|items| items.iter().any(|n| n["status"] == "rejected"))
}

pub fn lines(items: &Value) -> String {
    let mut text = String::new();
    for n in items.as_array().into_iter().flatten() {
        if let Some(role) = n["role"].as_str() {
            text.push_str(&format!("Step {} ({role}) · ", n["step"]));
        } else if let Some(seat) = n["seat"].as_str() {
            text.push_str(&format!("{} · ", seat.to_uppercase()));
        }
        let provider = if n["provider"] == "claude" {
            "Claude"
        } else {
            "Codex"
        };
        let window = match n["window"].as_str() {
            Some("five_hour") => "5-hour limit",
            Some("seven_day") => "weekly limit",
            Some("seven_day_overage_included") => "weekly limit incl. extra usage",
            Some("seven_day_opus") => "Opus weekly limit",
            Some("seven_day_sonnet") => "Sonnet weekly limit",
            Some("other_primary") => "primary limit",
            Some("other_secondary") => "secondary limit",
            Some("credits") => "credits",
            _ => "usage limit",
        };
        let state = match n["status"].as_str() {
            Some("rejected") => "request refused",
            Some("exhausted") => "fully used",
            _ => "warning",
        };
        let reset = n["reset_utc"].as_str().unwrap_or("not reported");
        text.push_str(&format!(
            "{provider} · {window} · {state} · reset {reset}\n"
        ));
    }
    text
}

pub fn report(items: &Value) {
    if items.is_array() {
        eprint!("{}", lines(items));
    }
}
