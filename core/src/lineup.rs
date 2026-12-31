//! Only portable presentation settings. In particular, do not persist a
//! serialized room, session, previous message, approval or source here.
use super::*;
use rusqlite::OptionalExtension;

pub(super) fn from_room(db: &Connection, id: &str) -> Result<Value> {
    let members = participants::list(db, id)?;
    ensure!(!members.is_empty(), "missing participants");
    let mut profiles = json!({});
    let mut profile=db.prepare("SELECT provider,model,effort FROM native_runs n JOIN jobs j USING(job)
        JOIN deliveries d USING(job) WHERE j.review=? AND seat=? AND j.state='done' AND d.state='done'
        AND n.job NOT IN (SELECT job FROM omissions) ORDER BY n.rowid DESC LIMIT 1")?;
    for member in &members {
        let seat = member["seat"].as_str().context("missing seat")?;
        if let Some(spec) = profile
            .query_row(params![id, seat], |row| {
                Ok(format!(
                    "{}:{}:{}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?
                ))
            })
            .optional()?
        {
            profiles[seat] = json!(spec);
        }
    }
    let settings = meeting::latest(db, id)?;
    let order:Option<String>=db.query_row("SELECT summary FROM round_turns JOIN jobs USING(job) WHERE review=? ORDER BY jobs.rowid DESC LIMIT 1",[id],|r|r.get(0)).optional()?;
    let purpose = discussion::purpose(db, id)?;
    let git_chat = purpose == "review"
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM round_turns WHERE first_job=(
        SELECT job FROM jobs WHERE review=? ORDER BY rowid LIMIT 1))",
            [id],
            |r| r.get::<_, bool>(0),
        )?;
    Ok(json!({
        "git_chat":git_chat,
        "size":members.len(),"purpose":purpose,
        "roles":settings.assignments(members.len()),
        "profiles":profiles,
        "order":match (discussion::standing(db, id)?, order.as_deref()) {
            (Some(Order::Together), _) | (None, Some(discussion::TOGETHER)) => "together",
            (Some(Order::D20), _) => "d20",
            (None, Some(s)) if s.starts_with("D20") => "d20",
            _ => "rotate",
        }
    }))
}
pub(super) fn last(db: &Connection, purpose: &str, size: usize) -> Result<Value> {
    let id:Option<String>=db.query_row("SELECT id FROM reviews r LEFT JOIN purposes p ON p.review=r.id WHERE coalesce(p.kind,'review')=? AND (SELECT count(*) FROM participants WHERE review=r.id)=?
        AND NOT EXISTS(SELECT 1 FROM events WHERE review=r.id AND kind='role advice')
        AND EXISTS(SELECT 1 FROM jobs WHERE review=r.id AND answer IS NOT NULL)
        AND NOT EXISTS(SELECT 1 FROM jobs WHERE review=r.id AND state!='done')
        ORDER BY r.rowid DESC LIMIT 1",params![purpose,size],|r|r.get(0)).optional()?;
    Ok(id
        .map(|i| from_room(db, &i))
        .transpose()?
        .unwrap_or(Value::Null))
}
pub(super) fn list(db: &Connection) -> Result<Value> {
    let mut q = db.prepare("SELECT name,settings FROM lineups ORDER BY name COLLATE NOCASE")?;
    let mut rows = q.query([])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let mut item: Value = serde_json::from_str(&r.get::<_, String>(1)?)?;
        item["name"] = json!(r.get::<_, String>(0)?);
        use sha2::{Digest, Sha256};
        item["version"] = json!(format!("{:x}", Sha256::digest(serde_json::to_vec(&item)?)));
        item["complete"] = json!(complete(&item));
        out.push(item);
    }
    Ok(Value::Array(out))
}

/// Every seat has a client, so the group can start as saved.
fn complete(group: &Value) -> bool {
    let size = group["size"].as_u64().unwrap_or(0) as usize;
    participants::SEATS
        .get(..size)
        .is_some_and(|s| !s.is_empty() && s.iter().all(|s| group["profiles"][s].is_string()))
}

