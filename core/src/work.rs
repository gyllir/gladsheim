//! Prepare an explicit assignment. No shell command is parsed from a conversation.
use super::{event, state};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug, clap::Subcommand, Serialize, Deserialize)]
pub enum Command {
    /// Start a draft from the room decision. Use --direct for an independent correction.
    Plan {
        instruction: String,
        #[arg(long)]
        direct: bool,
    },
    /// Correct one field of a draft.
    Set {
        field: String,
        value: String,
        #[arg(long)]
        expected: Option<String>,
    },
    /// Authorize precisely the displayed plan, including all listed handovers.
    Approve { stamp: String },
    /// Withdraw this draft or queued assignment.
    Cancel { stamp: String },
    /// Pause future handovers. A running provider may still finish.
    Pause,
    /// Resume a paused handover, preserving the original deadline.
    Resume,
    /// Record the owner's acceptance of an unchanged, independently reviewed local commit.
    Accept { revision: String, stamp: String },
    /// List earlier assignments and decisions, without provider session identifiers.
    History,
    /// Show the current plan and what is missing.
    Status,
}

/// What the client of a running assignment is doing right now, null if unknown.
pub(super) fn running(db: &Connection, id: &str) -> Result<Value> {
    use rusqlite::OptionalExtension;
    let job: Option<String> = db
        .query_row(
            "SELECT job FROM work_steps JOIN work_orders USING(ticket)
             WHERE review=? AND outcome='running' ORDER BY work_steps.rowid DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(job.map_or(Value::Null, |job| crate::progress::view(&job, true)))
}

pub fn digest(plan: &Value) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(plan)?)))
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn clean(value: &str) -> Result<()> {
    ensure!(
        !value.trim().is_empty()
            && value.len() <= 4096
            && !value.chars().any(|c| c.is_control() && c != '\n'),
        "use 1–4096 bytes of text"
    );
    Ok(())
}
fn source(view: &Value) -> Value {
    let mut choices = serde_json::Map::new();
    if let Some(decision) = view["decision"].as_str() {
        choices.insert("decision".into(), json!(decision));
    }
    for p in view["points"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["status"] == "confirmed")
    {
        choices.insert(
            format!("p{}", p["number"]),
            json!(format!(
                "{} · {}",
                text(&p["question"]),
                text(
                    &p["decisions"]
                        .as_array()
                        .and_then(|d| d.last())
                        .unwrap_or(&Value::Null)["evidence"]
                )
            )),
        );
    }
    json!(choices)
}
fn named(view: &Value) -> Vec<(String, String, String)> {
    view["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let seat = text(&p["seat"]);
            let profile = view["jobs"]
                .as_array()
                .into_iter()
                .flatten()
                .rev()
                .find(|j| j["seat"] == seat && j["native"]["state"] == "done")
                .map(|j| {
                    let n = &j["native"];
                    format!(
                        "{}:{}:{}",
                        text(&n["provider"]),
                        text(&n["model"]),
                        text(&n["effort"])
                    )
                })
                .unwrap_or_default();
            (seat.to_string(), text(&p["label"]).to_lowercase(), profile)
        })
        .collect()
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Write,
    Review,
}
// ponytail: explicit word forms for German and English; extend when a phrase is missed.
const WRITE: &[&str] = &[
    "implementier",
    "bau",
    "schreib",
    "korrigier",
    "entwickel",
    "programmier",
    "implementiere",
    "implementierst",
    "implementiert",
    "implementieren",
    "implement",
    "implements",
    "implementing",
    "implemented",
    "umsetzen",
    "umgesetzt",
    "baue",
    "baust",
    "baut",
    "bauen",
    "gebaut",
    "schreibe",
    "schreibst",
    "schreibt",
    "schreiben",
    "geschrieben",
    "programmiere",
    "programmiert",
    "programmieren",
    "korrigiere",
    "korrigierst",
    "korrigiert",
    "korrigieren",
    "fixe",
    "fixt",
    "fixen",
    "gefixt",
    "behebe",
    "behebt",
    "beheben",
    "behoben",
    "entwickle",
    "entwickelt",
    "entwickeln",
    "build",
    "builds",
    "built",
    "write",
    "writes",
    "wrote",
    "written",
    "fix",
    "fixes",
    "fixed",
];
const REVIEW: &[&str] = &[
    "prüf",
    "pruef",
    "kontrollier",
    "verifizier",
    "review",
    "reviews",
    "reviewt",
    "reviewst",
    "reviewe",
    "reviewen",
    "reviewed",
    "reviewing",
    "prüfe",
    "prüfst",
    "prüft",
    "prüfen",
    "geprüft",
    "pruefe",
    "prueft",
    "pruefen",
    "geprueft",
    "checke",
    "checkt",
    "checken",
    "gecheckt",
    "check",
    "checks",
    "kontrolliere",
    "kontrolliert",
    "kontrollieren",
    "begutachte",
    "begutachtet",
    "begutachten",
    "gegenlesen",
    "liest",
    "teste",
    "testet",
    "testen",
    "getestet",
    "test",
    "tests",
    "tested",
    "verify",
    "verifies",
    "verified",
    "verifiziere",
    "verifiziert",
    "verifizieren",
];
const ARTICLES: &[&str] = &[
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "eines", "the", "a",
    "an", "this", "that", "your", "my", "his", "her", "deinen", "deine", "seinen", "seine",
    "meinen", "meine", "unseren", "unsere", "diesen", "diese", "von", "of",
];
/// Role of the word at `i`. "setzt ... um" counts as implementing; a word after an
/// article is a noun ("den Fix", "the review").
fn role(w: &[String], i: usize) -> Option<Role> {
    let word = w[i].as_str();
    // Only words that are also nouns; "das umsetzen" stays a verb.
    let noun = matches!(
        word,
        "fix"
            | "fixes"
            | "test"
            | "tests"
            | "review"
            | "reviews"
            | "check"
            | "checks"
            | "build"
            | "builds"
    );
    if noun && i > 0 && ARTICLES.contains(&w[i - 1].as_str()) {
        return None;
    }
    // "gut im Implementieren", "beim Reviewen": a nominalized verb, no assignment.
    if i > 0 && ["im", "beim", "zum", "fürs", "at", "in"].contains(&w[i - 1].as_str()) {
        return None;
    }
    if matches!(word, "setz" | "setze" | "setzt" | "setzen")
        && w[i + 1..].iter().take(5).any(|x| x == "um")
    {
        return Some(Role::Write);
    }
    if WRITE.contains(&word) {
        Some(Role::Write)
    } else if REVIEW.contains(&word) {
        Some(Role::Review)
    } else {
        None
    }
}
fn words(phrase: &str) -> Vec<String> {
    phrase
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}
const MODELS: &[&str] = &["claude", "codex"];
/// A question about what the participants can see or access, answered locally
/// from the material without a model turn ("Seht ihr den Code?", "Do you have the repo?").
pub fn visibility_question(phrase: &str) -> bool {
    let w = words(phrase);
    // ponytail: word lists, extend when a phrase is missed.
    const SEES: &[&str] = &[
        "seht", "sieht", "sehen", "siehst", "seh", "lesen", "lest", "liest", "kennt", "kennst",
        "zugriff", "zugang", "see", "read", "access", "visible", "sichtbar",
    ];
    const OBJECTS: &[&str] = &[
        "code",
        "repo",
        "repos",
        "repository",
        "datei",
        "dateien",
        "file",
        "files",
        "projekt",
        "projekte",
        "project",
        "checkout",
        "quellen",
        "quelle",
        "sources",
        "source",
        "vault",
        "wissensspeicher",
        "notizen",
        "commit",
        "branch",
    ];
    // Everything a pure access question may contain besides seeing and the object.
    const FILLER: &[&str] = &[
        "ihr",
        "du",
        "you",
        "sie",
        "wir",
        "euch",
        "the",
        "a",
        "an",
        "den",
        "die",
        "das",
        "der",
        "dem",
        "des",
        "ein",
        "eine",
        "einen",
        "im",
        "in",
        "auf",
        "zum",
        "zur",
        "to",
        "on",
        "at",
        "of",
        "von",
        "aus",
        "für",
        "for",
        "both",
        "beide",
        "alle",
        "all",
        "auch",
        "schon",
        "eigentlich",
        "überhaupt",
        "denn",
        "mal",
        "bitte",
        "please",
        "welche",
        "welchen",
        "welcher",
        "which",
        "könnt",
        "kannst",
        "können",
        "can",
        "could",
        "habt",
        "hast",
        "haben",
        "have",
        "do",
        "seid",
        "are",
        "ist",
        "sind",
        "dieses",
        "diesen",
        "diese",
        "this",
        "these",
        "that",
        "unser",
        "unseren",
        "unsere",
        "our",
        "my",
        "mein",
        "meinen",
        "meine",
        "your",
        "eure",
        "euren",
        "jetzt",
        "now",
        "hier",
        "here",
        "noch",
        "already",
        "wirklich",
        "really",
        "gerade",
    ];
    let object = |x: &str| {
        OBJECTS
            .iter()
            .any(|o| x == *o || (o.len() >= 4 && x.ends_with(o)))
            // "Fehlercode", "exitcode": about a value, not the source.
            && !["fehler", "error", "exit", "status", "return", "rück"].iter().any(|p| x.starts_with(p))
    };
    let sees = w.iter().any(|x| SEES.contains(&x.as_str()));
    // "habt ihr", "do you have": possession asked of the participants, never "has the code changed".
    let holds = w.windows(2).any(|p| {
        matches!(
            (p[0].as_str(), p[1].as_str()),
            ("habt", "ihr") | ("hast", "du") | ("you", "have") | ("have", "you") | ("ihr", "habt")
        )
    });
    // Any other word ("Risiko", "Anmerkungen", "race condition") makes it a question
    // about the content, which goes to the models. A name after "von"/"of" may qualify the object.
    let pure = w.iter().enumerate().all(|(i, x)| {
        SEES.contains(&x.as_str())
            || FILLER.contains(&x.as_str())
            || object(x)
            || i > 0 && ["von", "of", "from", "aus"].contains(&w[i - 1].as_str())
    });
    phrase.trim_end().ends_with('?')
        && (sees || holds)
        && w.iter().any(|x| object(x))
        && pure
        && w.len() <= 16
}
/// A statement asking one named model to implement and one to review, in any order.
/// Questions and sentences without a model name are not.
pub fn intent(phrase: &str) -> bool {
    let w = words(phrase);
    let question = phrase.contains('?')
        || w.first().is_some_and(|f| {
            [
                "wie", "wer", "was", "wann", "warum", "wieso", "how", "who", "why", "what",
            ]
            .contains(&f.as_str())
        });
    // ponytail: past forms by list; implementiert/korrigiert count as past only next to an auxiliary.
    const PAST: &[&str] = &[
        "behoben",
        "getestet",
        "geprüft",
        "geprueft",
        "gebaut",
        "geschrieben",
        "gefixt",
        "gecheckt",
        "umgesetzt",
        "implementiert",
        "korrigiert",
        "programmiert",
        "reviewt",
        "fixed",
        "tested",
        "reviewed",
        "built",
        "written",
        "wrote",
        "implemented",
        "verified",
        "checked",
    ];
    const AUXILIARY: &[&str] = &[
        "hat",
        "haben",
        "hatte",
        "hatten",
        "has",
        "had",
        "did",
        "was",
        "were",
        "gestern",
        "yesterday",
    ];
    // English preterite reports without an auxiliary ("Claude fixed it and Codex tested it").
    const PRETERITE: &[&str] = &[
        "fixed",
        "tested",
        "reviewed",
        "built",
        "wrote",
        "implemented",
        "verified",
        "checked",
    ];
    // A clause about what comes first ("nachdem Codex es implementiert hat") still assigns.
    const SEQUENCE: &[&str] = &[
        "nachdem", "sobald", "wenn", "bevor", "after", "once", "when", "before", "until", "bis",
    ];
    // Judge each clause on its own: a report or a remark next to an assignment
    // neither makes nor breaks it ("…, das hat Zeit bis morgen").
    let mut named = Vec::new();
    let mut roles = Vec::new();
    for part in phrase.split([',', ';', ':', '.', '!']) {
        let words = words(part);
        for clause in
            words.split(|x| ["und", "and", "aber", "but", "while", "während"].contains(&x.as_str()))
        {
            let Some(first) = clause.first() else {
                continue;
            };
            // "Ich teste Claude", "we tested Codex": the speaker acts, no assignment.
            // "implementiert gern", "prefers to review": a preference, no assignment.
            if ["ich", "wir", "i", "we"].contains(&first.as_str())
                || clause.iter().any(|x| {
                    ["gern", "gerne", "lieber", "likes", "prefers", "enjoys"].contains(&x.as_str())
                })
            {
                continue;
            }
            let found: Vec<(usize, Role)> = (0..clause.len())
                .filter_map(|i| role(clause, i).map(|r| (i, r)))
                .collect();
            let verbs: Vec<&str> = found.iter().map(|(i, _)| clause[*i].as_str()).collect();
            let report = !SEQUENCE.contains(&first.as_str())
                && !verbs.is_empty()
                && ((clause.iter().any(|x| AUXILIARY.contains(&x.as_str()))
                    && verbs.iter().all(|v| PAST.contains(v)))
                    || verbs.iter().all(|v| PRETERITE.contains(v)));
            if report {
                continue;
            }
            named.extend(
                clause
                    .iter()
                    .filter(|x| MODELS.contains(&x.as_str()))
                    .cloned(),
            );
            roles.extend(found.into_iter().map(|(_, r)| r));
        }
    }
    !question
        // Both models named in assigning clauses: one sentence assigns writer and reviewer.
        && MODELS.iter().all(|m| named.iter().any(|x| x == m))
        && roles.contains(&Role::Write)
        && roles.contains(&Role::Review)
}
/// Each named model takes the role of the nearest verb, ties go to the verb after the name.
/// Returns [writer, reviewer] or empty strings when the sentence is ambiguous.
fn infer(view: &Value, phrase: &str) -> [String; 2] {
    let profiles = named(view);
    let w = words(phrase);
    let verbs: Vec<(usize, Role)> = (0..w.len())
        .filter_map(|i| role(&w, i).map(|r| (i, r)))
        .collect();
    let mut chosen: [Vec<String>; 2] = Default::default();
    for (i, word) in w.iter().enumerate() {
        let candidates: Vec<_> = profiles
            .iter()
            .filter(|(_, name, profile)| {
                !profile.is_empty() && (name == word || profile.starts_with(&format!("{word}:")))
            })
            .collect();
        if candidates.len() > 1 {
            return Default::default();
        }
        let Some((_, _, profile)) = candidates.first() else {
            continue;
        };
        // The verb of the name's own clause: after the name up to the next name,
        // else the closest one before it. Far verbs are no reliable assignment: ask instead.
        let is_name = |k: usize| {
            profiles.iter().any(|(_, n, p)| {
                !p.is_empty() && (n == &w[k] || p.starts_with(&format!("{}:", w[k])))
            })
        };
        let next_name = (i + 1..w.len()).find(|&k| is_name(k)).unwrap_or(w.len());
        let nearest = verbs
            .iter()
            .find(|(at, _)| *at > i && *at < next_name && at - i <= 6)
            .or_else(|| verbs.iter().rev().find(|(at, _)| *at < i && i - at <= 4))
            .map(|(_, r)| *r);
        let slot = match nearest {
            Some(Role::Write) => 0,
            Some(Role::Review) => 1,
            None => return Default::default(),
        };
        if !chosen[slot].contains(profile) {
            chosen[slot].push(profile.clone());
        }
    }
    match chosen {
        [ref a, ref b] if a.len() == 1 && b.len() == 1 && a[0] != b[0] => {
            [a[0].clone(), b[0].clone()]
        }
        _ => Default::default(),
    }
}
// Offer only seats backed by a completed native turn in this room.
// A caller can pass the exact profile it displayed to avoid selecting a newer one.
fn seat_profiles(view: &Value) -> std::collections::BTreeMap<String, String> {
    named(view)
        .into_iter()
        .filter(|(seat, _, spec)| {
            crate::participants::SEATS.contains(&seat.as_str())
                && crate::defaults::parse_profile(spec).is_ok()
        })
        .map(|(seat, _, spec)| (seat, spec))
        .collect()
}
fn profile(view: &Value, input: &str) -> Result<String> {
    let seat = input.to_ascii_lowercase();
    if crate::participants::SEATS.contains(&seat.as_str()) {
        return seat_profiles(view)
            .remove(&seat)
            .context("choose a seat with a completed native reply");
    }
    if input.contains(':') {
        crate::defaults::parse_profile(input)?;
        return Ok(input.to_owned());
    }
    let options: Vec<_> = named(view)
        .into_iter()
        .filter(|(seat, label, p)| {
            !p.is_empty()
                && (seat == input || label == input || p.starts_with(&format!("{input}:")))
        })
        .collect();
    if let [choice] = options.as_slice() {
        return Ok(choice.2.clone());
    }
    bail!("choose one seat or an explicit provider:model:effort")
}
fn choose(plan: &mut Value, reference: &str) -> Result<()> {
    let selected = plan["choices"][reference]
        .as_str()
        .context("choose decision or a listed point")?
        .to_owned();
    plan["reference"] = json!(reference);
    plan["task"] = json!(selected);
    Ok(())
}
fn plan(view: &Value, instruction: String, direct: bool) -> Result<Value> {
    clean(&instruction)?;
    ensure!(
        view["material"]["project_revision"].is_string()
            && matches!(text(&view["phase"]), "open" | "decided"),
        "use a revealed Git review"
    );
    let [writer, reviewer] = infer(view, &instruction);
    let mut result = json!({"ticket":uuid::Uuid::new_v4().to_string(),"room":view["id"],"base":view["revision"],
        "instruction":instruction,"reference":"","task":"","choices":source(view),
        "writer":writer,"reviewer":reviewer,"scope":"ordinary project text files only",
        "criteria":"","tests":"diff-check","minutes":30,"budget":4,"fixes":1,"transport":"rehearsal"});
    if direct {
        result["task"] = json!(instruction);
        result["reference"] = json!("direct");
    } else {
        ensure!(
            !result["choices"].as_object().unwrap().is_empty(),
            "decide first or select a direct correction"
        );
        let choices = result["choices"].as_object().unwrap();
        if choices.len() == 1 {
            let key = choices.keys().next().unwrap().clone();
            choose(&mut result, &key)?;
        }
        for (field, key) in [("criteria", "acceptance"), ("scope", "scope")] {
            if !text(&view["record"][key]).trim().is_empty() {
                result[field] = view["record"][key].clone();
            }
        }
    }
    Ok(result)
}
fn change(view: &Value, plan: &mut Value, field: &str, value: &str) -> Result<()> {
    clean(value)?;
    match field {
        "reference" => choose(plan, &value.to_lowercase())?,
        "writer" | "reviewer" => plan[field] = json!(profile(view, value)?),
        "criteria" | "scope" => plan[field] = json!(value),
        "tests" => {
            ensure!(
                matches!(value, "diff-check" | "diff-check+json"),
                "choose diff-check or diff-check+json"
            );
            plan[field] = json!(value);
        }
        "fixes" | "minutes" | "budget" => {
            let n = value.parse::<u32>()?;
            ensure!(
                match field {
                    "minutes" => (1..=240).contains(&n),
                    "budget" => (2..=8).contains(&n),
                    _ => n <= 3,
                },
                "expected minutes 1–240, budget 2–8, fixes 0–3"
            );
            plan[field] = json!(n);
        }
        _ => bail!(
            "choose reference, writer, reviewer, scope, criteria, tests, minutes, budget or fixes"
        ),
    }
    Ok(())
}
fn missing(plan: &Value) -> Vec<&'static str> {
    ["reference", "writer", "reviewer", "criteria", "scope"]
        .into_iter()
        .filter(|k| text(&plan[*k]).trim().is_empty())
        .collect()
}
fn summary(p: &Value) -> String {
    let mut lines = vec![
        if p["transport"] == "native" {
            "Live assignment · local checkout only. No push or merge."
        } else {
            "Rehearsal only · no model calls or project changes."
        }
        .to_owned(),
    ];
    for k in [
        "task",
        "base",
        "scope",
        "criteria",
        "tests",
        "writer",
        "reviewer",
        "budget",
        "minutes",
        "fixes",
        "transport",
    ] {
        lines.push(format!(
            "{k}  {}",
            p[k].as_str()
                .map(str::to_string)
                .unwrap_or_else(|| p[k].to_string())
        ));
    }
    if p["transport"] == "native" {
        let files = if p["policy"]["files"].is_array() {
            p["policy"]["files"].to_string()
        } else {
            "any project file outside dot directories".into()
        };
        let test = p["policy"]["test"]
            .as_array()
            .filter(|t| !t.is_empty())
            .map(|t| t.iter().map(text).collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|| "diff check only".into());
        lines.push(format!(
            "Project {} · files {files} · project test {test}. The writer edits a new private checkout, Gladsheim commits and tests. No push or merge.",
            p["policy"]["source"].as_str().unwrap_or("from work-policy.json")
        ));
        // The test's effective rights belong in the preview (M01).
        let reads = p["policy"]["test_read"]
            .as_array()
            .filter(|r| !r.is_empty())
            .map(|r| r.iter().map(text).collect::<Vec<_>>().join(", "))
            .unwrap_or_else(|| "none".into());
        lines.push(format!(
            "Project test {} · up to {} min · extra read paths {reads}",
            if p["policy"]["test_unsandboxed"] == true {
                "WITHOUT sandbox: it can read and change your files and use the network"
            } else {
                "sandboxed: no network, system paths and the checkout only"
            },
            p["policy"]["test_minutes"].as_u64().unwrap_or(15)
        ));
    }
    if text(&p["reference"]).is_empty() {
        for (key, value) in p["choices"].as_object().unwrap() {
            lines.push(format!("{key}  {}", text(value)));
        }
    }
    lines.push("Writer → independent review → bounded corrections and recheck. Separate fresh sessions. Owner accepts. No push or merge.".into());
    let absent = missing(p);
    if !absent.is_empty() {
        lines.push(format!("Choose only these fields: {}", absent.join(", ")));
    }
    lines.join("\n")
}
pub fn apply(db: &Connection, id: &str, cmd: Command, policy: Option<Value>) -> Result<Value> {
    let previous:Option<(String,String,String,Option<String>)>=db.query_row("SELECT state,plan,stamp,result FROM work_orders WHERE review=? ORDER BY rowid DESC LIMIT 1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    let (mut stage, raw, mut stamp, out) = previous.unwrap_or_default();
    let mut data: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&raw)?
    };
    let mut result = out
        .map(|x| serde_json::from_str::<Value>(&x))
        .transpose()?
        .unwrap_or(Value::Null);
    let mut changed = false;
    match cmd {
        Command::Plan {
            instruction,
            direct,
        } => {
            ensure!(
                matches!(stage.as_str(), "" | "cancelled" | "accepted" | "rehearsed"),
                "inspect or cancel the current assignment first"
            );
            data = plan(&state(db, id)?, instruction, direct)?;
            if let Some(policy) = policy.as_ref() {
                ensure!(
                    policy["base"].is_null() || policy["base"] == data["base"],
                    "work policy names another revision. Ask the owner to check the pinned base"
                );
                data["policy"] = policy.clone();
                data["transport"] = json!("native");
            }
            result = Value::Null;
            stage = "draft".into();
            changed = true;
        }
        Command::Set {
            field,
            value,
            expected,
        } => {
            ensure!(
                stage == "draft" && expected.is_none_or(|x| x == stamp),
                "draft changed. Review it again"
            );
            change(&state(db, id)?, &mut data, &field, value.trim())?;
            changed = true;
        }
        Command::Approve { stamp: token } => {
            ensure!(
                stamp == token && !stamp.is_empty(),
                "preview changed. Check the latest assignment"
            );
            if stage == "draft" {
                let view = state(db, id)?;
                ensure!(
                    digest(&data)? == stamp
                        && (view["phase"] == "decided" || view["paused"] == false)
                        && view["revision"] == data["base"]
                        && matches!(text(&view["phase"]), "open" | "decided")
                        && source(&view) == data["choices"],
                    "decision or revision changed. Cancel and prepare a new draft"
                );
                ensure!(
                    missing(&data).is_empty(),
                    "incomplete assignment. Fill the missing fields"
                );
                if data["transport"] == "native" {
                    ensure!(
                        policy.as_ref() == Some(&data["policy"]),
                        "policy or engine changed. Prepare a new draft"
                    );
                    validate_targets(&data)?;
                    let deadline: i64 = db.query_row(
                        "SELECT unixepoch()+?*60",
                        [data["minutes"].as_i64().unwrap()],
                        |r| r.get(0),
                    )?;
                    stage = "queued".into();
                    result = json!({"deadline":deadline,"next":"writer","started":0,"history":[]});
                } else {
                    stage = "rehearsed".into();
                    result = json!({"simulation":true,"steps":["write","review"],"started":0,
                    "example":{"writer":data["writer"],"reviewer":data["reviewer"],"base":data["base"],
                    "criterion":data["criteria"],"diff":"synthetic change","feedback":"synthetic review","accepted":false}});
                }
                changed = true;
            } else {
                ensure!(stage != "cancelled", "approval no longer valid");
            }
        }
        Command::Cancel { stamp: token } => {
            ensure!(
                token == stamp
                    && matches!(
                        stage.as_str(),
                        "draft"
                            | "held"
                            | "queued"
                            | "paused"
                            | "running"
                            | "uncertain"
                            | "complete"
                    ),
                "no matching work"
            );
            if stage != "draft" {
                result["message"] = json!(
                    "Owner stopped work. Existing files are retained. External work may continue."
                );
            }
            stage = "cancelled".into();
            changed = true;
        }
        Command::History => {
            let mut query = db.prepare(
                "SELECT ticket,state,plan,result FROM work_orders WHERE review=? ORDER BY rowid",
            )?;
            let mut rows = query.query([id])?;
            let mut out = vec![];
            while let Some(row) = rows.next()? {
                let p: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
                let r: Value = serde_json::from_str(
                    row.get::<_, Option<String>>(3)?
                        .as_deref()
                        .unwrap_or("null"),
                )?;
                let findings: Vec<_> = r["history"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|h| h["role"] == "reviewer")
                    .collect();
                out.push(json!({"ticket":row.get::<_,String>(0)?,"state":row.get::<_,String>(1)?,"task":p["task"],"base":p["base"],"findings":findings,"accepted":r["accepted"],"adopted":r["adopted"]}));
            }
            return Ok(json!(out));
        }
        Command::Accept {
            revision,
            stamp: token,
        } => {
            ensure!(
                stage == "complete"
                    && token == stamp
                    && result["revision"] == revision
                    && result["reviewed"] == revision
                    && result["history"]
                        .as_array()
                        .and_then(|h| h.last())
                        .is_some_and(|v| v["verdict"] == "pass" && v["revision"] == revision),
                "only the current reviewed revision can be accepted"
            );
            ensure!(
                policy.as_ref() == Some(&data["policy"]),
                "policy changed. Review the current authority first"
            );
            verify_state(db, &data, &stamp)?;
            super::verify_checkout(std::path::Path::new(text(&result["checkout"])),&revision)
               .context("checkout changed since review. Inspect it and submit the new revision for review")?;
            result["accepted"] = json!(revision);
            result["message"] =
                json!("Owner accepted the local revision. The source project is unchanged.");
            stage = "accepted".into();
            changed = true;
        }
        Command::Pause => {
            ensure!(
                matches!(stage.as_str(), "queued" | "running"),
                "no active work"
            );
            if stage == "running" {
                result["pause"] = json!(true);
            } else {
                stage = "paused".into();
            }
            changed = true;
        }
        Command::Resume => {
            ensure!(stage == "paused", "no paused handover");
            stage = "queued".into();
            result["pause"] = json!(false);
            changed = true;
        }
        Command::Status => {}
    }
    if data.is_null() {
        return Ok(json!({"state":"none"}));
    }
    if changed {
        if stage == "draft" {
            data["version"] = json!(data["version"].as_u64().unwrap_or(0) + 1);
            stamp = digest(&data)?;
        }
        db.execute("INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES(?,?,?,?,?,?)
            ON CONFLICT(ticket) DO UPDATE SET state=excluded.state,plan=excluded.plan,stamp=excluded.stamp,result=excluded.result,changed=unixepoch()",
            params![text(&data["ticket"]),id,stage,serde_json::to_string(&data)?,stamp,if result.is_null(){None}else{Some(result.to_string())}])?;
        event(db, id, &format!("assignment {stage}"), None, "owner")?;
    }
    let mut description = summary(&data);
    if data["transport"] == "native" && !result.is_null() {
        description.push_str(&format!(
            "\n{} calls · {} · {}\n{}",
            result["started"],
            stage,
            text(&result["next"]),
            text(&result["message"])
        ));
        if stage == "running"
            && let Some(seen) = running(db, id)?["last"].as_str()
        {
            description.push_str(&format!("\nNow: {seen}"));
        }
        for taken in result["adopted"].as_array().into_iter().flatten() {
            description.push_str(&format!(
                "\nAdopted as branch {} in {}",
                text(&taken["branch"]),
                text(&taken["source"])
            ));
        }
        for record in result["history"].as_array().into_iter().flatten() {
            if record["verdict"] == "fix" {
                description.push_str(if result["reviewed"].is_string() {
                    "\nResolved on subsequent review"
                } else {
                    "\nOpen finding"
                });
            }
            description.push_str(&format!(
                "\n{} {} {} {}",
                text(&record["role"]),
                text(&record["revision"]),
                text(&record["tests"]),
                text(&record["finding"])
            ));
        }
    }
    let mut order = json!({"state":stage,"stamp":stamp,"missing":missing(&data),"summary":description,"plan":data,"result":result});
    if let Some(ticket) = order["plan"]["ticket"].as_str() {
        let limits = crate::limits::work(db, id, ticket)?;
        if !limits.is_empty() {
            order["limits"] = json!(limits);
        }
    }
    if stage == "draft" {
        order["seat_profiles"] = json!(seat_profiles(&state(db, id)?));
    }
    Ok(order)
}

