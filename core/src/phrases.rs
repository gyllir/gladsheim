//! What a plain sentence asks for, read locally. No model, no engine state.
//! Every surface gets the same reading; it decides only how to answer.
use super::*;

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Punctuation inside a sentence makes it more than the bare question.
fn bare(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches([' ', '?', '!', '.']);
    (!text.contains(['?', '!', '.', ',', ';', ':'])).then(|| words(text).join(" "))
}

/// Only a whole closing phrase can end a conversation without another turn.
fn closing(text: &str) -> bool {
    let line = text
        .trim()
        .to_lowercase()
        .replace(":+1:", "👍")
        .replace(":thumbsup:", "👍");
    let decoration = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '.' | '!'
                    | ','
                    | '…'
                    | '❤'
                    | '☺'
                    | '✨'
                    | '✅'
                    | '☀'
                    | '\u{fe0f}'
                    | '\u{200d}'
                    | '\u{1f300}'..='\u{1faff}'
            )
    };
    let phrase = line.trim_matches(decoration);
    if phrase.is_empty() {
        return line.contains('👍');
    }
    matches!(
        phrase
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .as_str(),
        "danke"
            | "danke dir"
            | "danke euch"
            | "vielen dank"
            | "super, danke"
            | "super,danke"
            | "super danke"
            | "passt"
            | "thanks"
            | "thank you"
    )
}

pub(super) fn awaiting_answer(job: &Value) -> bool {
    if job["step_stopped"] == true {
        return false;
    }
    job["answer"].as_str().is_some_and(|answer| {
        job["forseti"] == "step"
            || answer.trim_end().ends_with('?')
            || job["forseti"].is_string()
                && answer
                    .lines()
                    .any(|line| line.starts_with("QUESTION:") || line.starts_with("CLARIFY:"))
    })
}

/// Operator help: how to use Gladsheim itself.
fn usage(text: &str) -> bool {
    if text.chars().count() > 180 {
        return false;
    }
    let all = words(text);
    let now = |s: &str| matches!(s, "jetzt" | "hier");
    let core = match all.split_last() {
        Some((last, rest)) if now(last) => rest,
        _ => &all[..],
    };
    let line = core.join(" ");
    if ["was kann", "wie funktioniert"].iter().any(|start| {
        ["gladsheim", "die nightly"]
            .iter()
            .any(|what| line == format!("{start} {what}"))
    }) {
        return true;
    }
    let named = all.iter().any(|w| w == "gladsheim" || w == "nightly");
    named
        && [
            "wie ich damit umgehe",
            "wie ich jetzt damit umgehe",
            "wie benutze ich das",
            "wie benutze ich es",
            "wie benutze ich gladsheim",
            "wie bediene ich das",
            "wie bediene ich es",
            "wie bediene ich gladsheim",
            "wie nutze ich das",
            "wie nutze ich es",
            "wie nutze ich gladsheim",
        ]
        .iter()
        .any(|end| line == *end || line.ends_with(&format!(" {end}")))
}

/// A whole question about which projects are available, never one about code.
fn inventory(text: &str) -> bool {
    let Some(line) = bare(text) else { return false };
    let strip = |s: &str, options: &[&str]| -> Option<String> {
        options.iter().find_map(|o| {
            s.strip_prefix(o)
                .filter(|rest| rest.starts_with(' '))
                .map(|rest| rest.trim_start().to_owned())
        })
    };
    const NOUNS: &[&str] = &[
        "repositories",
        "repository",
        "repos",
        "repo",
        "projekte",
        "projects",
        "quellen",
    ];
    if let Some(rest) = strip(&line, &["welche"]) {
        let rest = strip(&rest, &["git"]).unwrap_or(rest);
        let rest = rest.strip_prefix("git").unwrap_or(&rest).to_owned();
        let Some(rest) = strip(&rest, NOUNS) else {
            return false;
        };
        if let Some(rest) = strip(&rest, &["sind"]) {
            let rest = strip(&rest, &["hier", "in diesem kanal"]).unwrap_or(rest);
            return matches!(
                rest.as_str(),
                "freigegeben" | "verfügbar" | "verfuegbar" | "eingerichtet"
            );
        }
        return matches!(
            rest.as_str(),
            "gibt es hier"
                | "gibt es in diesem kanal"
                | "könnt ihr sehen"
                | "koennt ihr sehen"
                | "könnt ihr hier sehen"
                | "koennt ihr hier sehen"
        );
    }
    strip(&line, &["which", "what"])
        .and_then(|rest| strip(&rest, NOUNS))
        .and_then(|rest| strip(&rest, &["are"]))
        .is_some_and(|rest| {
            matches!(
                rest.strip_suffix(" here").unwrap_or(&rest),
                "available" | "allowed" | "enabled"
            )
        })
}