/// `Name [H=provider:model:effort ...] | question`: the saved group with the
/// recipients of this one start. Null when no single complete group fits.
pub(super) fn choose(groups: &Value, text: &str) -> Value {
    let read = || -> Option<Value> {
        let (name, question) = text.split_once('|')?;
        let mut words: Vec<&str> = name.split_whitespace().collect();
        let mut swaps = std::collections::BTreeMap::new();
        while let Some((seat, spec)) = words.last().and_then(|w| w.split_once('=')) {
            let seat = seat.to_lowercase();
            if !participants::SEATS.contains(&seat.as_str())
                || defaults::parse_profile(spec).is_err()
            {
                break;
            }
            swaps.insert(seat, spec.to_owned());
            words.pop();
        }
        let name = words.join(" ").to_lowercase();
        let mut found = groups.as_array()?.iter().filter(|g| {
            complete(g) && g["name"].as_str().is_some_and(|n| n.to_lowercase() == name)
        });
        let mut group = found.next().filter(|_| found.next().is_none())?.clone();
        if question.trim().is_empty() || swaps.keys().any(|s| !group["profiles"][s].is_string()) {
            return None;
        }
        for (seat, spec) in &swaps {
            group["profiles"][seat] = json!(spec);
        }
        let pair: Vec<&Value> = participants::SEATS[..group["size"].as_u64()? as usize]
            .iter()
            .map(|s| &group["profiles"][s])
            .collect();
        Some(
            json!({"name":group["name"],"version":group["version"],"pair":pair,
            "swaps":swaps.keys().collect::<Vec<_>>(),"question":question.trim()}),
        )
    };
    read().unwrap_or(Value::Null)
}

impl Action {
    /// Apply a saved roster to a new discussion or an independent Git review.
    /// The caller supplies the current local catalog. Only role assignments
    /// cross the room boundary. The destination owns its source and limits.
    pub fn with_lineup(
        mut self,
        catalog: &Value,
        version: &str,
        profiles: &[String],
        swaps: &[String],
    ) -> Result<Self> {
        let group = catalog
            .as_array()
            .context("missing groups")?
            .iter()
            .find(|g| g["version"] == version)
            .context("group changed")?;
        let n = profiles.len();
        ensure!(
            swaps
                .iter()
                .all(|s| participants::SEATS[..n.min(participants::SEATS.len())]
                    .contains(&s.as_str())),
            "swap only seats of this group"
        );
        let seats = &participants::SEATS;
        ensure!(
            (1..=seats.len()).contains(&n) && group["size"] == n,
            "expected the saved participants"
        );
        let mut roles = meeting::Setup::default();
        for ((key, profile), slot) in seats.iter().zip(profiles).zip(roles.roles_mut()) {
            // A swapped seat keeps its saved role; the saved group itself never changes here.
            ensure!(
                group["profiles"][key] == *profile || swaps.iter().any(|s| s == key),
                "group profile changed"
            );
            *slot = serde_json::from_value(group["roles"][key].clone())?;
        }
        roles.validate()?;
        let (labels, setup) = match &mut self {
            Action::Chat {
                members,
                setup,
                order,
                brainstorm,
                ..
            } => {
                *brainstorm |= group["purpose"] == "brainstorm";
                if group["order"] == "d20" {
                    *order = Order::D20;
                } else if group["order"] == "together" {
                    *order = Order::Together;
                }
                (members, setup)
            }
            Action::New {
                reviewer, setup, ..
            } => (reviewer, setup),
            _ => anyhow::bail!("expected a new chat or Git review"),
        };
        ensure!(
            labels.is_empty() && setup.is_none(),
            "group conflicts with explicit participants"
        );
        if n != 2 {
            *labels = seats[..n].iter().map(|s| s.to_uppercase()).collect();
        }
        *setup = Some(Box::new(roles));
        Ok(self)
    }
}