pub fn validate_targets(plan: &Value) -> Result<()> {
    for name in ["writer", "reviewer"] {
        ensure!(
            plan["policy"]["profiles"]
                .as_array()
                .is_some_and(|a| a.contains(&plan[name])),
            "choose profiles authorized for this project"
        );
    }
    if let Some(required) = plan["policy"]["required_reviewer"].as_str() {
        ensure!(
            plan["reviewer"] == required,
            "owner requires a specific reviewer. Adjust reviewer before approval"
        );
    }
    Ok(())
}
pub fn verify_state(db: &Connection, p: &Value, stamp: &str) -> Result<()> {
    let v = state(db, text(&p["room"]))?;
    ensure!(
        digest(p)? == stamp
            && v["revision"] == p["base"]
            && matches!(text(&v["phase"]), "open" | "decided")
            && source(&v) == p["choices"]
            && (v["phase"] == "decided" || v["paused"] == false),
        "room, decision or approved scope changed"
    );
    validate_targets(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roles_follow_the_verbs_not_the_order() {
        let v = json!({"participants":[{"seat":"a","label":"Lead"},{"seat":"b","label":"Second"}],
            "jobs":[{"seat":"a","native":{"provider":"claude","model":"sonnet","effort":"high","state":"done"}},
                    {"seat":"b","native":{"provider":"codex","model":"astra","effort":"high","state":"done"}}]});
        let (claude, codex) = ("claude:sonnet:high", "codex:astra:high");
        for (phrase, writer, reviewer) in [
            (
                "Hey Codex, implementiere das beschlossene Feature und du, Claude, reviewst dann.",
                codex,
                claude,
            ),
            (
                "Codex soll das umsetzen, Claude prüft danach.",
                codex,
                claude,
            ),
            (
                "Claude prüft, nachdem Codex es implementiert hat.",
                codex,
                claude,
            ),
            ("Claude reviewt, Codex baut es.", codex, claude),
            (
                "Lass Claude das korrigieren und Codex gegenlesen.",
                claude,
                codex,
            ),
            ("Codex implement, Claude review", codex, claude),
        ] {
            assert!(intent(phrase), "{phrase}");
            assert_eq!(
                infer(&v, phrase),
                [writer.to_owned(), reviewer.to_owned()],
                "{phrase}"
            );
        }
        for phrase in [
            "Codex und Claude implementieren.",
            "Codex implementiert und prüft.",
            "Wer implementiert und wer prüft?",
        ] {
            assert_eq!(
                infer(&v, phrase),
                [String::new(), String::new()],
                "{phrase}"
            );
        }
        for q in [
            "Seht ihr den Code?",
            "Könnt ihr das Repo sehen?",
            "Habt ihr Zugriff auf die Dateien?",
            "Can you both see the project?",
            "Do you have the repo?",
            "Welche Quellen seht ihr?",
            "Könnt ihr eigentlich den Installationscode von Gjallarhorn sehen?",
        ] {
            assert!(visibility_question(q), "{q}");
        }
        for q in [
            "Seht ihr den Fehler im Ansatz?",
            "Der Code ist fertig.",
            "Was haltet ihr vom Projekt",
            "Habt ihr eine Idee?",
            "Has the code changed?",
            "Hat sich das Repo geändert?",
            "Seht ihr den Fehler im Code?",
            "Habt ihr Ideen, wie wir den Code schneller machen?",
            "Hast du eine Idee, warum der Commit fehlschlägt?",
            "Do you have suggestions for the code?",
            "Was seht ihr als größtes Risiko im Code?",
            "Habt ihr Anmerkungen zum Code?",
            "Do you see a race condition in the code?",
            "Seht ihr Probleme im Projekt?",
            "Do you see what the code does?",
            "What do you see in the code?",
            "Was seht ihr im Code?",
            "Seht ihr den Fehlercode?",
        ] {
            assert!(!visibility_question(q), "{q}");
        }
        assert!(!intent("Wie implementiert ihr den Review?"));
        assert!(!intent("Das Feature ist schön."));
        for everyday in [
            "Die Entwicklung setzt voraus, dass die Tests grün sind.",
            "Mir tut der Bauch weh, das Testament checken wir morgen.",
            "Ich schreib dir später, check mal die Logs.",
            "Der Build ist rot, die Tests laufen nicht.",
            "Gute Prüfung, die Fixkosten sind okay.",
            "Das Bauamt prüft den Antrag noch.",
            "Let me check the build output.",
        ] {
            assert!(!intent(everyday), "{everyday}");
        }
        // The object is not the actor: no silent swap of roles.
        assert_eq!(
            infer(&v, "Lass Claude den Fix von Codex prüfen."),
            [String::new(), String::new()]
        );
        for sentence in [
            "Claude soll den Code reviewen, den Codex schreibt.",
            "Claude soll das umsetzen und Codex soll es reviewen.",
            "Bau das mit Codex, prüf es mit Claude.",
            "Codex setzt das um, Claude prüft.",
            "Codex implementiert, Claude reviewt, was Codex geschrieben hat.",
            "Codex implementiert das und Claude reviewt es, das hat Zeit bis morgen.",
            "Claude prüft, nachdem Codex es implementiert hat.",
        ] {
            assert!(intent(sentence), "{sentence}");
        }
        assert_eq!(
            infer(&v, "Claude soll den Code reviewen, den Codex schreibt."),
            [codex.to_owned(), claude.to_owned()]
        );
        assert_eq!(
            infer(&v, "Claude soll das umsetzen und Codex soll es reviewen."),
            [claude.to_owned(), codex.to_owned()]
        );
        for report in [
            "Claude hat gestern den Bug behoben und Codex hat es getestet.",
            "Codex has fixed it and Claude reviewed it already.",
            "Codex hat es implementiert, Claude hat es reviewt.",
            "Claude fixed the bug and Codex tested it.",
            "Ich teste gerade Claude, schreibe dir später.",
            "Claude reviewt den Code, den Codex geschrieben hat.",
            "Lass uns feiern, Codex hat es gebaut und Claude hat es geprüft.",
            "Bitte schau: Claude hat das gebaut und Codex hat es geprüft.",
            "Ich teste Claude und Codex schreibt den Bericht.",
            "Claude ist gut im Implementieren, Codex im Reviewen.",
            "Claude implementiert gern, Codex prüft lieber.",
        ] {
            assert!(!intent(report), "{report}");
        }
    }

    #[test]
    fn assignment_seats_are_bound_to_actual_participants() {
        let mut v = json!({"participants":[],"jobs":[]});
        for seat in crate::participants::SEATS {
            v["participants"]
                .as_array_mut()
                .unwrap()
                .push(json!({"seat":seat,"label":"H"}));
            v["jobs"].as_array_mut().unwrap().push(json!({"seat":seat,"native":{"provider":"codex","model":format!("model-{seat}"),"effort":"low","state":"done"}}));
        }
        let mut plan = json!({});
        for seat in crate::participants::SEATS {
            change(&v, &mut plan, "writer", &seat.to_uppercase()).unwrap();
            assert_eq!(plan["writer"], format!("codex:model-{seat}:low"));
        }
        change(&v, &mut plan, "reviewer", "c").unwrap();
        assert_eq!(plan["reviewer"], "codex:model-c:low");
        assert!(profile(&v, "codex").is_err());
        v["participants"][0]["label"] = json!("codex:model-h:low");
        assert_eq!(
            profile(&v, "codex:model-h:low").unwrap(),
            "codex:model-h:low"
        );
        assert!(profile(&v, "codex:bad:effort").is_err());
        assert!(profile(&v, "i").is_err());
        v["jobs"][7]["native"]["state"] = json!("uncertain");
        assert!(profile(&v, "H").is_err());
        assert!(profile(&v, "h").is_err());
        assert_eq!(seat_profiles(&v).len(), 7);
        v["participants"].as_array_mut().unwrap().pop();
        assert!(profile(&v, "h").is_err());
        assert_eq!(
            profile(&v, "claude:other:high").unwrap(),
            "claude:other:high"
        );
    }
}