/// "Was heißt das?" right after a notice asks about the notice.
fn why(text: &str) -> bool {
    bare(text).is_some_and(|line| {
        matches!(
            line.strip_prefix("und ")
                .or_else(|| line.strip_prefix("and "))
                .unwrap_or(&line),
            "what does that mean"
                | "what does this mean"
                | "why"
                | "das heißt"
                | "das heisst"
                | "was bedeutet das"
                | "was heißt das"
                | "was heisst das"
                | "warum"
        )
    })
}

/// `adopt`, `handover` or a near miss as the command word of a short message:
/// a typo there must never become an assignment. `?` names the near miss.
pub fn git_word(text: &str) -> Option<&'static str> {
    const GIT: [&str; 2] = ["adopt", "handover"];
    // A commit message after `|` does not make the command longer.
    let w: Vec<&str> = text.split('|').next()?.split_whitespace().collect();
    let first = w.first()?.to_lowercase();
    if let Some(known) = GIT.iter().find(|g| **g == first) {
        return Some(known);
    }
    // ponytail: one wrong, missing or extra letter, or swapped letters.
    let near = |g: &str| {
        let sorted = |s: &str| {
            let mut c: Vec<char> = s.chars().collect();
            c.sort();
            c
        };
        let (a, b): (Vec<char>, Vec<char>) = (first.chars().collect(), g.chars().collect());
        let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let tail = |a: &[char], b: &[char]| {
            a.iter()
                .rev()
                .zip(b.iter().rev())
                .take_while(|(x, y)| x == y)
                .count()
        };
        let rest = a.len().max(b.len()) - head;
        a.len().abs_diff(b.len()) <= 1 && rest <= 1 + tail(&a[head..], &b[head..])
            || sorted(&first) == sorted(g)
    };
    (w.len() <= 3 && GIT.iter().any(|g| near(g))).then_some("?")
}

