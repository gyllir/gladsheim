//! What a started client is doing right now, for surfaces that show a running turn.
//! It is a sign of life, never evidence: nothing is stored and no decision reads it.
// ponytail: in the engine's memory, like participants::hear. A restart ends the clients too.
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::Instant,
};

struct Seen {
    steps: u32,
    last: String,
    at: Instant,
    item: String,
    partial: VecDeque<char>,
    marker: Option<usize>,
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
fn update(job: &str, change: impl FnOnce(&mut Seen)) {
    if let Ok(mut all) = RUNNING.lock() {
        let map = all.get_or_insert_default();
        let seen = match map.get_mut(job) {
            Some(seen) => seen,
            None => map.entry(job.into()).or_insert_with(|| Seen {
                steps: 0,
                last: String::new(),
                at: Instant::now(),
                item: String::new(),
                partial: VecDeque::new(),
                marker: Some(0),
            }),
        };
        change(seen);
        seen.at = Instant::now();
    }
}

pub fn step(job: &str, what: &str) {
    let last = line(what);
    update(job, |seen| {
        // Thinking twice in a row is one step.
        if seen.last != last {
            seen.steps += 1;
            seen.last = last;
        }
    });
}

pub const NOTE_CHANGE: &str = "NOTE-CHANGE-";

/// Keep a rolling tail. A new text block replaces any remark before a tool call.
pub fn partial(job: &str, item: &str, text: &str, start: bool) {
    update(job, |seen| {
        // Change blocks end the public part of the answer. Keep this state
        // even after the marker would have left the rolling tail.
        if seen.marker == Some(NOTE_CHANGE.len()) {
            return;
        }
        if start || seen.item != item {
            seen.marker = Some(0);
            seen.partial.clear();
            item.clone_into(&mut seen.item);
        }
        if seen.steps == 0 && !text.is_empty() {
            seen.steps = 1;
            seen.last = "Writing".into();
        }
        for c in text.chars().filter(|c| *c == '\n' || !c.is_control()) {
            if let Some(n) = seen.marker {
                if NOTE_CHANGE[n..].starts_with(c) {
                    seen.marker = Some(n + 1);
                    if n + 1 == NOTE_CHANGE.len() {
                        break;
                    }
                    continue;
                }
                seen.partial.extend(NOTE_CHANGE[..n].chars());
            }
            seen.marker = (c == '\n').then_some(0);
            while seen.partial.len() >= 4000 {
                seen.partial.pop_front();
            }
            seen.partial.push_back(c);
        }
    });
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
pub(super) fn view(job: &str, public: bool, live: bool) -> Value {
    let Ok(all) = RUNNING.lock() else {
        return Value::Null;
    };
    all.as_ref()
        .and_then(|all| all.get(job))
        .filter(|s| s.steps > 0)
        .map_or(Value::Null, |s| {
            let mut v = json!({"steps":s.steps,"quiet":s.at.elapsed().as_secs()});
            if public {
                v["last"] = json!(s.last);
                if live && !s.partial.is_empty() {
                    v["partial"] = json!(s.partial.iter().collect::<String>());
                }
            }
            v
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_line_per_step_and_hidden_while_blind() {
        assert!(view("p", true, true).is_null());
        step("p", "Thinking");
        step("p", "Thinking");
        step("p", &format!("rg \x1b[2J a\nb {}", "x".repeat(200)));
        let seen = view("p", true, true);
        assert_eq!(seen["steps"], 2);
        let last = seen["last"].as_str().unwrap();
        assert!(last.starts_with("rg [2J a b xx") && last.chars().count() == 80);
        assert!(view("p", false, true)["last"].is_null());
        end("p");
        assert!(view("p", true, true).is_null());
    }

    #[test]
    fn notebook_changes_stay_private() {
        partial("notes", "item", "Public answer\nNOTE-CH", true);
        assert_eq!(view("notes", true, true)["partial"], "Public answer\n");
        partial("notes", "item", "ANGE-nonce private.md\n", false);
        partial("notes", "item", &"private".repeat(900), false);
        assert_eq!(view("notes", true, true)["partial"], "Public answer\n");
        partial("notes", "item", "\nEND-NOTE-CHANGE-nonce", false);
        assert_eq!(view("notes", true, true)["partial"], "Public answer\n");
        end("notes");
    }

    #[test]
    fn only_the_current_text_is_visible_to_the_owner() {
        partial("tail", "old", "remark", false);
        partial("tail", "new", "a\x1b\r\n\tß", false);
        assert_eq!(view("tail", true, true)["partial"], "a\nß");
        partial("tail", "new", "start", true);
        assert_eq!(view("tail", true, true)["partial"], "start");
        for _ in 0..8000 {
            partial("tail", "new", "🌍", false);
        }
        assert_eq!(view("tail", true, true)["partial"], "🌍".repeat(4000));
        assert_eq!(view("tail", true, true)["steps"], 1);
        assert!(view("tail", false, true).get("partial").is_none());
        assert!(view("tail", true, false).get("partial").is_none());
        end("tail");
        assert!(view("tail", true, true).is_null());
    }
}
