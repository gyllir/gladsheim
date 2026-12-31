//! What a room was opened with: recipients, limits and where they came from.
//! Every surface sends follow-ups to these recipients and shows the same limits.
use super::*;
use rusqlite::OptionalExtension;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub name: String,
    pub revision: String,
}
/// The recipients a Forseti plan is for, fixed when advice is asked: a later
/// change of the defaults never sends the question to other models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audience {
    pub pair: Vec<String>,
    pub turns: i64,
    pub hours: i64,
    #[serde(default)]
    pub source: String,
}
/// The plan a room was opened from. The same roles open one room per plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub room: String,
    pub roles: Vec<String>,
}
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    /// Where the recipients came from: home, project, a saved group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<Project>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advice: Option<Audience>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Plan>,
}

impl std::str::FromStr for Label {
    type Err = serde_json::Error;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        serde_json::from_str(s)
    }
}

pub(crate) struct Opening {
    pub profiles: Vec<String>,
    pub budget: i64,
    pub seconds: i64,
    pub label: Label,
}

pub(super) fn record(db: &Connection, id: &str, opening: &Opening) -> Result<()> {
    let label = &opening.label;
    let short = |s: &str| s.len() <= 512 && !s.chars().any(char::is_control);
    ensure!(
        label.source.as_deref().is_none_or(short)
            && label
                .project
                .as_ref()
                .is_none_or(|p| short(&p.name) && short(&p.revision)),
        "invalid launch label"
    );
    if let Some(advice) = &label.advice {
        defaults::validate_launch(
            &advice.pair,
            &advice.turns.to_string(),
            &advice.hours.to_string(),
            &meeting::Setup::default(),
        )?;
    }
    if let Some(plan) = &label.plan {
        ensure!(
            !followed(db, &plan.room)?.contains(&plan.roles),
            "These roles already opened a conversation from this plan"
        );
    }
    if opening.profiles.is_empty() && *label == Label::default() {
        return Ok(());
    }
    let mut settings = serde_json::to_value(label)?;
    settings["pair"] = json!(opening.profiles);
    settings["turns"] = json!(opening.budget);
    settings["hours"] = json!(opening.seconds.div_euclid(3600).max(1));
    if opening.seconds % 3600 != 0 {
        settings["seconds"] = json!(opening.seconds);
    }
    db.execute(
        "INSERT INTO launches(room,settings) VALUES(?,?)",
        params![id, settings.to_string()],
    )?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    pair: Vec<String>,
    turns: i64,
    hours: i64,
    label: Label,
}

/// Rooms from before schema 15: their bridge knew the recipients.
pub(super) fn keep(db: &Connection, view: &Value, kept: &str) -> Result<Value> {
    let kept: Kept = serde_json::from_str(kept).context("invalid record")?;
    let id = view["id"].as_str().context("missing room")?;
    let seats = view["participants"].as_array().map_or(0, Vec::len);
    ensure!(
        kept.pair.len() == seats && kept.turns > 0 && (1..=8760).contains(&kept.hours),
        "recipients do not match the room"
    );
    for spec in &kept.pair {
        defaults::parse_profile(spec)?;
    }
    let known: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM launches WHERE room=?)",
        [id],
        |r| r.get(0),
    )?;
    if !known {
        record(
            db,
            id,
            &Opening {
                profiles: kept.pair,
                budget: kept.turns,
                seconds: kept.hours * 3600,
                label: kept.label,
            },
        )?;
    }
    Ok(json!({"kept":!known}))
}

/// Role lists that already opened a conversation from this room's plan.
fn followed(db: &Connection, room: &str) -> Result<Vec<Vec<String>>> {
    let mut q = db.prepare(
        "SELECT json_extract(settings,'$.plan.roles') FROM launches WHERE json_extract(settings,'$.plan.room')=? ORDER BY rowid",
    )?;
    let rows = q
        .query_map([room], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
}

/// Sharing a room from the terminal fixes what the channel saw: the last client
/// of each seat and the project's name there. A seat only a session ever held
/// keeps its opening client, if it had one.
pub(super) fn shared(
    db: &Connection,
    view: &Value,
    pair: &[String],
    project: &Value,
) -> Result<()> {
    let mut launch = view["launch"].clone();
    launch
        .as_object_mut()
        .context("missing launch")?
        .remove("followed");
    for (i, spec) in pair.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
        launch["pair"][i] = json!(spec);
    }
    if project.is_object() {
        launch["project"] = project.clone();
    }
    if !launch["turns"].is_number() {
        // Opened without a client: what is left at sharing stands in for its limits.
        let now: i64 = db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
        let left = view["deadline"].as_i64().unwrap_or(now) - now;
        launch["turns"] = view["remaining"].clone();
        launch["hours"] = json!(((left + 3599) / 3600).max(1));
    }
    db.execute(
        "INSERT INTO launches(room,settings) VALUES(?1,?2) ON CONFLICT(room) DO UPDATE SET settings=?2",
        params![view["id"].as_str(), launch.to_string()],
    )?;
    Ok(())
}