/// The text without its GitHub links: the question that came with them.
fn without_links(text: &str) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|part| {
            let word = part.trim_end();
            let at = word.to_ascii_lowercase().find("https://github.com/");
            match at {
                Some(at) => {
                    let tail = &word[at..];
                    let end = tail.find(['<', '>']).unwrap_or(tail.len());
                    let (before, after) = (&word[..at], &tail[end..]);
                    // "<URL>" is one link.
                    let (before, after) = before
                        .strip_suffix('<')
                        .zip(after.strip_prefix('>'))
                        .unwrap_or((before, after));
                    format!("{before}{after}{}", &part[word.len()..])
                }
                None => part.to_owned(),
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// "Stelle den beiden … zur Verfügung" selects a source and asks nothing yet.
fn provide(rest: &str) -> bool {
    bare(&rest.replacen(',', " ", 1)).is_some_and(|line| {
        let line = line.strip_prefix("gladsheim ").unwrap_or(&line);
        let line = ["stelle ", "stell "]
            .iter()
            .find_map(|p| line.strip_prefix(p))
            .unwrap_or("");
        matches!(
            line.strip_prefix("den ").unwrap_or(line),
            "beiden zur verfügung" | "beiden zur verfuegung"
        )
    })
}

pub fn read(text: &str) -> Value {
    let links = sources::github_links(text);
    let rest = without_links(text);
    json!({
        "closing": closing(text),
        "intent": work::intent(text),
        "visibility": work::visibility_question(text),
        "inventory": inventory(text),
        "usage": usage(text),
        "why": why(text),
        "provide": !links.is_empty() && provide(&rest),
        "links": links,
        "rest": rest,
        "git": git_word(text),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leave_answers_to_the_owner() {
        assert!(awaiting_answer(&json!({"answer":"Which one?"})));
        assert!(awaiting_answer(
            &json!({"forseti":"step","answer":"Choose one."})
        ));
        assert!(!awaiting_answer(
            &json!({"forseti":"step","answer":"Choose one.","step_stopped":true})
        ));
        assert!(!awaiting_answer(&json!({"answer":"Done."})));
    }
    #[test]
    fn plain_sentences() {
        for (text, key, want) in [
            ("Danke", "closing", true),
            ("Danke dir! 😊", "closing", true),
            ("Super, danke", "closing", true),
            ("passt.", "closing", true),
            ("Thanks!", "closing", true),
            ("👍🏽", "closing", true),
            ("Danke! :+1:", "closing", true),
            ("😊", "closing", false),
            ("Danke, und was ist mit X?", "closing", false),
            ("Passt das?", "closing", false),
            ("!glad next Danke", "closing", false),
            ("Welche Repos sind hier freigegeben?", "inventory", true),
            (
                "welche Git-Repos gibt es in diesem Kanal",
                "inventory",
                true,
            ),
            (
                "Welche Repositories könnt ihr hier sehen?",
                "inventory",
                true,
            ),
            ("Which projects are available here?", "inventory", true),
            (
                "Welche Repos sind hier freigegeben und weshalb?",
                "inventory",
                false,
            ),
            ("Welche Quellen nennt der Code?", "inventory", false),
            ("Was kann Gladsheim hier?", "usage", true),
            (
                "Schön, die Nightly läuft. Weiß ich, wie ich damit umgehe?",
                "usage",
                true,
            ),
            (
                "Gladsheim ist neu, wie benutze ich das jetzt?",
                "usage",
                true,
            ),
            ("Wie funktioniert Kubernetes?", "usage", false),
            ("Wie nutze ich das?", "usage", false),
            ("Und was heißt das?", "why", true),
            ("Warum", "why", true),
            ("What does that mean?", "why", true),
            ("And why?", "why", true),
            ("Why is the banana bent?", "why", false),
            ("Warum ist die Banane krumm?", "why", false),
        ] {
            assert_eq!(read(text)[key], want, "{text}");
        }
    }
    #[test]
    fn links_and_their_question() {
        assert_eq!(read("Khttps://github.com/org/demo")["rest"], "K");
        let r = read("Stelle https://github.com/Org/Demo/pull/3 den beiden zur Verfügung.");
        assert_eq!(r["links"], json!(["org/demo"]));
        assert_eq!(r["provide"], true);
        let r = read("<https://github.com/org/demo> Läuft der Installer?");
        assert_eq!(r["rest"], "Läuft der Installer?");
        assert_eq!(r["provide"], false);
        assert_eq!(read("Stelle den beiden zur Verfügung")["provide"], false);
        let r = read("https://github.com/org/demo Does the parser preserve <EOF>");
        assert_eq!(r["rest"], "Does the parser preserve <EOF>");
        let r = read("a https://github.com/org/one\nb https://github.com/org/two");
        assert_eq!(r["rest"], "a \nb");
        assert_eq!(r["links"], json!(["org/one", "org/two"]));
    }
    #[test]
    fn a_typo_is_no_assignment() {
        for (text, want) in [
            ("adopt", Some("adopt")),
            ("Handover origin", Some("handover")),
            ("adpot", Some("?")),
            ("adpot | fix the parser for good", Some("?")),
            ("adot x", Some("?")),
            ("adoptt", Some("?")),
            ("handovr", Some("?")),
            ("hanodver", Some("?")),
            ("adapt the installer to musl", None),
            ("adapter", None),
            ("Codex baut", None),
            ("", None),
        ] {
            assert_eq!(git_word(text), want, "{text}");
        }
    }
}
