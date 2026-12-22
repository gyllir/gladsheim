//! What a started client is doing right now, for surfaces that show a running turn.
//! It is a sign of life, never evidence: nothing is stored and no decision reads it.
// ponytail: in the engine's memory, like participants::hear. A restart ends the clients too.
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Mutex, time::Instant};

struct Seen {
    steps: u32,
    last: String,
    at: Instant,
}
static RUNNING: Mutex<Option<HashMap<String, Seen>>> = Mutex::new(None);

/// One line without control characters. Clients name files and commands freely.
fn line(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= 80 {
        return flat;
    }
    flat.chars().take(79).chain(['…']).collect()
}
pub fn step(job: &str, what: &str) {
    let last = line(what);
    if let Ok(mut all) = RUNNING.lock() {
        let seen = all
            .get_or_insert_default()
            .entry(job.into())
            .or_insert(Seen {
                steps: 0,
                last: String::new(),
                at: Instant::now(),
            });
        // Thinking twice in a row is one step.
        if seen.last != last {
            seen.steps += 1;
            seen.last = last;
        }
        seen.at = Instant::now();
    }
}
pub fn end(job: &str) {
    if let Ok(mut all) = RUNNING.lock()
        && let Some(all) = all.as_mut()
    {
        all.remove(job);
    }
}
/// Null when nothing is known. Before a reveal only the count is shown: file
/// names and search terms already hint at the opinion.
pub(super) fn view(job: &str, public: bool) -> Value {
    let Ok(all) = RUNNING.lock() else {
        return Value::Null;
    };
    all.as_ref()
        .and_then(|all| all.get(job))
        .map_or(Value::Null, |s| {
            let mut v = json!({"steps":s.steps,"quiet":s.at.elapsed().as_secs()});
            if public {
                v["last"] = json!(s.last);
            }
            v
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_line_per_step_and_hidden_while_blind() {
        assert!(view("p", true).is_null());
        step("p", "Thinking");
        step("p", "Thinking");
        step("p", &format!("rg \x1b[2J a\nb {}", "x".repeat(200)));
        let seen = view("p", true);
        assert_eq!(seen["steps"], 2);
        let last = seen["last"].as_str().unwrap();
        assert!(last.starts_with("rg [2J a b xx") && last.chars().count() == 80);
        assert!(view("p", false)["last"].is_null());
        end("p");
        assert!(view("p", true).is_null());
    }
}