/// `pair` has one entry per seat. A room from before this record answers with
/// the last client of each seat, or null for a seat no client ever held, and
/// without limits.
pub(super) fn annotate(db: &Connection, id: &str, view: &mut Value) -> Result<()> {
    let saved: Option<String> = db
        .query_row("SELECT settings FROM launches WHERE room=?", [id], |r| {
            r.get(0)
        })
        .optional()?;
    let mut launch = match saved {
        Some(text) => serde_json::from_str(&text)?,
        None => json!({"pair":[]}),
    };
    if launch["pair"].as_array().is_none_or(Vec::is_empty) {
        let seats = view["participants"].as_array().context("missing seats")?;
        let jobs = view["jobs"].as_array().context("missing jobs")?;
        let pair: Vec<Value> = seats
            .iter()
            .map(|p| {
                let last = jobs
                    .iter()
                    .rev()
                    .find(|j| j["seat"] == p["seat"] && j["native"].is_object());
                last.map_or(Value::Null, |j| json!(channel::profile_spec(&j["native"])))
            })
            .collect();
        launch["pair"] = json!(pair);
    }
    let followed = followed(db, id)?;
    if !followed.is_empty() {
        launch["followed"] = json!(followed);
    }
    view["launch"] = launch;
    Ok(())
}

/// Recipients of a follow-up in the room's own words: everyone, or one seat.
/// A seat held by a running session starts no client; `stand_in` or any client
/// of the room only fills its place, so the round still names one per seat.
pub fn recipients(view: &Value, seat: Option<&str>, stand_in: &str) -> Result<Vec<String>> {
    recipients_or(view, seat, || Ok(stand_in.into()))
}

/// The same with a stand-in that is looked up only where the room knows no client.
pub fn recipients_or(
    view: &Value,
    seat: Option<&str>,
    stand_in: impl Fn() -> Result<String>,
) -> Result<Vec<String>> {
    let pair = view["launch"]["pair"]
        .as_array()
        .context("missing recipients")?;
    let seats = view["participants"].as_array().context("missing seats")?;
    ensure!(
        pair.len() == seats.len(),
        "recipients do not match the room"
    );
    seats
        .iter()
        .zip(pair)
        .filter(|(p, _)| seat.is_none_or(|s| p["seat"] == s))
        .map(|(p, spec)| match spec.as_str() {
            Some(spec) => Ok(spec.to_owned()),
            None if p["session"] == true => pair
                .iter()
                .find_map(Value::as_str)
                .map_or_else(&stand_in, |spec| Ok(spec.to_owned())),
            None => anyhow::bail!(
                "No client known for seat {}. Send once from the terminal",
                p["seat"].as_str().unwrap_or_default().to_uppercase()
            ),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follow_ups_go_to_the_opening_recipients() -> Result<()> {
        let mut view = json!({"participants":[{"seat":"a"},{"seat":"b"}],
            "launch":{"pair":["claude:x:low","codex:y:low"]}});
        assert_eq!(recipients(&view, None, "")?.len(), 2);
        assert_eq!(recipients(&view, Some("b"), "")?, ["codex:y:low"]);
        let broken = || anyhow::bail!("invalid settings");
        assert_eq!(recipients_or(&view, None, broken)?.len(), 2);
        // Nobody guesses a model for a seat without one, unless no model runs there.
        view["launch"]["pair"][1] = Value::Null;
        assert!(recipients(&view, None, "home:z:low").is_err());
        view["participants"][1]["session"] = json!(true);
        assert_eq!(recipients(&view, Some("b"), "")?, ["claude:x:low"]);
        view["launch"]["pair"][0] = Value::Null;
        view["participants"][0]["session"] = json!(true);
        assert_eq!(recipients(&view, Some("a"), "home:z:low")?, ["home:z:low"]);
        Ok(())
    }
    #[test]
    fn a_room_keeps_what_it_was_opened_with() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        let opening = |roles: &[&str]| Opening {
            profiles: vec!["claude:x:low".into(), "codex:y:low".into()],
            budget: 7,
            seconds: 7200,
            label: Label {
                plan: Some(Plan {
                    room: "advice".into(),
                    roles: roles.iter().map(|s| s.to_string()).collect(),
                }),
                ..Default::default()
            },
        };
        for id in ["r", "s"] {
            db.execute("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES(?,'q','x',4,9)", [id])?;
        }
        record(&db, "r", &opening(&["Skeptic"]))?;
        assert!(
            record(&db, "s", &opening(&["Skeptic"])).is_err(),
            "one room per role list"
        );
        record(&db, "s", &opening(&["Architect"]))?;
        let mut view = json!({"id":"r","participants":[{"seat":"a"},{"seat":"b"}],"jobs":[]});
        annotate(&db, "r", &mut view)?;
        assert_eq!(
            (&view["launch"]["turns"], &view["launch"]["hours"]),
            (&json!(7), &json!(2))
        );
        assert!(view["launch"]["seconds"].is_null());
        db.execute("DELETE FROM launches WHERE room='s'", [])?;
        let short = Opening {
            seconds: 5400,
            ..opening(&["Architect"])
        };
        record(&db, "s", &short)?;
        let mut other = json!({"id":"s","participants":[{"seat":"a"},{"seat":"b"}],"jobs":[]});
        annotate(&db, "s", &mut other)?;
        assert_eq!(other["launch"]["seconds"], 5400);
        shared(
            &db,
            &view,
            &[String::new(), "codex:z:low".into()],
            &json!({"name":"demo","revision":"x"}),
        )?;
        annotate(&db, "r", &mut view)?;
        assert_eq!(
            view["launch"]["pair"],
            json!(["claude:x:low", "codex:z:low"])
        );
        assert_eq!(view["launch"]["project"]["name"], "demo");
        Ok(())
    }
}
