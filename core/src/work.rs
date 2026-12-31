//! Prepare an explicit assignment. No shell command is parsed from a conversation.
use super::{event, points, state};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub mod delegate;

/// A session's snapshot is the writer's starting point. Review includes its edits.
pub fn review_base(plan: &Value) -> &Value {
    plan.get("review_base").unwrap_or(&plan["base"])
}

#[derive(Debug, clap::Subcommand, Serialize, Deserialize)]
pub enum Command {
    /// Start a draft from the room decision. Use --direct for an independent correction.
    Plan {
        instruction: String,
        /// Fill acceptance criteria from an owner template.
        #[arg(long, value_name = "NAME")]
        template: Option<String>,
        /// Override criteria. Use separate lines for up to 20 individual verdicts.
        #[arg(long, value_name = "TEXT")]
        criteria: Option<String>,
        #[arg(long)]
        direct: bool,
        /// Require a configured project test. Run it again on the base with only the changed tests.
        /// A pass there or no test changes uses a correction. A build failure counts as a failure.
        #[arg(long)]
        #[serde(default)]
        red_green: bool,
    },
    /// Correct one field of a draft. Use red-green on or off. Budget counts all calls. File reviews can raise the limit to 40.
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
    #[command(name = "resume")]
    ResumeWith(crate::continuation::Options),
    // Keep the original wire format for an immediate resume.
    #[command(skip)]
    Resume,
    /// Answer the current question. The same profile uses one more approved call.
    Answer {
        text: String,
        /// Bind to the answer stamp from status. Defaults to the current question.
        #[arg(long)]
        expected: Option<String>,
    },
    /// Accept the unchanged local commit after its test and all required reviews pass.
    Accept {
        revision: String,
        stamp: String,
        /// Record why you accepted this revision.
        #[arg(long)]
        reason: Option<String>,
    },
    /// List earlier assignments and decisions, without provider session identifiers.
    History,
    /// Show the plan, missing fields, changed tests and the diff from the base to the reviewed commit.
    /// A linked Mattermost thread calls you when the assignment is complete, held or uncertain.
    Status,
}

/// What the client of a running assignment is doing right now, null if unknown.
pub(super) fn running(db: &Connection, id: &str) -> Result<Value> {
    use rusqlite::OptionalExtension;
    let job: Option<(String, bool)> = db
        .query_row(
            "SELECT job,phase IN ('open','decided','superseded') FROM work_steps JOIN work_orders USING(ticket)
             JOIN reviews ON reviews.id=work_orders.review
             WHERE review=? AND outcome='running' ORDER BY work_steps.rowid DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?,r.get(1)?)),
        )
        .optional()?;
    Ok(job.map_or(Value::Null, |(job, public)| {
        crate::progress::view(&job, public, true)
    }))
}