impl send::Submission {
    /// Prepare a fresh conversation from the published history, without files or sessions.
    pub fn change_group(
        view: &Value,
        catalog: &Value,
        name: String,
        limits: defaults::Limits,
        token: String,
        mattermost: Option<String>,
    ) -> Result<(Self, Value)> {
        ensure!(view["mattermost"] == json!(mattermost), "Channel changed");
        ensure!(
            view["jobs"]
                .as_array()
                .is_some_and(|jobs| jobs.iter().all(|j| j["state"] == "done")),
            "Wait for the round to finish"
        );
        let history = channel::transcript(view)?;
        let group = catalog
            .as_array()
            .context("missing groups")?
            .iter()
            .find(|g| g["name"] == name && g["complete"] == true)
            .context("Choose a complete saved group")?;
        let profiles = participants::SEATS
            .iter()
            .take(group["size"].as_u64().unwrap_or(0) as usize)
            .map(|s| {
                group["profiles"][s]
                    .as_str()
                    .context("missing profile")
                    .map(str::to_owned)
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            profiles.len() <= limits.turns as usize,
            "Each participant needs a turn"
        );
        let question = view["question"].as_str().context("missing question")?;
        let mut message = Action::Chat {
            question: question.into(),
            members: vec![],
            setup: None,
            advice: false,
            brainstorm: group["purpose"] == "brainstorm",
            order: Order::RoundRobin,
            root: None,
            budget: limits.turns,
            seconds: limits.hours * 3600,
        }
        .with_lineup(
            catalog,
            group["version"].as_str().context("missing group version")?,
            &profiles,
            &[],
        )?;
        let Action::Chat {
            setup: Some(setup), ..
        } = &mut message
        else {
            anyhow::bail!("missing group")
        };
        setup.sources.push(meeting::Source {
            label: "Published conversation".into(),
            text: history.clone(),
        });
        setup.validate()?;
        let send = Self {
            mattermost,
            token,
            message,
            profiles,
            resume: None,
            label: launch::Label {
                source: Some(name),
                ..Default::default()
            },
        };
        let mut scan = crate::secrets::Scan::default();
        let mut preview = json!({"history":scan.redact("history",&history),"question":scan.redact("question",question),"group":group,
            "turns":limits.turns,"hours":limits.hours});
        scan.preview(&mut preview);
        Ok((send, preview))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_profile_that_never_answered_is_not_suggested() -> Result<()> {
        let mut db = open(Path::new(":memory:"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',1,unixepoch()+99,'open');
             INSERT INTO participants VALUES('r','a','seat','A','local-owner');
             INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES
                ('j','r','a','','q','done','x'),('k','r','a','','next','done',NULL);
             INSERT INTO deliveries VALUES('j','claude','v','done'),('k','codex','v','done');
             INSERT INTO native_runs(job,provider,model,effort) VALUES('j','claude','works','low'),('k','codex','fails','low');
             INSERT INTO omissions VALUES('k','missing');",
        )?;
        event(&db, "r", "done", Some("j"), "adapter")?;
        // A room without a recorded purpose is a review.
        let group = last(&db, "review", 1)?;
        assert_eq!(group["profiles"]["a"], "claude:works:low");
        assert_eq!(group["order"], "rotate");
        assert_eq!(apply(&mut db, Action::LastProfiles)?["a"]["model"], "works");
        // The same failure is what the room list reports.
        event(&db, "r", "no answer", Some("k"), "adapter")?;
        let browse = Action::Browse {
            around: None,
            before: None,
        };
        let notice = apply(&mut db, browse)?["items"][0]["notice"].take();
        assert_eq!(notice["missing"], true);
        assert_eq!(notice["complete"], 2);
        Ok(())
    }

    #[test]
    fn a_saved_order_is_the_rooms_own_setting() -> Result<()> {
        let db = open(Path::new(":memory:"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline,phase) VALUES('r','q','abc',1,unixepoch()+99,'open');
             INSERT INTO participants VALUES('r','a','seat','A','local-owner');
             INSERT INTO jobs(job,review,seat,path,question,state,answer) VALUES('j','r','a','','q','done','x');
             INSERT INTO round_turns VALUES('j','j',0,'D20   A 8');",
        )?;
        assert_eq!(from_room(&db, "r")?["order"], "d20");
        discussion::switch(&db, "r", Order::Together)?;
        assert_eq!(from_room(&db, "r")?["order"], "together");
        Ok(())
    }

    #[test]
    fn a_saved_brainstorm_starts_as_one() -> Result<()> {
        let catalog = json!([{"version":"v","size":1,"purpose":"brainstorm","roles":{},
            "profiles":{"a":"claude:x:low"}}]);
        let chat = Action::Chat {
            question: "Ideas?".into(),
            members: vec![],
            setup: None,
            advice: false,
            brainstorm: false,
            order: Order::RoundRobin,
            root: None,
            budget: 4,
            seconds: 3600,
        };
        let started = chat.with_lineup(&catalog, "v", &["claude:x:low".into()], &[])?;
        assert!(matches!(
            started,
            Action::Chat {
                brainstorm: true,
                ..
            }
        ));
        Ok(())
    }

    #[test]
    fn change_group_keeps_a_brainstorm() -> Result<()> {
        for purpose in ["brainstorm", "chat"] {
            let catalog = json!([{"name":"Team","version":"v","complete":true,"size":1,
                "purpose":purpose,"roles":{},"profiles":{"a":"claude:x:low"}}]);
            let view = json!({"phase":"open","question":"First?",
                "jobs":[{"state":"done","seat":"a","question":"First?","answer":"Public"}]});
            let (send, _) = send::Submission::change_group(
                &view,
                &catalog,
                "Team".into(),
                defaults::Limits::default(),
                "send".into(),
                None,
            )?;
            let Action::Chat { brainstorm, .. } = send.message else {
                panic!()
            };
            assert_eq!(brainstorm, purpose == "brainstorm");
        }
        Ok(())
    }

    #[test]
    fn change_group_previews_only_the_history_it_sends() -> Result<()> {
        let catalog = json!([{"name":"Team","version":"v","complete":true,"size":1,
            "roles":{},"profiles":{"a":"claude:x:low"}}]);
        let mut view = json!({"phase":"open","mattermost":"channel","question":"First?",
            "jobs":[{"state":"done","seat":"a","question":"First?","answer":"Public"},
                {"state":"done","seat":"b","answer":"Second"},
                {"state":"done","seat":"a","answer":"Private","room_reply":false}]});
        let prepare = |v: &Value, name: &str| {
            send::Submission::change_group(
                v,
                &catalog,
                name.into(),
                defaults::Limits::default(),
                "send".into(),
                Some("channel".into()),
            )
        };
        let (send, preview) = prepare(&view, "Team")?;
        assert_eq!(send.profiles, ["claude:x:low"]);
        let Action::Chat {
            setup: Some(setup), ..
        } = send.message
        else {
            panic!()
        };
        assert_eq!(preview["history"], setup.sources[0].text);
        assert!(setup.sources[0].text.contains("Public"));
        assert!(!setup.sources[0].text.contains("Private"));
        assert!(prepare(&view, "Unknown").is_err());
        for key in ["mattermost", "phase"] {
            let mut other = view.clone();
            other[key] = json!("blind");
            assert!(prepare(&other, "Team").is_err());
        }
        let token = ["gl", "pat-", &"Pc8t".repeat(5)].concat();
        view["jobs"][0]["answer"] = json!(token);
        view["jobs"][2]["answer"] = json!(token);
        let (send, preview) = prepare(&view, "Team")?;
        assert_eq!(preview["secrets"]["count"], 1);
        assert!(!preview.to_string().contains(&token));
        assert!(json!(send).to_string().contains(&token));
        view["jobs"][1]["state"] = json!("ready");
        assert!(prepare(&view, "Team").is_err());
        Ok(())
    }

    #[test]
    fn a_swap_is_for_one_start() {
        let groups = json!([
            {"name":"Install team","version":"v","size":2,"profiles":{"a":"claude:x:low","b":"codex:y:low"}},
            {"name":"Half","version":"h","size":2,"profiles":{"a":"claude:x:low"}}]);
        let got = choose(&groups, "install  Team B=claude:z:high | Does it run?");
        assert_eq!(
            got,
            json!({"name":"Install team","version":"v","pair":["claude:x:low","claude:z:high"],
                "swaps":["b"],"question":"Does it run?"})
        );
        for text in [
            "Install team",
            "Install team | ",
            "Other | q",
            "Half | q",
            "Install team C=claude:z:high | q",
            "Install team B=nonsense | q",
        ] {
            assert!(choose(&groups, text).is_null(), "{text}");
        }
    }
}