pub fn digest(plan: &Value) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(plan)?)))
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub(super) fn clean(value: &str) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && value.len() <= 4096,
        "use 1–4096 bytes of text"
    );
    // A lone carriage return could cover earlier text in the preview.
    ensure!(
        !value
            .replace("\r\n", "\n")
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
        "use text without control characters. Tabs and line breaks are fine"
    );
    Ok(())
}
fn source(view: &Value) -> Result<Value> {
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
        let evidence = p["decisions"]
            .as_array()
            .and_then(|d| d.last())
            .context("missing point evidence")?;
        let basis = super::recheck::basis(p);
        let claim = if p["against"].is_object() {
            let said = |p: &Value| {
                format!(
                    "from {}: {}",
                    text(&p["author"]).to_uppercase(),
                    text(&p["excerpt"])
                )
            };
            let (first, second) = (said(p), said(&p["against"]));
            match points::reversed(view, p) {
                Some(false) => format!("Statement 1 {first}\nStatement 2 {second}"),
                Some(true) => format!("Statement 1 {second}\nStatement 2 {first}"),
                None => format!("Statement {first}\nOpposing statement {second}"),
            }
        } else {
            text(&p["excerpt"]).to_owned()
        };
        let mut task = format!(
            "P{} v{} · {}\n{claim}\n{}",
            p["number"],
            p["version"],
            text(&p["question"]),
            text(&evidence["evidence"])
        );
        if !text(&basis["criterion"]).is_empty() {
            task.push_str(&format!("\nCriterion · {}", text(&basis["criterion"])));
        }
        choices.insert(
            format!("p{}", p["number"]),
            json!({
                "task":task,"version":p["version"],"revision":p["revision"],
                "fingerprint":digest(&basis)?
            }),
        );
    }
    Ok(json!(choices))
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
                .find(|j| {
                    j["seat"] == seat && j["native"]["state"] == "done" && j["omission"].is_null()
                })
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
/// Each clause with the number of its sentence. The dot in "v1.2" ends none.
fn clauses(phrase: &str) -> Vec<(usize, Vec<String>)> {
    let (mut sentence, mut ended) = (0, false);
    phrase
        .split_inclusive([',', ';', ':', '.', '!', '?'])
        .flat_map(|part| {
            if part.starts_with(char::is_whitespace) && std::mem::take(&mut ended) {
                sentence += 1;
            }
            ended = part.ends_with(['.', '!', '?']);
            words(part)
                .split(|x| ["und", "and", "aber", "but", "while", "während"].contains(&x.as_str()))
                .filter(|clause| !clause.is_empty())
                .map(|clause| (sentence, clause.to_vec()))
                .collect::<Vec<_>>()
        })
        .collect()
}
/// "fix the bug that does not save": describes the bug, does not refuse the work.
/// "ensure that Codex does not implement this" refuses it.
fn negated(clause: &[String]) -> bool {
    let end = clause
        .iter()
        .position(|x| ["that", "which", "where", "because", "if", "so"].contains(&x.as_str()))
        .unwrap_or(clause.len());
    clause[..end].iter().any(|x| {
        matches!(
            x.as_str(),
            "not" | "never" | "cannot" | "nicht" | "kein" | "keine" | "keinen"
        )
    }) || clause[..end]
        .windows(2)
        .any(|p| p[0].ends_with('n') && p[1] == "t")
        || (end + 2..clause.len()).any(|i| {
            matches!(clause[i - 1].as_str(), "not" | "never" | "cannot" | "t")
                && role(clause, i).is_some()
                && clause[end..i].iter().any(|x| MODELS.contains(&x.as_str()))
        })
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
    let given = w.iter().any(|x| {
        [
            "my", "mein", "meine", "meinen", "our", "unser", "unsere", "unseren",
        ]
        .contains(&x.as_str())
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
        // "Do you have a source?" asks for evidence, "seht ihr die Quellen?" for access
        // and "do you have my sources?" for what the owner already gave.
        && w.iter().any(|x| {
            object(x)
                && (sees || given || !["source", "sources", "quelle", "quellen"].contains(&x.as_str()))
        })
        && pure
        && w.len() <= 16
}
/// A statement asking one named model to implement and one to review, in any order.
/// Questions and sentences without a model name are not.
pub fn intent(phrase: &str) -> bool {
    let w = words(phrase);
    if w.windows(2)
        .any(|p| p == ["kein", "auftrag"] || p == ["no", "assignment"])
    {
        return false;
    }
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
    // "Codex should not review, only implement": the name carries over to the
    // next verb in the sentence unless a clause names somebody first.
    let (mut refused, mut last) = (Vec::new(), 0);
    for (sentence, clause) in clauses(phrase) {
        let names: Vec<String> = clause
            .iter()
            .filter(|x| MODELS.contains(&x.as_str()))
            .cloned()
            .collect();
        if !names.is_empty() || sentence != last {
            refused.clear();
        }
        last = sentence;
        if negated(&clause) {
            // "Do not use Codex" refuses every role.
            if (0..clause.len()).any(|i| role(&clause, i).is_some()) {
                refused.extend(names);
            }
            continue;
        }
        // "Ich teste Claude", "we tested Codex": the speaker acts, no assignment.
        // "implementiert gern", "prefers to review": a preference, no assignment.
        if ["ich", "wir", "i", "we"].contains(&clause[0].as_str())
            || clause.iter().any(|x| {
                ["gern", "gerne", "lieber", "likes", "prefers", "enjoys"].contains(&x.as_str())
            })
        {
            continue;
        }
        let found: Vec<(usize, Role)> = (0..clause.len())
            .filter_map(|i| role(&clause, i).map(|r| (i, r)))
            .collect();
        // "Codex finished implementing it": the work is over.
        let over = |i: usize| {
            i > 0
                && clause[i].ends_with("ing")
                && ["finished", "completed", "done"].contains(&clause[i - 1].as_str())
        };
        let verbs: Vec<&str> = found.iter().map(|(i, _)| clause[*i].as_str()).collect();
        let report = !SEQUENCE.contains(&clause[0].as_str())
            && !verbs.is_empty()
            && ((clause.iter().any(|x| AUXILIARY.contains(&x.as_str()))
                && verbs.iter().all(|v| PAST.contains(v)))
                || verbs.iter().all(|v| PRETERITE.contains(v))
                || found.iter().all(|(i, _)| over(*i)));
        if report {
            continue;
        }
        named.extend(names);
        if !found.is_empty() {
            named.append(&mut refused);
        }
        roles.extend(found.into_iter().map(|(_, r)| r));
    }
    !question
        // Both models named in assigning clauses: one sentence assigns writer and reviewer.
        && MODELS.iter().all(|m| named.iter().any(|x| x == m))
        && roles.contains(&Role::Write)
        && roles.contains(&Role::Review)
}
/// Each named model takes the verb of its own clause. A name without one, as in
/// "Codex, implement it", takes the verb of a clause next to it that names nobody.
/// Returns [writer, reviewer] or empty strings when the sentence is ambiguous.
fn infer(view: &Value, phrase: &str) -> [String; 2] {
    let profiles = named(view);
    let (sentence, parts): (Vec<_>, Vec<_>) = clauses(phrase).into_iter().unzip();
    let w = parts.concat();
    let part: Vec<usize> = parts
        .iter()
        .enumerate()
        .flat_map(|(n, clause)| std::iter::repeat_n(n, clause.len()))
        .collect();
    let (refused, verbs): (Vec<_>, Vec<_>) = (0..w.len())
        .filter_map(|i| role(&w, i).map(|r| (i, r)))
        .partition(|(i, _)| negated(&parts[part[*i]]));
    let is_name = |k: usize| {
        profiles
            .iter()
            .any(|(_, n, p)| !p.is_empty() && (n == &w[k] || p.starts_with(&format!("{}:", w[k]))))
    };
    let mut taken = Vec::new();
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
        let own = verbs.iter().any(|(at, _)| part[*at] == part[i]);
        // A refused role leaves the other one, but only in the same sentence.
        let limited = negated(&parts[part[i]]);
        if limited && !refused.iter().any(|(k, _)| part[*k] == part[i]) {
            return Default::default();
        }
        let fits = |at: usize| {
            !taken.contains(&at)
                && (!limited || sentence[part[at]] == sentence[part[i]])
                && if own {
                    part[at] == part[i]
                } else {
                    !(0..w.len()).any(|k| part[k] == part[at] && is_name(k))
                }
        };
        // Far verbs are no reliable assignment, nor is a name between two
        // different verbs or next to a refused one. Ask instead.
        let next_name = (i + 1..w.len()).find(|&k| is_name(k)).unwrap_or(w.len());
        let after = verbs
            .iter()
            .find(|(at, _)| *at > i && *at < next_name && at - i <= 6 && fits(*at));
        let before = verbs
            .iter()
            .rev()
            .find(|(at, _)| *at < i && i - at <= 4 && fits(*at));
        let Some((at, role)) = after.or(before) else {
            return Default::default();
        };
        if before.is_some_and(|(_, other)| other != role)
            || refused
                .iter()
                .any(|(k, r)| r == role && (part[*k] == part[i] || (i < *k && k < at)))
        {
            return Default::default();
        }
        taken.push(*at);
        let slot = match role {
            Role::Write => 0,
            Role::Review => 1,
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
    let name = input.to_lowercase();
    if crate::participants::SEATS.contains(&name.as_str()) {
        return seat_profiles(view)
            .remove(&name)
            .context("choose a seat with a completed native reply");
    }
    if input.contains(':') {
        crate::defaults::parse_profile(input)?;
        return Ok(input.to_owned());
    }
    let options: Vec<_> = named(view)
        .into_iter()
        .filter(|(_, label, p)| {
            !p.is_empty() && (label == &name || p.starts_with(&format!("{name}:")))
        })
        .collect();
    if let [choice] = options.as_slice() {
        return Ok(choice.2.clone());
    }
    bail!("choose one seat or an explicit provider:model:effort")
}
fn choose(plan: &mut Value, reference: &str) -> Result<()> {
    let choice = &plan["choices"][reference];
    let task = choice
        .as_str()
        .or_else(|| choice["task"].as_str())
        .context("choose decision or a listed point")?
        .to_owned();
    let revision = &choice["revision"];
    plan["base"] = if revision.is_string() && *revision != plan["room_revision"] {
        Value::Null
    } else {
        plan["room_revision"].clone()
    };
    plan["reference"] = json!(reference);
    plan["task"] = json!(task);
    Ok(())
}
pub(crate) const TEXT_SCOPE: &str = "ordinary project text files only";

fn draft(instruction: &str, revision: &Value) -> Value {
    json!({"base":revision,"room_revision":revision,"follow_up":true,
        "instruction":instruction,"reference":"","task":"","choices":{},
        "writer":"","reviewer":"","scope":TEXT_SCOPE,
        "criteria":"","tests":"diff-check","minutes":30,"budget":4,"fixes":1,"transport":"rehearsal"})
}

fn plan(view: &Value, instruction: String, direct: bool) -> Result<Value> {
    clean(&instruction)?;
    ensure!(
        view["material"]["project_revision"].is_string()
            && matches!(text(&view["phase"]), "open" | "decided"),
        "use a revealed Git review"
    );
    let [writer, reviewer] = infer(view, &instruction);
    let mut result = draft(&instruction, &view["revision"]);
    if !text(&view["record"]["acceptance"]).trim().is_empty() {
        result["criteria"] = view["record"]["acceptance"].clone();
    } else if let Some(criteria) = view["setup"]["criteria"].as_str() {
        result["criteria"] = json!(criteria);
    }
    result["ticket"] = json!(crate::fresh());
    result["room"] = view["id"].clone();
    result["choices"] = source(view)?;
    result["writer"] = json!(writer);
    result["reviewer"] = json!(reviewer);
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
        } else if choices
            .values()
            .any(|c| c["revision"].is_string() && c["revision"] != view["revision"])
        {
            // The base follows from the choice.
            result["base"] = Value::Null;
        }
        if !text(&view["record"]["scope"]).trim().is_empty() {
            result["scope"] = view["record"]["scope"].clone();
        }
    }
    Ok(result)
}
pub fn relative_file(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 240
        && !v.starts_with('-')
        && v.split('/').all(|c| {
            !c.is_empty()
                && !c.starts_with('.')
                && c.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
}

pub fn check_review_files(rules: &[String], profiles: &[String]) -> Result<()> {
    ensure!(rules.len() <= 8, "Choose at most 8 file review rules");
    for rule in rules {
        let (path, profile) = rule.split_once('=').context("Expected PATH=PROFILE")?;
        ensure!(
            relative_file(path),
            "Choose a relative file or directory for review"
        );
        ensure!(
            profiles.iter().any(|p| p == profile),
            "Choose a permitted profile for file review"
        );
    }
    Ok(())
}

fn file_rules(plan: &Value) -> &[Value] {
    plan["policy"]["review_files"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

/// The preview includes every possible match. Git supplies nul-separated names after the test.
pub(crate) fn reviewers(plan: &Value, names: Option<&str>) -> Vec<Value> {
    let mut list = vec![json!({"profile":plan["reviewer"],"paths":[]})];
    for rule in file_rules(plan) {
        let (path, profile) = text(rule).split_once('=').unwrap_or_default();
        if names.is_some_and(|s| {
            !s.split('\0').any(|name| {
                name == path
                    || name
                        .strip_prefix(path)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
        }) {
            continue;
        }
        let index = list
            .iter()
            .position(|v| v["profile"] == profile)
            .unwrap_or_else(|| {
                list.push(json!({"profile":profile,"paths":[]}));
                list.len() - 1
            });
        let paths = list[index]["paths"].as_array_mut().unwrap();
        if !paths.iter().any(|p| p == path) {
            paths.push(json!(path));
        }
    }
    list
}

fn calls(plan: &Value) -> u64 {
    (1 + reviewers(plan, None).len() as u64) * (1 + plan["fixes"].as_u64().unwrap_or(0))
}

fn change(view: &Value, plan: &mut Value, field: &str, value: &str) -> Result<()> {
    clean(value)?;
    match field {
        "reference" => {
            let reference = value.to_lowercase();
            // The wording can come from an earlier release.
            let current = &source(view)?[&reference];
            if same_point(current, &plan["choices"][&reference]) {
                plan["choices"][&reference] = current.clone();
            }
            choose(plan, &reference)?;
            if reference == "decision"
                && plan["scope"] == TEXT_SCOPE
                && plan["custom_scope"] != true
                && !text(&view["record"]["scope"]).trim().is_empty()
            {
                plan["scope"] = view["record"]["scope"].clone();
            }
        }
        "base" => {
            let checked = &plan["choices"][text(&plan["reference"])]["revision"];
            ensure!(
                checked.is_string() && (checked == value || plan["room_revision"] == value),
                "Name the full room or point commit as the base"
            );
            plan["base"] = json!(value);
        }
        "writer" | "reviewer" => plan[field] = json!(profile(view, value)?),
        "criteria" => plan[field] = json!(value),
        "scope" => {
            plan["scope"] = json!(value);
            plan["custom_scope"] = json!(true);
        }
        "red-green" | "red_green" => {
            ensure!(matches!(value, "on" | "off"), "Choose red-green on or off");
            plan["red_green"] = json!(value == "on");
        }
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
                    "budget" => (2..=if file_rules(plan).is_empty() { 8 } else { 40 }).contains(&n),
                    _ => n <= 3,
                },
                "expected minutes 1–240, budget 2–8 (up to 40 with file reviews), fixes 0–3"
            );
            plan[field] = json!(n);
            if field == "budget" {
                plan["custom_budget"] = json!(true);
            }
        }
        _ => bail!(
            "choose reference, base, writer, reviewer, scope, criteria, tests, red-green, minutes, budget or fixes"
        ),
    }
    Ok(())
}
fn missing(plan: &Value) -> Vec<&'static str> {
    [
        "reference",
        "base",
        "writer",
        "reviewer",
        "criteria",
        "scope",
    ]
    .into_iter()
    .filter(|k| text(&plan[*k]).trim().is_empty())
    .collect()
}
fn review_label(plan: &Value, review: &Value) -> String {
    let profile = review.get("profile").unwrap_or(&plan["reviewer"]);
    let mut reasons = Vec::new();
    if *profile == plan["reviewer"] {
        reasons.push("plan");
    }
    reasons.extend(review["paths"].as_array().into_iter().flatten().map(text));
    format!("reviewer {} ({})", text(profile), reasons.join(", "))
}

fn check_red_green(plan: &Value) -> Result<()> {
    ensure!(
        plan["red_green"] != true
            || plan["policy"]["test"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
        "Red-green needs a configured project test"
    );
    Ok(())
}

const WAITING: &str =
    "Other assignments may run first. Time starts at approval and includes waiting for them.";

fn summary(p: &Value) -> String {
    // An unfinished key in one field must not mask later approval details.
    let mut shown = p.clone();
    crate::secrets::Scan::default().assignment(&mut shown);
    let p = &shown;
    let mut lines = vec![
        if p["base"].is_null() {
            "Choose a base before Gladsheim checks project permissions."
        } else if p["transport"] == "native" {
            "Live assignment · local checkout only. No push or merge."
        } else {
            "Rehearsal only · no model calls or project changes."
        }
        .to_owned(),
    ];
    if let Some(base) = p["review_base"].as_str() {
        lines.push(format!(
            "Review all changes since {base}, including the session's edits."
        ));
    }
    let checked = &p["choices"][text(&p["reference"])]["revision"];
    if checked.is_string() {
        lines.push(format!(
            "Room commit  {}\nPoint commit  {}",
            text(&p["room_revision"]),
            text(checked)
        ));
        if p["base"].is_null() {
            lines.push("Choose a full commit with a working copy in this room.".into());
        }
    }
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
        if p["base"].is_null() && matches!(k, "base" | "transport") {
            continue;
        }
        let label = if k == "base" && p["review_base"].is_string() {
            "snapshot"
        } else {
            k
        };
        lines.push(format!(
            "{label}  {}",
            p[k].as_str()
                .map(str::to_string)
                .unwrap_or_else(|| p[k].to_string())
        ));
    }
    if p["red_green"] == true {
        lines.push("Red-green · Run the project test again on the base with only the changed tests. A pass or no changed tests uses one correction. A build failure counts as a failure.".into());
    }
    if p["transport"] == "native" {
        if !file_rules(p).is_empty() {
            for rule in file_rules(p) {
                lines.push(format!(
                    "Review changes to {}",
                    text(rule).replacen('=', " with ", 1)
                ));
            }
            lines.push(format!(
                "All reviewers and corrections can take {} calls. Budget is {} calls.",
                calls(p),
                p["budget"]
            ));
        }
        let files = if p["policy"]["files"].is_array() {
            p["policy"]["files"].to_string()
        } else {
            "project files except dotfiles, files in dot directories and agent instruction files (AGENTS.md, CLAUDE.md and variants)".into()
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
        if p["follow_up"] == true
            && p["policy"]["test"]
                .as_array()
                .is_some_and(|t| !t.is_empty())
        {
            lines.push(
                "Test the base first. A failing test after a writer call uses one correction."
                    .into(),
            );
        }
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
        if let Some(setup) = p["policy"]["setup"].as_array().filter(|s| !s.is_empty()) {
            lines.push(format!(
                "Project setup {} · runs in each fresh checkout before the writer and before the test, with the same rights and time limit",
                setup.iter().map(text).collect::<Vec<_>>().join(" ")
            ));
        }
    }
    if let Some(config) = p["policy"]["gjallarhorn"].as_str() {
        lines.push(format!(
            "Gjallarhorn checks every command and edit of the writer with {config}"
        ));
    }
    if text(&p["reference"]).is_empty() {
        for (key, value) in p["choices"].as_object().unwrap() {
            lines.push(format!(
                "{key}  {}",
                value.as_str().unwrap_or_else(|| text(&value["task"]))
            ));
        }
    }
    lines.push("Writer → independent review → bounded corrections and recheck. Separate fresh sessions. Owner accepts. No push or merge.".into());
    let absent = missing(p);
    if !absent.is_empty() {
        lines.push(format!("Choose only these fields: {}", absent.join(", ")));
    }
    lines.join("\n")
}

/// Only a held assignment waits for an answer. Stopping the room also ends it.
fn end_question(stage: &str, result: &mut Value) {
    if stage != "held"
        && let Some(obj) = result.as_object_mut()
    {
        obj.remove("awaiting_answer");
        obj.remove("answer_stamp");
    }
}

pub(super) fn normalize_questions(result: &mut Value) {
    if let Some(history) = result.get_mut("history").and_then(Value::as_array_mut) {
        for record in history.iter_mut().filter(|r| r["verdict"] == "question") {
            let (reason, step) = question_reason(record);
            record["reason"] = json!(reason);
            record["next_step"] = json!(step);
        }
    }
}

pub fn question_reason(record: &Value) -> (&'static str, &'static str) {
    match text(&record["reason"]) {
        "requirements" => ("requirements", "Answer the requirement."),
        "permission" => ("permission", "Extend the permission only with a new plan."),
        "environment" => ("environment", "Repair the environment before continuing."),
        _ => ("other", "Answer the question."),
    }
}

fn criterion_table(plan: &Value, result: &Value) -> Option<String> {
    let history = result["history"].as_array()?;
    let start = history.iter().rposition(|r| r["role"] == "writer")?;
    let reviewers: Vec<_> = history[start + 1..]
        .iter()
        .filter(|r| r["role"] == "reviewer" && r["answer"].is_null())
        .map(|r| {
            (
                text(r.get("profile").unwrap_or(&plan["reviewer"])).to_owned(),
                r["criteria"].clone(),
                r["verdict"] == "pass",
            )
        })
        .collect();
    let criteria = crate::secrets::Scan::default().redact("criteria", text(&plan["criteria"]));
    points::criterion_table(&criteria, &reviewers)
}

pub(super) fn acceptances(db: &Connection, id: &str) -> Result<String> {
    let mut q = db.prepare("SELECT h.value->>'role',h.value->>'finding',h.value->>'answer'
        FROM work_orders w, json_each(w.result,'$.history') h WHERE w.review=? AND w.plan->>'follow_up'=1
        AND h.value->>'verdict'='question' ORDER BY w.rowid,h.key")?;
    let mut rows = q.query([id])?;
    let mut out = String::new();
    while let Some(row) = rows.next()? {
        out += &format!(
            "\nAssignment question from {}\n{}\n",
            row.get::<_, String>(0)?,
            super::block(&json!(row.get::<_, String>(1)?))
        );
        if let Some(answer) = row.get::<_, Option<String>>(2)? {
            out += &format!("Owner answer\n{}\n", super::block(&json!(answer)));
        }
    }
    let mut q = db.prepare("SELECT result->>'accepted', result->>'acceptance_reason',plan,result,state FROM work_orders WHERE review=? AND state IN ('complete','accepted','held','cancelled') ORDER BY rowid")?;
    let mut rows = q.query([id])?;
    while let Some(row) = rows.next()? {
        // A draft cancelled before approval has no result.
        let result = row.get::<_, Option<String>>(3)?;
        let result: Value = serde_json::from_str(result.as_deref().unwrap_or("null"))?;
        if let Some(table) =
            criterion_table(&serde_json::from_str(&row.get::<_, String>(2)?)?, &result)
        {
            out += &format!(
                "
Assignment criterion verdicts

{}
",
                super::block(&json!(table))
            );
        }
        let state: String = row.get(4)?;
        if result.is_object() && matches!(state.as_str(), "held" | "cancelled") {
            out += &format!("\nAssignment state · {state}\n");
        }
        if let Some(commit) = row.get::<_, Option<String>>(0)? {
            out += &format!(
                "
Accepted commit {commit}
"
            );
            let writer = result["history"]
                .as_array()
                .and_then(|h| h.iter().rfind(|h| h["role"] == "writer"))
                .unwrap_or(&Value::Null);
            if writer["red_green"].is_string() {
                out += &format!(
                    "{}
",
                    red_green_text(writer)
                );
            }
            if writer["changed_tests"].is_array() {
                out += &super::block(&json!(test_list(&writer["changed_tests"])));
            }
        }
        if let Some(reason) = row.get::<_, Option<String>>(1)? {
            out += &format!("Acceptance reason\n{}\n", super::block(&json!(reason)));
        }
    }
    Ok(out)
}

/// Only the latest attempt. Leave findings, code and test output in the room.
pub(super) fn notice(plan: &Value, result: &Value) -> Value {
    let history = result["history"].as_array().map_or(&[][..], Vec::as_slice);
    let attempt = history
        .iter()
        .rposition(|h| h["role"] == "writer")
        .map_or(&[][..], |i| &history[i..]);
    let writer = attempt.first().unwrap_or(&Value::Null);
    let mut required = writer["reviewers"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| reviewers(plan, Some("")));
    for (review, record) in required
        .iter_mut()
        .zip(attempt.iter().skip(1).filter(|r| r["answer"].is_null()))
    {
        review["verdict"] = record["verdict"].clone();
        if record["verdict"] == "question" {
            review["reason"] = json!(question_reason(record).0);
        }
    }
    // A dot or colon inside a word is part of a file name.
    let message = text(&result["message"]);
    let mut ends = message
        .match_indices(['.', ':'])
        .map(|(i, _)| i)
        .filter(|i| {
            message[i + 1..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
        });
    let mut end = ends.next();
    if end.is_some_and(|i| !message[..i].contains(char::is_whitespace) && i + 1 < message.len()) {
        // "data.json: JSON validation failed" starts with the file alone.
        end = ends.next();
    }
    let reason =
        crate::secrets::Scan::default().redact("reason", &message[..end.unwrap_or(message.len())]);
    // A test without a verdict did not fail.
    let finished = !matches!(
        text(&writer["test_status"]),
        "timeout" | "stopped" | "unavailable"
    );
    let passed = finished.then(|| writer["tests_passed"].clone());
    // For a point the excerpt and evidence follow the first line.
    let mut task = plan["task"].clone();
    crate::secrets::Scan::default().field("task", &mut task);
    let task = crate::inbox::short(&task);
    let title = task.trim().lines().next().unwrap_or_default();
    let title = title.split_once("```").map_or(title, |(before, _)| before);
    json!({"ticket":plan["ticket"],"task":title,
        "writer":plan["writer"],"reviewer":plan["reviewer"],"reviews":required,
        "project_test":plan["policy"]["test"].as_array().is_some_and(|t| !t.is_empty()),
        "base_failed":result["base_test"]["test_status"]=="failed",
        "awaiting_answer":result["awaiting_answer"]==true && answerable(plan,result).is_ok(),
        "red_green":writer["red_green"],"passed":passed,"reason":reason})
}

/// Whether an answer to the open question leaves enough calls to continue.
fn answerable(plan: &Value, result: &Value) -> Result<()> {
    let mut answered = result.clone();
    if let Some(question) = answered["history"]
        .as_array_mut()
        .and_then(|h| h.last_mut())
    {
        question["answer"] = json!("");
    }
    next(plan, &answered).map(drop)
}

fn needs_correction(plan: &Value, h: &Value) -> bool {
    plan["follow_up"] == true
        && h["role"] == "writer"
        && ((h["test_status"] == "failed" && h["tests_passed"] == false)
            || (plan["red_green"] == true
                && matches!(
                    text(&h["red_green"]),
                    "not proven" | "no test files changed"
                )))
}

pub(crate) fn corrections(plan: &Value, history: &[Value]) -> usize {
    history
        .iter()
        .filter(|h| h["verdict"] == "fix" || needs_correction(plan, h))
        .count()
}

pub fn red_green_text(record: &Value) -> String {
    match text(&record["red_green"]) {
        "proven" => {
            "Red-green · proven. The project test fails without the change. A build failure counts."
                .into()
        }
        "not proven" => {
            "Red-green · not proven. The project test also passes without the change.".into()
        }
        "" => String::new(),
        status => format!("Red-green · {status}"),
    }
}

/// A setup that ended early speaks for itself. It is no result of the project test.
pub fn test_line(summary: &str) -> String {
    if summary.starts_with("Project setup") {
        summary.into()
    } else {
        format!("Project test · {summary}")
    }
}

pub fn test_list(tests: &Value) -> String {
    let mut list = String::new();
    for file in tests.as_array().into_iter().flatten() {
        if list.is_empty() {
            list.push_str("\nChanged tests");
        }
        let counts = if file["added"].is_number() {
            format!("+{} -{}", file["added"], file["removed"])
        } else {
            "binary".into()
        };
        let skip = if file["skip"] == true {
            " · skip added"
        } else {
            ""
        };
        list.push_str(&format!(
            "\n{} {counts} {}{skip}",
            text(&file["status"]),
            file["path"]
        ));
    }
    list
}

/// Older records have no pass flag. Only the built-in checks stopped on failure.
pub fn tested(plan: &Value, writer: &Value, revision: &Value) -> bool {
    writer["role"] == "writer"
        && writer["revision"] == *revision
        && writer["tests"].is_string()
        && (plan["red_green"] != true
            || matches!(text(&writer["red_green"]), "proven" | "could not run"))
        && (writer["tests_passed"] == true
            || (file_rules(plan).is_empty()
                && writer.get("tests_passed").is_none()
                && plan["policy"]["test"].as_array().is_none_or(Vec::is_empty)))
}

/// Replay the current candidate only. A fix ends that review immediately.
/// Old assignments have a single unnamed reviewer and no file rules.
pub fn next(plan: &Value, result: &Value) -> Result<Option<Value>> {
    let history = result["history"]
        .as_array()
        .context("missing assignment history")?;
    let revision = &result["revision"];
    let follow_up = plan["follow_up"] == true;
    let mut remaining = Vec::new();
    let mut write = history.last().is_none_or(|h| h["verdict"] == "fix");
    if let Some(writer) = history.last().filter(|h| {
        follow_up
            && h["role"] == "writer"
            && h["revision"] == *revision
            && (h["verdict"] == "question" || needs_correction(plan, h))
    }) {
        if writer["verdict"] == "question" {
            ensure!(
                writer["profile"] == plan["writer"] && writer["answer"].is_string(),
                "Owner decision required. {}",
                text(&writer["finding"])
            );
        }
        write = true;
    } else if !history.is_empty() {
        let start = history
            .iter()
            .rposition(|h| h["role"] == "writer")
            .context("missing writer")?;
        let writer = &history[start];
        if follow_up
            && matches!(
                text(&writer["test_status"]),
                "timeout" | "stopped" | "unavailable" | "setup failed"
            )
        {
            bail!("{}", text(&writer["tests"]));
        }
        ensure!(
            tested(plan, writer, revision),
            "The project test must pass on the reviewed commit. Cancel and plan again."
        );
        remaining = if file_rules(plan).is_empty() {
            reviewers(plan, None)
        } else {
            writer["reviewers"]
                .as_array()
                .filter(|a| !a.is_empty())
                .context("missing required reviewers")?
                .clone()
        };
        let reviews = &history[start + 1..];
        let mut passed = 0;
        for (index, record) in reviews.iter().enumerate() {
            let expected = remaining.get(passed).context("unexpected review")?;
            ensure!(
                record["role"] == "reviewer"
                    && record["revision"] == *revision
                    && (record["profile"] == expected["profile"]
                        || (file_rules(plan).is_empty() && record.get("profile").is_none())),
                "Missing required review on the current reviewed revision"
            );
            match text(&record["verdict"]) {
                "pass" => passed += 1,
                "question"
                    if follow_up
                        && record["answer"].is_string()
                        && record["profile"] == expected["profile"] =>
                {
                    continue;
                }
                "fix" if index + 1 == reviews.len() => break,
                "question" => bail!("Owner decision required. {}", text(&record["finding"])),
                _ => bail!("Invalid review history"),
            }
        }
        remaining.drain(..passed);
    }
    // Refusals spend calls without producing a review or a writer revision.
    let used = history.len() as u64 + result["limited"].as_u64().unwrap_or(0);
    let budget = plan["budget"].as_u64().context("missing budget")?;
    ensure!(
        result["started"] == used && used <= budget,
        "Check the assignment call count"
    );
    let fixes = corrections(plan, history) as u64;
    if write && history.last().is_some_and(|h| h["verdict"] == "question") {
        ensure!(
            used + 2 <= budget,
            "Insufficient budget for the writer and review. Need 2 calls, {} left",
            budget - used
        );
    }
    if fixes > plan["fixes"].as_u64().context("missing correction limit")?
        || (write && used + 2 > budget)
    {
        bail!(
            "Correction or turn limit reached. Open finding: {}",
            history
                .last()
                .map_or("", |h| if h["red_green"].is_string() {
                    text(&h["red_green"])
                } else if needs_correction(plan, h) {
                    "Project test failed."
                } else {
                    text(&h["finding"])
                })
        );
    }
    if write {
        return Ok(Some(json!({"role":"writer","profile":plan["writer"]})));
    }
    ensure!(
        used + remaining.len() as u64 <= budget,
        "Insufficient budget for all required reviews. Need {} calls, {} left",
        remaining.len(),
        budget - used
    );
    Ok(remaining.into_iter().next().map(|mut review| {
        review["role"] = json!("reviewer");
        review
    }))
}

/// Any clean copy of the commit will do. Without one, the first copy tells what is wrong.
pub fn working_copy(db: &Connection, id: &str, commit: &str) -> Result<Option<String>> {
    let mut paths = db
        .prepare(
            "SELECT j.path FROM jobs j JOIN job_inputs USING(job)
             WHERE j.review=? AND input_sha=? AND path<>'' GROUP BY j.path ORDER BY min(j.rowid)",
        )?
        .query_map(params![id, commit], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let clean = paths
        .iter()
        .position(|path| crate::verify_checkout(std::path::Path::new(path), commit).is_ok());
    Ok((!paths.is_empty()).then(|| paths.swap_remove(clean.unwrap_or(0))))
}

pub fn apply(db: &Connection, id: &str, cmd: Command, policy: Option<Value>) -> Result<Value> {
    apply_with_policy(db, id, cmd, |_| Ok(policy.clone()))
}

pub fn apply_with_policy(
    db: &Connection,
    id: &str,
    cmd: Command,
    policy: impl Fn(&str) -> Result<Option<Value>>,
) -> Result<Value> {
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
    let mut bind = false;
    let mut changed = false;
    match cmd {
        Command::Plan {
            instruction,
            direct,
            red_green,
            template,
            criteria,
        } => {
            ensure!(template.is_none(), "Resolve the assignment template first");
            ensure!(
                matches!(
                    stage.as_str(),
                    "" | "cancelled" | "accepted" | "retired" | "rehearsed"
                ),
                "inspect or cancel the current assignment first"
            );
            data = plan(&state(db, id)?, instruction, direct)?;
            if red_green {
                data["red_green"] = json!(true);
            }
            if let Some(criteria) = criteria {
                clean(&criteria)?;
                data["criteria"] = json!(criteria);
            }
            bind = true;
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
            let previous_base = data["base"].clone();
            change(&state(db, id)?, &mut data, &field, value.trim())?;
            bind = previous_base != data["base"];
            changed = true;
        }
        Command::Approve { stamp: token } => {
            ensure!(
                stamp == token && !stamp.is_empty(),
                "preview changed. Check the latest assignment"
            );
            if stage == "draft" {
                ensure!(
                    !room_paused(db, id)?,
                    "Room paused. Resume the room to continue."
                );
                let view = state(db, id)?;
                let reference = text(&data["reference"]);
                // Approved work keeps its wording. A draft needs the current one.
                let current = reference == "direct"
                    || source(&view)?[reference] == data["choices"][reference];
                ensure!(
                    current
                        && digest(&data)? == stamp
                        && matches!(text(&view["phase"]), "open" | "decided")
                        && current_source(&view, &data)?,
                    "decision or revision changed. Cancel and prepare a new draft"
                );
                ensure!(
                    missing(&data).is_empty(),
                    "incomplete assignment. Fill the missing fields"
                );
                if data["base"] != view["revision"] {
                    let base = text(&data["base"]);
                    let path = working_copy(db, id, base)?.context("This room has no working copy for the point commit. Choose the room commit.",
                    )?;
                    crate::verify_checkout(std::path::Path::new(&path), base)
                        .context("Check the working copy for the point commit before approval.")?;
                }
                if data["transport"] == "native" {
                    ensure!(
                        policy(text(review_base(&data)))?.as_ref() == Some(&data["policy"]),
                        "policy or engine changed. Prepare a new draft"
                    );
                    check_red_green(&data)?;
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
        Command::Answer {
            text: answer,
            expected,
        } => {
            ensure!(
                stage == "held"
                    && data["follow_up"] == true
                    && result["awaiting_answer"] == true
                    && expected
                        .as_deref()
                        .is_some_and(|s| result["answer_stamp"] == s),
                "No matching question. Check the latest assignment"
            );
            clean(&answer)?;
            let question = result["history"]
                .as_array_mut()
                .and_then(|a| a.last_mut())
                .filter(|q| q["verdict"] == "question" && q["answer"].is_null())
                .context("No open question")?;
            let now: i64 = db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
            let asked = question["asked_at"]
                .as_i64()
                .context("Missing question time")?;
            question["answer"] = json!(answer);
            question["answered_at"] = json!(now);
            let step = next(&data, &result)?.context("No call needed")?;
            verify_state(db, &data, &stamp)?;
            ensure!(
                policy(text(review_base(&data)))?.as_ref() == Some(&data["policy"]),
                "Project permissions changed. Check the assignment"
            );
            let deadline = result["deadline"].as_i64().context("Missing deadline")?;
            ensure!(deadline > asked, "Approved time elapsed");
            result["deadline"] = json!(deadline + (now - asked).max(0));
            result["next"] = step["role"].clone();
            result["message"] = json!("Owner answered. Continue with the same profile.");
            stage = if result["pause"] == true {
                "paused"
            } else {
                "queued"
            }
            .into();
            changed = true;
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
                let mut r: Value = serde_json::from_str(
                    row.get::<_, Option<String>>(3)?
                        .as_deref()
                        .unwrap_or("null"),
                )?;
                normalize_questions(&mut r);
                let findings: Vec<_> = r["history"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|h| h["role"] == "reviewer" || h["verdict"] == "question")
                    .collect();
                let tests: Vec<_> = r["history"].as_array().into_iter().flatten()
                    .filter(|h| h["red_green"].is_string() || h["changed_tests"].is_array())
                    .map(|h| json!({"revision":h["revision"],"changed_tests":h["changed_tests"],"red_green":h["red_green"],"red_green_output":h["red_green_output"]})).collect();
                out.push(json!({"ticket":row.get::<_,String>(0)?,"state":row.get::<_,String>(1)?,"task":p["task"],"base":review_base(&p),"findings":findings,"tests":tests,"accepted":r["accepted"],"acceptance_reason":r["acceptance_reason"],"adopted":r["adopted"]}));
            }
            let mut out = json!(out);
            crate::secrets::Scan::default().fields("history", &mut out);
            return Ok(out);
        }
        Command::Accept {
            revision,
            reason,
            stamp: token,
        } => {
            ensure!(
                stage == "complete"
                    && token == stamp
                    && result["revision"] == revision
                    && result["reviewed"] == revision,
                "only the current reviewed revision can be accepted"
            );
            ensure!(
                next(&data, &result)?.is_none(),
                "Missing required review on the current reviewed revision"
            );
            ensure!(
                policy(text(review_base(&data)))?.as_ref() == Some(&data["policy"]),
                "policy changed. Review the current authority first"
            );
            verify_state(db, &data, &stamp)?;
            super::verify_checkout(std::path::Path::new(text(&result["checkout"])),&revision)
               .context("checkout changed since review. Inspect it and submit the new revision for review")?;
            if !file_rules(&data).is_empty() {
                let required = crate::workspace::required_reviews(
                    std::path::Path::new(text(&result["checkout"])),
                    &data,
                    &revision,
                )?;
                ensure!(
                    result["history"]
                        .as_array()
                        .and_then(|h| h.iter().rfind(|r| r["role"] == "writer"))
                        .is_some_and(|writer| writer["reviewers"].as_array() == Some(&required)),
                    "Required reviews changed on the current reviewed revision"
                );
            }
            result["accepted"] = json!(revision);
            if let Some(reason) = reason.filter(|s| !s.trim().is_empty()) {
                super::valid(&reason)?;
                result["acceptance_reason"] = json!(reason);
            }
            result["message"] =
                json!("Owner accepted the local revision. The source project is unchanged.");
            stage = "accepted".into();
            changed = true;
        }
        Command::Pause if stage == "held" && result["limit_job"].is_string() => {
            crate::continuation::cancel(db, id, "Assignment paused")?;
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
        Command::ResumeWith(_) => bail!("Use the engine to schedule a continuation"),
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
    end_question(&stage, &mut result);
    if changed {
        if stage == "draft" {
            if !text(&data["criteria"]).is_empty() {
                points::validate_criteria(text(&data["criteria"]))?;
            }
            if bind {
                let allowed = if let Some(base) = data["base"].as_str() {
                    policy(base)?
                } else {
                    None
                };
                if let Some(p) = &allowed {
                    ensure!(
                        p["base"].is_null() || p["base"] == data["base"],
                        "The work policy names another base"
                    );
                }
                data["transport"] = json!(if allowed.is_some() {
                    "native"
                } else {
                    "rehearsal"
                });
                data["policy"] = json!(allowed);
                if file_rules(&data).is_empty()
                    && data["custom_budget"] == true
                    && !data["base"].is_null()
                {
                    data["budget"] = json!(data["budget"].as_u64().unwrap_or(4).min(8));
                }
            }
            if data["custom_budget"] != true {
                // Without file rules four calls are the least.
                let least = if file_rules(&data).is_empty() { 4 } else { 0 };
                data["budget"] = json!(calls(&data).max(least));
            }
            // Without a base the project and its test are still open.
            if !data["base"].is_null() {
                check_red_green(&data)?;
            }
            data["version"] = json!(data["version"].as_u64().unwrap_or(0) + 1);
            data["secrets"] = json!(crate::secrets::Scan::default().assignment(&mut data.clone()));
            stamp = digest(&data)?;
        }
        db.execute("INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES(?,?,?,?,?,?)
            ON CONFLICT(ticket) DO UPDATE SET state=excluded.state,plan=excluded.plan,stamp=excluded.stamp,result=excluded.result,changed=unixepoch()",
            params![text(&data["ticket"]),id,stage,serde_json::to_string(&data)?,stamp,if result.is_null(){None}else{Some(result.to_string())}])?;
        event(db, id, &format!("assignment {stage}"), None, "owner")?;
    }
    normalize_questions(&mut result);
    if stage == "queued" && room_paused(db, id)? {
        result["message"] = json!("Room paused. Resume the room to continue.");
    }
    let mut description = summary(&data);
    let mut pending = Vec::new();
    if data["transport"] == "native" && !result.is_null() {
        description.push_str(&format!(
            "\n{} calls · {} · {}\n{}",
            result["started"],
            stage,
            text(&result["next"]),
            text(&result["message"])
        ));
        if result["base_test"]["test_status"] == "failed" {
            description.push_str("\nProject test already fails on the base.");
        }
        if result["awaiting_answer"] == true {
            if let Err(e) = answerable(&data, &result) {
                description.push_str(&format!(
                    "\n{e}. An answer cannot continue this assignment. Stop it and plan again."
                ));
                result["awaiting_answer"] = json!(false);
            } else {
                description.push_str("\nUse answer TEXT to continue. This uses one call.");
            }
        }
        if let Some(reason) = result["acceptance_reason"].as_str() {
            description.push_str(&format!("\nAcceptance reason · {reason}"));
        }
        for taken in result["adopted"].as_array().into_iter().flatten() {
            description.push_str(&format!(
                "\nAdopted as branch {} in {}",
                text(&taken["branch"]),
                text(&taken["source"])
            ));
            if let Some(commit) = taken["commit"].as_str() {
                description.push_str(&format!(
                    " · commit {commit}, same content as the reviewed commit {}",
                    text(&taken["revision"])
                ));
            }
        }
        for record in result["history"].as_array().into_iter().flatten() {
            if record["role"] == "writer" {
                pending = record["reviewers"].as_array().cloned().unwrap_or_default();
            }
            if record["native"]["family_mismatch"] == true {
                description.push_str(&format!("\n{}", text(&record["native"]["model_note"])));
            }
            if record["verdict"] == "fix" {
                pending.clear();
                description.push_str(if result["reviewed"].is_string() {
                    "\nResolved on subsequent review"
                } else {
                    "\nOpen finding"
                });
            }
            if let Some(answer) = record["answer"].as_str() {
                description.push_str(&format!(
                    "\n{} question · {}\nOwner answer · {answer}",
                    text(&record["role"]),
                    text(&record["finding"])
                ));
                continue;
            }
            if record["role"] == "reviewer" {
                pending.retain(|v| v["profile"] != record["profile"]);
                let stated = record["coverage"]
                    .as_object()
                    .is_some_and(|c| !c.is_empty());
                description.push_str(&format!(
                    "\n{} · {} · {}{}\n{}",
                    review_label(&data, record),
                    text(&record["verdict"]),
                    text(&record["revision"]),
                    if stated { "" } else { " · no coverage stated" },
                    text(&record["finding"])
                ));
                if record["verdict"] == "question" {
                    let (reason, step) = question_reason(record);
                    description.push_str(&format!("\nReason · {reason}. {step}"));
                }
                if stated {
                    let coverage = super::coverage_text(&record["coverage"]);
                    description.push_str(&format!("\n{coverage}"));
                }
            } else {
                description.push_str(&format!(
                    "\nwriter {} {}",
                    text(&record["revision"]),
                    text(&record["tests"])
                ));
                if record["red_green"].is_string() {
                    description.push_str(&format!("\n{}", red_green_text(record)));
                }
            }
        }
        // Only the latest account counts. Older ones would push the verdicts off the screen.
        if let Some(summary) = result["history"]
            .as_array()
            .and_then(|h| h.iter().rfind(|r| r["role"] == "writer"))
            .and_then(|w| w["summary"].as_str())
        {
            description.push_str(&format!("\nWriter summary · {summary}"));
        }
        for review in &pending {
            description.push_str(&format!("\n{} · no verdict", review_label(&data, review)));
        }
    }
    let table = criterion_table(&data, &result);
    if let Some(t) = &table {
        description += &format!("\n{t}");
    }
    let mut order = json!({"state":stage,"stamp":stamp,"missing":missing(&data),"summary":description,"plan":data,"result":result});
    crate::continuation::annotate(db, id, &mut order)?;
    if let Some(table) = table {
        order["criterion_table"] = json!(table);
    }
    if let Some(ticket) = order["plan"]["ticket"].as_str() {
        let limits = crate::limits::work(db, id, ticket)?;
        if !limits.is_empty() {
            order["limits"] = json!(limits);
        }
    }
    if stage == "running" && data["delegated"] == true {
        order["progress"] = running(db, id)?;
    }
    // Keep status and cancellation available even if the checkout disappeared.
    if stage == "complete"
        && data["transport"] == "native"
        && result["revision"] == result["reviewed"]
        && next(&data, &result).is_ok_and(|step| step.is_none())
        && let Ok(diff) = crate::workspace::reviewed_diff(
            std::path::Path::new(text(&result["checkout"])),
            text(review_base(&data)),
            text(&result["reviewed"]),
        )
    {
        order["diff"] = diff;
    }
    if !file_rules(&data).is_empty() {
        order["possible_calls"] = json!(calls(&data));
        order["pending_reviews"] = json!(pending);
    }
    if stage == "draft" {
        if data["transport"] == "native" {
            order["summary"] = json!(format!("{}\n{WAITING}", text(&order["summary"])));
        }
        order["seat_profiles"] = json!(seat_profiles(&state(db, id)?));
        if text(&data["base"]).is_empty()
            && let Some(commit) = data["choices"][text(&data["reference"])]["revision"].as_str()
        {
            // Approval checks the same.
            let copy = working_copy(db, id, commit)?;
            order["point_copy"] = json!(copy.is_some_and(|path| {
                crate::verify_checkout(std::path::Path::new(&path), commit).is_ok()
            }));
        }
        crate::secrets::Scan::default().assignment_preview(&mut order);
    } else {
        crate::secrets::Scan::default().assignment(&mut order["plan"]);
    }
    // Every text that leaves the engine, whatever a later release adds. The record stays.
    crate::secrets::Scan::default().fields("assignment", &mut order);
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
/// A point keeps its text for one assessment, so its version and basis tell
/// whether it changed. The basis holds the commit if somebody read one. The wording of
/// the task and the commit named for a quoted argument can differ between releases.
fn same_point(current: &Value, approved: &Value) -> bool {
    approved.is_object()
        && current.is_object()
        && ["version", "fingerprint"]
            .iter()
            .all(|k| current[k] == approved[k])
}
fn current_source(view: &Value, plan: &Value) -> Result<bool> {
    let room = plan.get("room_revision").unwrap_or(&plan["base"]);
    let reference = text(&plan["reference"]);
    let approved = &plan["choices"][reference];
    let checked = &approved["revision"];
    // A direct task depends on no decision in the room.
    let current = &source(view)?[reference];
    let unchanged = reference == "direct"
        || (!approved.is_null() && current == approved)
        || same_point(current, approved);
    Ok(*room == view["revision"]
        && unchanged
        && (plan["base"] == *room || (checked.is_string() && plan["base"] == *checked)))
}

fn room_paused(db: &Connection, id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT phase='open' AND paused FROM reviews WHERE id=?",
        [id],
        |r| r.get(0),
    )?)
}

pub fn verify_state(db: &Connection, p: &Value, stamp: &str) -> Result<()> {
    ensure!(
        !room_paused(db, text(&p["room"]))?,
        "Room paused. Resume the room to continue."
    );
    verify_handover(db, p, stamp)
}

/// The worker checks for a room pause when it claims each step.
pub fn verify_handover(db: &Connection, p: &Value, stamp: &str) -> Result<()> {
    let v = state(db, text(&p["room"]))?;
    ensure!(
        digest(p)? == stamp
            && current_source(&v, p)?
            && matches!(text(&v["phase"]), "open" | "decided"),
        "room, decision or approved scope changed"
    );
    if p["delegated"] == true {
        // A source name can be registered again for another checkout of the same commit.
        let root: String = db.query_row(
            "SELECT root_key FROM review_sources WHERE review=?",
            [text(&p["room"])],
            |r| r.get(0),
        )?;
        ensure!(
            crate::sources::list(db)?
                .iter()
                .any(|e| p["policy"]["source"] == e.name
                    && crate::project::root_key(&e.path) == root),
            "The permitted checkout changed"
        );
    }
    validate_targets(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assignment_header_keeps_the_rest_of_the_preview() {
        let mut plan = draft("Fix", &json!("abc"));
        plan["task"] = json!("Reject -----BEGIN PRIVATE KEY-----");
        plan["criteria"] = json!("Explain the error");
        plan["transport"] = json!("native");
        let mut order = json!({"summary":summary(&plan),"plan":plan});
        crate::secrets::Scan::default().assignment_preview(&mut order);
        let shown = text(&order["summary"]);
        assert!(shown.contains("Reject [removed]"));
        assert!(shown.contains("Explain the error") && shown.contains("Project test sandboxed"));
    }

    fn decided() -> Value {
        json!({"phase":"decided","material":{"project_revision":"abc"},"revision":"abc",
            "setup":{"criteria":"General"},"decision":"Fix the guide",
            "record":{"scope":"README","acceptance":"Show installation"}})
    }

    #[test]
    fn decision_reference_keeps_owner_edits() -> Result<()> {
        let view = decided();
        let mut direct = plan(&view, "Fix".into(), true)?;
        change(&view, &mut direct, "reference", "decision")?;
        assert_eq!(direct["scope"], "README");
        assert_eq!(direct["criteria"], "Show installation");
        for scope in ["docs", TEXT_SCOPE] {
            let mut edited = plan(&view, "Fix".into(), true)?;
            change(&view, &mut edited, "scope", scope)?;
            change(&view, &mut edited, "criteria", "Show usage")?;
            change(&view, &mut edited, "reference", "decision")?;
            assert_eq!(edited["scope"], scope);
            assert_eq!(edited["criteria"], "Show usage");
        }
        Ok(())
    }

    #[test]
    fn direct_criteria_prefer_the_decision() -> Result<()> {
        let mut view = decided();
        assert_eq!(
            plan(&view, "Fix".into(), true)?["criteria"],
            "Show installation"
        );
        view["record"]["acceptance"] = Value::Null;
        assert_eq!(plan(&view, "Fix".into(), true)?["criteria"], "General");
        Ok(())
    }

    #[test]
    fn stopping_room_cancels_its_assignment() -> Result<()> {
        for (before, after) in [
            ("running", "cancelled"),
            ("held", "cancelled"),
            ("complete", "cancelled"),
            ("draft", "cancelled"),
            ("uncertain", "uncertain"),
        ] {
            let dir = tempfile::tempdir()?;
            let mut db = crate::open(&dir.path().join("db"))?;
            db.execute_batch(r#"INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',1,0,'open');
                INSERT INTO participants VALUES('r','a','p','A','local-owner');
                INSERT INTO jobs(job,review,seat,state,question,path) VALUES('j','r','a','done','q','');
                INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES
                ('t','r','running','{"ticket":"t","reference":"direct"}','s','{}');"#)?;
            db.execute("UPDATE work_orders SET state=?", [before])?;
            crate::apply(&mut db, crate::Action::Stop { id: "r".into() })?;
            let state: String = db.query_row("SELECT state FROM work_orders", [], |r| r.get(0))?;
            assert_eq!(state, after);
        }
        Ok(())
    }

    #[test]
    fn assignment_file_limits_are_visible() {
        let mut plan = draft("Fix", &json!("abc"));
        plan["transport"] = json!("native");
        let shown = summary(&plan);
        assert!(shown.contains("dotfiles") && shown.contains("agent instruction files"));
    }

    #[test]
    fn latest_assignment_verdicts_survive_export() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        let plan = json!({"criteria":"Help\nTests","reviewer":"primary","reference":"decision"});
        let result = json!({"history":[{"role":"writer"},{"role":"reviewer","profile":"old"},{"role":"writer"},
            {"role":"reviewer","verdict":"pass","criteria":crate::criterion_verdicts("Help\nTests","C1 met: guide\nC2 not met: tests")},
            {"role":"reviewer","profile":"extra","verdict":"pass","criteria":crate::criterion_verdicts("Help\nTests","C1 met: guide")}]});
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',0,0,'decided');")?;
        db.execute("INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('t','r','complete',?,'s',?)",params![plan.to_string(),result.to_string()])?;
        let order = apply(&db, "r", Command::Status, None)?;
        assert_eq!(order["state"], "complete");
        assert!(order["summary"].as_str().unwrap().contains("Owner note"));
        let export = acceptances(&db, "r")?;
        assert!(export.contains("Criterion | primary | extra\n    C2 | not met | not checked"));
        assert!(!export.contains("old") && !export.contains("Assignment state"));
        for state in ["held", "cancelled"] {
            db.execute("UPDATE work_orders SET state=?", [state])?;
            let export = acceptances(&db, "r")?;
            assert!(export.contains("C2 | not met | not checked"), "{state}");
            assert!(export.contains(&format!("Assignment state · {state}")));
        }
        // One criterion or no answer yet: no table, but still a state.
        db.execute(
            "UPDATE work_orders SET plan=json_set(plan,'$.criteria','Help')",
            [],
        )?;
        assert_eq!(acceptances(&db, "r")?, "\nAssignment state · cancelled\n");
        // A draft that was never approved leaves nothing.
        db.execute("UPDATE work_orders SET result=NULL", [])?;
        assert_eq!(acceptances(&db, "r")?, "");
        Ok(())
    }

    #[test]
    fn status_offers_an_answer_only_with_calls_left() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',0,0,'decided');")?;
        let result = json!({"started":1,"revision":"abc","awaiting_answer":true,"answer_stamp":"a",
            "history":[{"role":"writer","profile":"w","revision":"abc","verdict":"question","finding":"Which?"}]});
        for (budget, possible) in [(2, false), (3, true)] {
            let plan = json!({"follow_up":true,"transport":"native","writer":"w","reviewer":"r","budget":budget,"fixes":0,"choices":{}});
            db.execute("INSERT OR REPLACE INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('t','r','held',?,'s',?)",
                params![plan.to_string(), result.to_string()])?;
            let order = apply(&db, "r", Command::Status, None)?;
            let shown = text(&order["summary"]);
            assert_eq!(shown.contains("Use answer TEXT"), possible, "{shown}");
            assert_eq!(shown.contains("Need 2 calls, 1 left"), !possible, "{shown}");
            assert_eq!(order["result"]["awaiting_answer"], possible);
            assert_eq!(notice(&plan, &result)["awaiting_answer"], possible);
        }
        // Stopping the room only sets the state.
        db.execute("UPDATE work_orders SET state='cancelled'", [])?;
        let order = apply(&db, "r", Command::Status, None)?;
        assert!(!text(&order["summary"]).contains("Use answer TEXT"));
        assert!(order["result"].get("answer_stamp").is_none());
        assert_eq!(order["result"]["history"][0]["finding"], "Which?");
        Ok(())
    }

    #[test]
    fn a_notice_names_the_hold_reason_and_no_failure_without_a_verdict() {
        for (message, reason) in [
            (
                "src/config.yml is outside the permitted files. Does the owner authorize it?",
                "src/config.yml is outside the permitted files",
            ),
            (
                "x.json: JSON validation failed",
                "x.json: JSON validation failed",
            ),
            (
                "Binary change outside the text-only scope: a.bin",
                "Binary change outside the text-only scope",
            ),
            (
                "Owner decision required. Private text",
                "Owner decision required",
            ),
            ("Reviewed.", "Reviewed"),
        ] {
            let told = notice(&json!({}), &json!({"message":message}));
            assert_eq!(told["reason"], reason);
        }
        for (status, passed) in [
            ("failed", json!(false)),
            ("timeout", Value::Null),
            ("stopped", Value::Null),
            ("unavailable", Value::Null),
        ] {
            let result =
                json!({"history":[{"role":"writer","tests_passed":false,"test_status":status}]});
            assert_eq!(notice(&json!({}), &result)["passed"], passed, "{status}");
        }
    }

    #[test]
    fn pasted_tabs_and_windows_line_ends_are_text() {
        for text in ["\tlet a = 1;", "one\r\ntwo"] {
            clean(text).unwrap();
        }
        for text in ["a\rb", "a\u{1b}[2J"] {
            let err = clean(text).unwrap_err().to_string();
            assert!(err.contains("control characters"), "{err}");
        }
        assert!(clean(" ").is_err() && clean(&"a".repeat(4097)).is_err());
    }

    #[test]
    fn a_draft_tells_whether_the_point_commit_has_a_working_copy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        let copy = dir.path().join("copy");
        let git = |args: &[&str]| -> Result<String> {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(&copy)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(args)
                .output()?;
            ensure!(out.status.success(), "{args:?}");
            Ok(String::from_utf8(out.stdout)?.trim().to_owned())
        };
        std::fs::create_dir(&copy)?;
        git(&["init", "-q", "--template="])?;
        std::fs::write(copy.join("a"), "one")?;
        git(&["add", "a"])?;
        git(&["commit", "-qm", "base", "--no-gpg-sign"])?;
        let point = git(&["rev-parse", "HEAD"])?;
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','room',0,0,'decided');
            INSERT INTO jobs(job,review,seat,path,question,state) VALUES('j','r','a','','q','done');")?;
        db.execute("UPDATE jobs SET path=?", [copy.to_str()])?;
        let mut plan = draft("fix it", &json!("room"));
        plan["choices"] = json!({"p1":{"task":"Fix P1","revision":point}});
        choose(&mut plan, "p1")?;
        db.execute(
            "INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES('t','r','draft',?,'s')",
            [plan.to_string()],
        )?;
        let offered = || anyhow::Ok(apply(&db, "r", Command::Status, None)?["point_copy"].clone());
        assert_eq!(offered()?, false);
        db.execute("UPDATE reviews SET revision=?", [&point])?;
        assert_eq!(offered()?, true);
        // Approval refuses a changed or missing copy, so it is no choice either.
        std::fs::write(copy.join("a"), "two")?;
        assert_eq!(offered()?, false);
        // Another seat can still hold a clean one.
        let other = dir.path().join("other");
        let (from, to) = (copy.to_str().unwrap(), other.to_str().unwrap());
        git(&["clone", "-q", "--template=", from, to])?;
        db.execute(
            "INSERT INTO jobs(job,review,seat,path,question,state) VALUES('k','r','b',?,'q','done')",
            [to],
        )?;
        assert_eq!(offered()?, true);
        std::fs::remove_dir_all(&other)?;
        assert_eq!(offered()?, false);
        std::fs::remove_dir_all(&copy)?;
        assert_eq!(offered()?, false);
        Ok(())
    }

    #[test]
    fn approval_in_a_paused_room_names_the_pause() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase,paused) VALUES('r','q','room',0,0,'open',1);
            INSERT INTO jobs(job,review,seat,path,question,state) VALUES('j','r','a','','q','done');")?;
        let mut plan = draft("fix it", &json!("room"));
        plan["ticket"] = json!("t");
        plan["reference"] = json!("direct");
        plan["task"] = json!("Fix it");
        plan["criteria"] = json!("password=hunter2secret is gone");
        plan["writer"] = json!("codex:a:low");
        plan["reviewer"] = json!("claude:b:low");
        plan["transport"] = json!("rehearsal");
        let stamp = digest(&plan)?;
        db.execute(
            "INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES('t','r','draft',?,?)",
            params![plan.to_string(), stamp],
        )?;
        let approve = || {
            let stamp = stamp.clone();
            apply(&db, "r", Command::Approve { stamp }, None)
        };
        let error = approve().unwrap_err().to_string();
        assert!(error.contains("Room paused"), "{error}");
        db.execute("UPDATE reviews SET paused=0", [])?;
        let order = approve()?;
        assert_eq!(order["state"], "rehearsed");
        assert!(!order.to_string().contains("hunter2secret"), "{order}");
        Ok(())
    }

    #[test]
    fn long_criterion_table_masks_credentials() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("state"))?;
        let plan = json!({"reference":"direct","reviewer":"r",
            "criteria":format!("{}\nUse password=hunter2secret here", "Check ".repeat(600))});
        let result = json!({"history":[{"role":"writer"},{"role":"reviewer","verdict":"pass"}]});
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',0,0,'decided');")?;
        db.execute("INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('t','r','accepted',?,'s',?)",
            params![plan.to_string(), result.to_string()])?;
        let order = apply(&db, "r", Command::Status, None)?;
        let table = text(&order["criterion_table"]);
        assert!(table.len() > 3400);
        assert!(table.contains("password=[removed]"));
        assert!(!order.to_string().contains("hunter2secret"));
        Ok(())
    }

    #[test]
    fn secrets_from_the_draft_stay_hidden_in_every_state() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("state"))?;
        let plan = json!({"ticket":"t","task":"Use password=hunter2secret here","criteria":"password=hunter2secret works",
            "scope":"password=hunter2secret","instruction":"password=hunter2secret","choices":{"P1":{"task":"password=hunter2secret"}},
            "writer":"w","reviewer":"r","policy":{"test":["password=hunter2secret"]}});
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',0,0,'decided');")?;
        for state in ["queued", "running", "cancelled", "accepted"] {
            db.execute("INSERT OR REPLACE INTO work_orders(ticket,review,state,plan,stamp,result) VALUES('t','r',?,?,'s',?)",
                params![state, plan.to_string(), json!({"history":[],"started":0}).to_string()])?;
            let order = apply(&db, "r", Command::Status, None)?;
            assert_eq!(order["state"], state);
            assert!(
                !order.to_string().contains("hunter2secret"),
                "{state}: {order}"
            );
        }
        let record = apply(&db, "r", Command::History, None)?;
        assert_eq!(record[0]["task"], "Use password=[removed] here");
        let told = notice(&plan, &json!({"history":[]}));
        assert_eq!(told["task"], "Use password=[removed] here");
        Ok(())
    }

    #[test]
    fn question_reasons_include_one_action_and_default_to_other() {
        for (input, expected, action) in [
            ("permission", "permission", "Extend"),
            ("requirements", "requirements", "Answer"),
            ("environment", "environment", "Repair"),
            ("unknown", "other", "Answer"),
            ("", "other", "Answer"),
        ] {
            let mut r = json!({"history":[{"verdict":"question"}]});
            if !input.is_empty() {
                r["history"][0]["reason"] = json!(input);
            }
            normalize_questions(&mut r);
            assert_eq!(r["history"][0]["reason"], expected);
            assert!(
                r["history"][0]["next_step"]
                    .as_str()
                    .unwrap()
                    .starts_with(action)
            );
        }
    }

    #[test]
    fn old_reviews_resume_without_a_profile_or_test_flag() -> Result<()> {
        let plan = json!({"writer":"w","reviewer":"r","budget":4,"fixes":1});
        let mut r = json!({"revision":"one","started":1,"history":[{"role":"writer","revision":"one","tests":"ok"}]});
        assert_eq!(next(&plan, &r)?.unwrap()["profile"], "r");
        r["history"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":"reviewer","revision":"one","verdict":"pass"}));
        r["started"] = json!(2);
        assert!(next(&plan, &r)?.is_none());
        r["history"][1]["verdict"] = json!("fix");
        assert_eq!(next(&plan, &r)?.unwrap()["profile"], "w");
        Ok(())
    }

    #[test]
    fn file_review_rules_and_corrections() -> Result<()> {
        let profiles = vec!["claude:fixture:high".to_string()];
        let rule = |path: &str| format!("{path}={}", profiles[0]);
        for bad in [
            "",
            "-x",
            "/a",
            "a/",
            "a//b",
            "a/../b",
            "x/.b",
            "a?",
            "white space",
            &"a".repeat(241),
        ] {
            assert!(check_review_files(&[rule(bad)], &profiles).is_err());
        }
        assert!(check_review_files(&[rule("scripts/deploy.sh")], &profiles).is_ok());
        assert!(check_review_files(&["core=codex:fixture:high".into()], &profiles).is_err());
        assert!(check_review_files(&vec![rule("a"); 9], &profiles).is_err());
        let all: Vec<_> = (0..8).map(|i| format!("core=r{i}")).collect();
        assert_eq!(
            calls(&json!({"reviewer":"a","fixes":3,"policy":{"review_files":all}})),
            40
        );
        let mut plan = json!({"reviewer":"a","writer":"w","budget":6,"fixes":1,
            "policy":{"review_files":["core=b","core/file=b","core=a","other=c"]}});
        let matches = reviewers(&plan, Some("core/file\0other-file\0"));
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0]["paths"], json!(["core"]));
        assert_eq!(matches[1]["paths"], json!(["core", "core/file"]));
        let mut r = json!({"revision":"one","started":1,"history":[{"role":"writer","revision":"one","tests":"ok","tests_passed":true,"reviewers":matches}]});
        plan["budget"] = json!(2);
        assert!(next(&plan, &r).unwrap_err().to_string().contains("budget"));
        plan["budget"] = json!(6);
        assert_eq!(next(&plan, &r)?.unwrap()["profile"], "a");
        r["history"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":"reviewer","revision":"one","profile":"a","verdict":"pass"}));
        r["started"] = json!(2);
        assert_eq!(next(&plan, &r)?.unwrap()["profile"], "b");
        r["history"].as_array_mut().unwrap().push(json!({"role":"reviewer","revision":"one","profile":"b","verdict":"question","finding":"why"}));
        r["started"] = json!(3);
        assert!(next(&plan, &r).is_err());
        r["history"][2]["verdict"] = json!("fix");
        assert_eq!(next(&plan, &r)?.unwrap()["role"], "writer");
        r["history"].as_array_mut().unwrap().push(json!({"role":"writer","revision":"two","tests":"ok","tests_passed":true,"reviewers":reviewers(&plan,Some("other\0"))}));
        r["revision"] = json!("two");
        r["started"] = json!(4);
        assert_eq!(next(&plan, &r)?.unwrap()["profile"], "a");
        r["history"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":"reviewer","revision":"two","profile":"a","verdict":"pass"}));
        r["started"] = json!(5);
        assert_eq!(next(&plan, &r)?.unwrap()["profile"], "c");
        plan["task"] = json!("Check it\nPrivate excerpt\nEvidence");
        r["message"] = json!("Owner decision required. Private question");
        let summary = notice(&plan, &r);
        assert_eq!(summary["task"], "Check it");
        assert_eq!(
            summary["reviews"],
            json!([
            {"profile":"a","paths":[],"verdict":"pass"},{"profile":"c","paths":["other"]}])
        );
        assert_eq!(summary["passed"], true);
        assert_eq!(summary["reason"], "Owner decision required");
        assert!(!summary.to_string().contains("why"));
        r["history"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":"reviewer","revision":"two","profile":"c","verdict":"fix"}));
        r["started"] = json!(6);
        assert!(next(&plan, &r).is_err());
        Ok(())
    }

    #[test]
    fn red_green_is_bound_to_the_plan_and_the_reviewed_writer() -> Result<()> {
        let mut p = json!({"writer":"w","reviewer":"r","follow_up":true,"fixes":1,"budget":3});
        let stamp = digest(&p)?;
        change(&Value::Null, &mut p, "red-green", "on")?;
        assert_ne!(stamp, digest(&p)?);
        assert!(check_red_green(&p).is_err());
        p["policy"] = json!({"test":["check"]});
        check_red_green(&p)?;
        let mut r = json!({"started":1,"revision":"one","history":[{"role":"writer","tests_passed":true,"tests":"passed","revision":"one"}]});
        assert!(next(&p, &r).is_err());
        for status in ["proven", "could not run"] {
            r["history"][0]["red_green"] = json!(status);
            assert_eq!(next(&p, &r)?.unwrap()["role"], "reviewer");
        }
        for status in ["not proven", "no test files changed"] {
            p["fixes"] = json!(1);
            r["history"][0]["red_green"] = json!(status);
            assert_eq!(next(&p, &r)?.unwrap()["role"], "writer");
            p["fixes"] = json!(0);
            assert!(next(&p, &r).unwrap_err().to_string().contains(status));
            assert!(!tested(&p, &r["history"][0], &r["revision"]));
        }
        Ok(())
    }

    #[test]
    fn only_a_finished_failure_can_use_a_correction() -> Result<()> {
        let mut p = json!({"follow_up":true,"budget":3,"fixes":1,"writer":"w","reviewer":"r","policy":{"test":["check"]}});
        let mut r = json!({"started":1,"revision":"one","history":[{"role":"writer","revision":"one","tests":"failed","tests_passed":false,"test_status":"failed"}]});
        assert_eq!(next(&p, &r)?.unwrap()["profile"], "w");
        for (field, value) in [
            ("budget", json!(2)),
            ("fixes", json!(0)),
            ("follow_up", json!(false)),
        ] {
            let old = p[field].take();
            p[field] = value;
            assert!(next(&p, &r).is_err());
            p[field] = old;
        }
        for status in ["timeout", "unavailable", "stopped", "setup failed"] {
            r["history"][0]["test_status"] = json!(status);
            assert!(next(&p, &r).is_err());
        }
        Ok(())
    }

    #[test]
    fn answering_keeps_the_same_file_reviewer_and_counts_the_call() -> Result<()> {
        let mut p = json!({"follow_up":true,"budget":4,"fixes":0,"writer":"w","reviewer":"a","policy":{"review_files":["file=b"]}});
        let mut r = json!({"started":3,"revision":"one","history":[
            {"role":"writer","revision":"one","tests":"passed","tests_passed":true,"reviewers":[{"profile":"a"},{"profile":"b"}]},
            {"role":"reviewer","revision":"one","profile":"a","verdict":"pass"},
            {"role":"reviewer","revision":"one","profile":"b","verdict":"question","finding":"Why?","answer":"Because"}]});
        assert_eq!(next(&p, &r)?.unwrap()["profile"], "b");
        p["budget"] = json!(3);
        assert!(
            next(&p, &r)
                .unwrap_err()
                .to_string()
                .contains("Insufficient budget")
        );
        p["budget"] = json!(4);
        r["history"]
            .as_array_mut()
            .unwrap()
            .push(json!({"role":"reviewer","revision":"one","profile":"b","verdict":"pass"}));
        r["started"] = json!(4);
        assert!(next(&p, &r)?.is_none());
        assert_eq!(notice(&p, &r)["reviews"][1]["verdict"], "pass");
        Ok(())
    }

    #[test]
    fn a_review_cannot_override_a_failed_project_test() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("test.db"))?;
        db.execute(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase)
            VALUES('room','question','base',1,0,'decided')",
            [],
        )?;
        let plan = json!({"policy":{"test":["check"]}});
        let result = json!({"revision":"commit","reviewed":"commit","history":[
            {"role":"writer","revision":"commit","tests":"failed","tests_passed":false},
            {"role":"reviewer","revision":"commit","verdict":"pass"}]});
        db.execute(
            "INSERT INTO work_orders(ticket,review,state,plan,stamp,result,changed)
            VALUES('test','room','complete',?,'stamp',?,unixepoch()-30)",
            params![plan.to_string(), result.to_string()],
        )?;
        let accept = Command::Accept {
            reason: None,
            revision: "commit".into(),
            stamp: "stamp".into(),
        };
        let err = apply(&db, "room", accept, Some(plan["policy"].clone())).unwrap_err();
        assert!(err.to_string().contains("test must pass"));
        let waiting = crate::inbox::waiting(&db, None, 0)?;
        assert_eq!(waiting["items"][0]["kind"], "assignment");
        assert!(waiting["items"][0]["age"].as_i64().unwrap() >= 30);
        Ok(())
    }

    #[test]
    fn negated_requests_are_not_assignments() {
        for phrase in [
            "Codex do not implement this, Claude review it.",
            "Codex don't fix this, Claude review it.",
            "Codex should not implement this and Claude should not review it.",
            "Codex implementiere das nicht, Claude prüft.",
            "Kein Auftrag: Codex implementiert, Claude prüft.",
            "Please ensure that Codex does not implement this, Claude should review it.",
            "Make sure that Codex doesn't fix this, Claude should review it.",
        ] {
            assert!(!intent(phrase), "{phrase}");
        }
        for phrase in [
            "Codex fix the bug that does not save files, Claude review it.",
            "Codex fix the parser that does not build, Claude review it.",
            "Codex fix it so that Claude does not crash, Claude review it.",
            "Codex implementiert den Parser, aber ändert die Tests nicht, Claude prüft.",
            "Codex implement the parser and do not touch the tests, Claude review it.",
        ] {
            assert!(intent(phrase), "{phrase}");
        }
    }

    #[test]
    fn a_refused_profile_is_no_choice() {
        let view = json!({"participants":[{"seat":"a","label":"A"}],"jobs":[
            {"seat":"a","native":{"state":"done","provider":"codex","model":"works","effort":"low"}},
            {"seat":"a","omission":"missing","native":{"state":"done","provider":"claude","model":"refused","effort":"low"}}]});
        assert_eq!(seat_profiles(&view)["a"], "codex:works:low");
    }

    #[test]
    fn assignment_profile_by_label() {
        let view = json!({"participants":[{"seat":"a","label":"TeamLead"}],
            "jobs":[{"seat":"a","native":{"provider":"codex","model":"ModelA","effort":"high","state":"done"}}]});
        assert_eq!(profile(&view, "TeamLead").unwrap(), "codex:ModelA:high");
    }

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
            "Habt ihr Zugriff auf die Quellen?",
            "Habt ihr meine Quellen jetzt?",
            "Do you have my sources now?",
            "Do you have our source?",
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
            "Do you have sources for that?",
            "Do you have a source?",
            "Habt ihr eine Quelle?",
            "Habt ihr Quellen für das?",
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
            "Claude, review it once Codex finished implementing it.",
            "After Codex finished implementing it, Claude reviews it.",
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
            "Codex finished implementing the fix and Claude finished reviewing it yesterday.",
            "Codex is done implementing the change and Claude completed reviewing it.",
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
    fn a_refused_role_keeps_the_name_for_the_next_clause() {
        for phrase in [
            "Codex shouldn't review but implement. Claude shouldn't implement but review.",
            "Codex should not review, only implement. Claude should not implement, only review.",
            "Codex soll nicht prüfen, sondern implementieren. Claude prüft.",
            "Codex should not review, please, only implement. Claude reviews.",
        ] {
            assert!(intent(phrase), "{phrase}");
        }
        for phrase in [
            "Codex should not implement. Review it with Claude and fix it.",
            "Codex shouldn't implement this, Claude review it.",
            "Codex should not implement, only review. Claude should not review.",
            "Do not use Codex. Implement and review with Claude.",
            "Do not use Codex, implement and review with Claude.",
            "Codex should not review! Implement it and review it with Claude.",
            "Nimm nicht Codex. Implementiere das und prüf es mit Claude.",
        ] {
            assert!(!intent(phrase), "{phrase}");
        }
        assert!(intent(
            "Codex should not review v1.2, only implement. Claude reviews."
        ));
    }

    #[test]
    fn an_order_in_an_earlier_format_stays_approved() -> Result<()> {
        let mut view = json!({"revision":"abc","points":[{"number":1,"version":1,"status":"confirmed",
            "author":"a","question":"Which holds?","excerpt":"Zero passes.","revision":"abc",
            "against":{"author":"b","excerpt":"Zero fails."},
            "decisions":[{"evidence":"Statement 1 is correct."}]}]});
        let mut plan =
            json!({"base":"abc","room_revision":"abc","reference":"p1","choices":source(&view)?});
        plan["choices"]["p1"]["task"] =
            json!("P1 v1 · Which holds?\nZero passes.\nStatement 1 is correct.");
        assert!(current_source(&view, &plan)?);
        // Earlier versions named the copy that held only an argument.
        plan["choices"]["p1"]["revision"] = json!("copy");
        assert!(current_source(&view, &plan)?);
        view["points"][0]["finding"] = json!(true);
        plan["choices"] = source(&view)?;
        for (field, value) in [
            ("version", json!(2)),
            ("criterion", json!("Windows")),
            ("status", json!("rejected")),
            ("revision", json!("def")),
        ] {
            let old = view["points"][0][field].take();
            view["points"][0][field] = value;
            assert!(!current_source(&view, &plan)?, "{field}");
            view["points"][0][field] = old;
        }
        plan["reference"] = json!("p2");
        assert!(!current_source(&view, &plan)?);
        Ok(())
    }

    #[test]
    fn roles_respect_clauses_and_negation() {
        let v = json!({"participants":[{"seat":"a","label":"Lead"},{"seat":"b","label":"Second"}],
            "jobs":[{"seat":"a","native":{"provider":"claude","model":"sonnet","effort":"high","state":"done"}},
                    {"seat":"b","native":{"provider":"codex","model":"astra","effort":"high","state":"done"}}]});
        let (claude, codex) = ("claude:sonnet:high", "codex:astra:high");
        for phrase in [
            "Codex should not review, only implement. Claude should not implement, only review.",
            "Claude, do not implement, only review. Codex, do not review, only implement.",
            "Claude, don't implement, only review. Codex, don't review, only implement.",
            "Codex shouldn't review but implement. Claude shouldn't implement but review.",
            "Codex soll nicht prüfen, sondern implementieren. Claude soll nicht implementieren, sondern prüfen.",
            "Implement this with Codex, review it with Claude and fix what it finds.",
            "Implement with Codex, review with Claude",
            "Bau das mit Codex, prüf es mit Claude.",
            "Second, implementiere das und du, Lead, reviewst.",
            "Codex implementiert, Claude reviewt, was Codex geschrieben hat.",
        ] {
            assert_eq!(
                infer(&v, phrase),
                [codex.to_owned(), claude.to_owned()],
                "{phrase}"
            );
        }
        for phrase in [
            "Codex should not implement, Claude should not review.",
            "Codex implementiert das nicht, Claude prüft.",
            "Implement, Codex; review, Claude; then fix.",
            "Implement with Codex then review with Claude then fix.",
            "Implement the whole new parser module with Codex, review it and fix it with Claude.",
            "Codex should not implement. Review with Claude and fix.",
            "Do not use Codex. Implement and review with Claude.",
            "Do not use Codex, implement and review with Claude.",
            "Codex should not review! Implement it and review it with Claude.",
        ] {
            assert_eq!(
                infer(&v, phrase),
                [String::new(), String::new()],
                "{phrase}"
            );
        }
    }

    #[test]
    fn a_point_with_two_statements_assigns_both() -> Result<()> {
        let mut view = json!({"points":[{"number":1,"version":1,"status":"confirmed","author":"a",
            "question":"Which holds?","excerpt":"Zero passes.","revision":"abc",
            "against":{"author":"b","excerpt":"Zero fails."},
            "check_job":"check","decisions":[{"evidence":"The second statement is correct."}]}],
            "jobs":[{"job":"check"}]});
        let asked = |first: &str, second: &str| {
            json!(format!(
                "Which holds?\n\nStatement 1: {}\nStatement 2: {}",
                json!(first),
                json!(second)
            ))
        };
        view["jobs"][0]["question"] = asked("Zero passes.", "Zero fails.");
        assert_eq!(
            source(&view)?["p1"]["task"],
            "P1 v1 · Which holds?\nStatement 1 from A: Zero passes.\nStatement 2 from B: Zero fails.\nThe second statement is correct."
        );
        // An earlier version sent the statements in alphabetical order.
        view["jobs"][0]["question"] = asked("Zero fails.", "Zero passes.");
        assert_eq!(
            source(&view)?["p1"]["task"],
            "P1 v1 · Which holds?\nStatement 1 from B: Zero fails.\nStatement 2 from A: Zero passes.\nThe second statement is correct."
        );
        // Carried into a review of this point alone, its opening round asks about both.
        view["points"][0]["check_job"] = Value::Null;
        assert!(text(&source(&view)?["p1"]["task"]).contains("Statement 1 from B: Zero fails."));
        // The request of a check in the previous room is not at hand.
        view["jobs"][0]["question"] = json!("Review it.");
        assert_eq!(
            source(&view)?["p1"]["task"],
            "P1 v1 · Which holds?\nStatement from A: Zero passes.\nOpposing statement from B: Zero fails.\nThe second statement is correct."
        );
        view["points"][0].as_object_mut().unwrap().remove("against");
        assert_eq!(
            source(&view)?["p1"]["task"],
            "P1 v1 · Which holds?\nZero passes.\nThe second statement is correct."
        );
        Ok(())
    }

    #[test]
    fn a_draft_waits_for_its_base_and_keeps_the_budget() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        db.execute_batch("INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','room',0,0,'decided');")?;
        db.execute_batch("INSERT INTO jobs(job,review,seat,path,question,state) VALUES('j','r','a','','q','done');")?;
        let mut plan = draft("fix it", &json!("room"));
        plan["ticket"] = json!("t");
        plan["reviewer"] = json!("a");
        plan["choices"] = json!({"decision":"Fix it","p1":{"task":"Fix P1","revision":"point"}});
        plan["red_green"] = json!(true);
        choose(&mut plan, "decision")?;
        let ruled = json!({"test":["check"],"review_files":["core=b"]});
        plan["policy"] = ruled.clone();
        plan["transport"] = json!("native");
        plan["budget"] = json!(calls(&plan));
        db.execute(
            "INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES('t','r','draft',?,'s')",
            [plan.to_string()],
        )?;
        let set = |field: &str, value: &str, policy: &Value| {
            let cmd = Command::Set {
                field: field.into(),
                value: value.into(),
                expected: None,
            };
            apply(&db, "r", cmd, Some(policy.clone())).map(|o| o["plan"].clone())
        };
        // Without an explicit budget the draft follows the possible calls.
        let waiting = set("reference", "p1", &ruled)?;
        assert!(waiting["base"].is_null() && waiting["policy"].is_null());
        assert_eq!(set("base", "room", &ruled)?["budget"], 6);
        // The same without file reviews, but never below four calls.
        let plain = json!({"test":["check"]});
        set("reference", "p1", &plain)?;
        for (fixes, budget) in [("3", 8), ("0", 4), ("1", 4)] {
            set("fixes", fixes, &plain)?;
            assert_eq!(set("base", "room", &plain)?["budget"], budget);
            set("reference", "p1", &plain)?;
        }
        // The owner's budget survives while the base is open, even if set there.
        assert_eq!(set("budget", "3", &ruled)?["budget"], 3);
        assert_eq!(set("reference", "p1", &ruled)?["budget"], 3);
        assert_eq!(set("base", "point", &ruled)?["budget"], 3);
        set("reference", "decision", &ruled)?;
        set("reference", "p1", &ruled)?;
        assert_eq!(set("budget", "2", &ruled)?["budget"], 2);
        assert_eq!(set("base", "room", &ruled)?["budget"], 2);
        // A project without file reviews allows at most 8 calls.
        set("budget", "20", &ruled)?;
        assert_eq!(set("reference", "p1", &ruled)?["budget"], 20);
        assert_eq!(
            set("base", "room", &json!({"test":["check"]}))?["budget"],
            8
        );
        // With the base the project test is required again.
        set("reference", "p1", &ruled)?;
        let err = set("base", "room", &json!({"test":[]})).unwrap_err();
        assert!(err.to_string().contains("configured project test"));
        Ok(())
    }

    #[test]
    fn several_references_on_different_commits_leave_the_base_open() -> Result<()> {
        let mut view = decided();
        let point = json!({"number":1,"version":1,"status":"confirmed","author":"a","question":"Holds?",
            "excerpt":"claim","revision":view["revision"],"decisions":[{"evidence":"yes"}]});
        view["points"] = json!([point]);
        let same = plan(&view, "Fix it".into(), false)?;
        assert_eq!(
            (&same["base"], &same["reference"]),
            (&view["revision"], &json!(""))
        );
        view["points"][0]["revision"] = json!("point");
        let mut open = plan(&view, "Fix it".into(), false)?;
        assert!(open["base"].is_null());
        change(&view, &mut open, "reference", "decision")?;
        assert_eq!(open["base"], view["revision"]);
        Ok(())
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
