//! Persist a send receipt with its jobs. A retry may inspect the existing
//! room, but only the original caller gets launch instructions.
use super::*;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};

/// After the engine has matched a second opinion receipt, read just its completed
/// reply.
pub fn stopped_second(db: &Connection, code: &str, turn: &Value) -> Result<Value> {
    let job = turn["job"].as_str().context("missing turn")?;
    let (id, answer, issue, raw): (String, String, bool, Option<String>) = db.query_row(
        "SELECT r.id,j.answer,EXISTS(SELECT 1 FROM tool_issues WHERE job=j.job),n.usage
         FROM sent_messages s JOIN reviews r ON r.id=s.review JOIN jobs j ON j.review=r.id
         LEFT JOIN native_runs n ON n.job=j.job
         WHERE s.token=? AND r.phase='stopped' AND j.job=? AND j.seat='b'
         AND j.state='done' AND j.answer IS NOT NULL AND
         (EXISTS(SELECT 1 FROM round_turns WHERE job=j.job)
          OR EXISTS(SELECT 1 FROM room_replies WHERE job=j.job))",
        params![format!("second-{code}"), job],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let mut reply = turn.clone();
    if discussion::purpose(db, &id)? == "review" && discussion::second_review(db, &id, job)? {
        reply["coverage"] = coverage(&answer);
        reply["coverage_text"] = json!(coverage_text(&reply["coverage"]));
    }
    if reply["native"].is_object() {
        let data = raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        usage::models(&mut reply["native"], &data);
        usage::context(&mut reply["native"], &data);
    }
    reply["tool_issue"] = json!(issue);
    reply["answer"] = json!(answer);
    Ok(reply)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Submission {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mattermost: Option<String>,
    pub token: String,
    pub message: Action,
    pub profiles: Vec<String>,
    pub resume: Option<String>,
    /// Kept with a new room. Not part of the message a send ID stands for.
    #[serde(default)]
    pub label: launch::Label,
}
pub(super) struct Receipt(
    String,
    String,
    Option<String>,
    usize,
    Option<launch::Opening>,
    Vec<String>,
    Option<(String, Value)>,
);
impl Receipt {
    pub(super) fn delegate(code: &str, binding: String, plan: Value) -> Self {
        Self(
            format!("delegate-{code}"),
            binding,
            None,
            0,
            None,
            vec![],
            Some((code.to_owned(), plan)),
        )
    }

    pub(super) fn opening(mut self, db: &Connection, id: &str) -> Result<()> {
        if let Some((code, plan)) = self.6.take() {
            work::delegate::queue(db, id, &code, &self.1, plan)?;
        }
        if let Some(scope) = self.2.take() {
            dispatch::bind(db, id, &scope)?;
        }
        if let Some(opening) = self.4.take() {
            launch::record(db, id, &opening)?;
        }
        self.save(db, id)
    }
    pub(super) fn save(self, db: &Connection, id: &str) -> Result<()> {
        db.execute(
            "INSERT INTO sent_messages VALUES(?,?,?)",
            params![self.0, self.1, id],
        )?;
        if let Some(code) = self.0.strip_prefix("mm-files-") {
            // The send transaction just queued exactly this many turns.
            let sources = channel_sources(db, code)?;
            let question: String = db.query_row(
                "SELECT question FROM jobs WHERE review=? ORDER BY rowid DESC LIMIT 1",
                [id],
                |r| r.get(0),
            )?;
            ensure!(
                sources.len() <= 4
                    && question.len() + sources.iter().map(|s| s.text.len()).sum::<usize>()
                        <= 65536,
                "Message and files exceed 64 KiB or four files"
            );
            let mut setup = meeting::latest(db, id)?;
            setup.sources.extend_from_slice(&sources);
            setup.validate()?;
            db.execute("INSERT INTO turn_sources SELECT job,? FROM jobs WHERE review=? ORDER BY rowid DESC LIMIT ?",
                params![serde_json::to_string(&sources)?,id,self.3])?;
            db.execute("DELETE FROM source_previews WHERE code=?", [code])?;
        } else if let Some(code) = self.0.strip_prefix("mm-sources-") {
            db.execute("DELETE FROM source_previews WHERE code=?", [code])?;
        } else if let Some(code) = self.0.strip_prefix("second-") {
            // A retry can still check its binding until this approval expires.
            db.execute(
                "UPDATE source_previews SET review=? WHERE code=?",
                params![id, code],
            )?;
        }
        if self.5.len() > 1 {
            approve_round(db, id, &self.5)?;
        }
        if let Some(scope) = self.2 {
            dispatch::enqueue(db, id, &scope, self.3)?;
        }
        Ok(())
    }
}
/// Only free seats have an approved fresh client. A held seat can have a
/// stand-in profile that the owner never meant to start.
pub fn approve_round(db: &Connection, id: &str, profiles: &[String]) -> Result<()> {
    for (seat, profile) in participants::SEATS.iter().zip(profiles) {
        db.execute(
            "INSERT INTO round_profiles(job,profile)
             SELECT job,? FROM jobs JOIN round_turns USING(job) JOIN participants USING(review,seat)
             WHERE review=? AND seat=? AND state='waiting' AND owner NOT LIKE 'session:%'",
            params![profile, id, seat],
        )?;
    }
    Ok(())
}

/// Continue an approved round after an answer or a definite client failure.
/// A usage limit leaves the next seat ready for a manual start, and so does another
/// VM setting or a changed seat after an approved series or guide question was shown.
pub fn ready_round(db: &Connection, after: Option<&str>) -> Result<Vec<(String, String)>> {
    Ok(db.prepare(
        "SELECT j.job,profile FROM round_profiles JOIN jobs j USING(job)
         JOIN round_turns n USING(job) JOIN round_turns t ON t.first_job=n.first_job AND t.position+1=n.position
         JOIN jobs prev ON prev.job=t.job JOIN participants p ON p.review=j.review AND p.seat=j.seat
         JOIN reviews r ON j.review=r.id
         WHERE (?1 IS NULL OR t.job=?1) AND (prev.answer IS NOT NULL OR EXISTS(
             SELECT 1 FROM turn_failures f WHERE f.job=prev.job AND prev.state='done' AND f.reason IN ('provider','empty')))
         AND j.state='ready'
         AND p.owner NOT LIKE 'session:%' AND r.phase='open' AND r.paused=0
         AND r.remaining>0 AND r.deadline>unixepoch()
         AND NOT EXISTS(SELECT 1 FROM events s WHERE s.job=n.first_job AND s.kind IN ('approved series','approved guide')
             AND (EXISTS(SELECT 1 FROM events WHERE review=r.id AND kind LIKE 'seat %' AND seq>s.seq)
             OR coalesce((SELECT kind FROM events WHERE review=r.id AND kind IN ('vm on','vm off')
                 ORDER BY seq DESC LIMIT 1),'vm off')
             !=coalesce((SELECT kind FROM events WHERE review=r.id AND kind IN ('vm on','vm off')
                 AND seq<s.seq ORDER BY seq DESC LIMIT 1),'vm off')))")?
        .query_map([after],|r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

/// The code was used in time. A new room reads its files again once its copies exist,
/// and no client waits longer than 90 seconds for that.
fn channel_sources(db: &Connection, code: &str) -> Result<Vec<meeting::Source>> {
    let body:String=db.query_row("SELECT body FROM source_previews JOIN approvals USING(code)
        WHERE code=? AND scope LIKE 'mm:%' AND state='used' AND expires>unixepoch()-120 AND review IS NULL",
        [code],|r|r.get(0)).context("Source approval unavailable")?;
    Ok(serde_json::from_str(&body)?)
}

impl Submission {
    pub fn fingerprint(&self) -> Result<String> {
        if let Some(scope) = &self.mattermost {
            return Ok(format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&(
                    &self.message,
                    &self.profiles,
                    &self.resume,
                    scope
                ))?)
            ));
        }
        Ok(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(
                &self.message,
                &self.profiles,
                &self.resume
            ))?)
        ))
    }
    /// Inspect a lost opening acknowledgement without any path to a new launch.
    pub fn confirmed_review(&self, conn: &mut Connection) -> Result<Value> {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Deferred)?;
        let db = &tx;
        let Action::New { revision, .. } = &self.message else {
            anyhow::bail!("expected a Git review");
        };
        let scope = self.mattermost.as_deref().context("missing channel")?;
        ensure!(
            self.profiles.len() == 2 && self.resume.is_none(),
            "expected a pair"
        );
        let (id, hash): (String, String) = db.query_row(
            "SELECT review,digest FROM sent_messages WHERE token=?",
            [&self.token],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        ensure!(
            self.fingerprint()? == hash && dispatch::origin(db, &id)?.as_deref() == Some(scope),
            "different opening"
        );
        enabled(db, &id)?;
        let view = state(db, &id)?;
        ensure!(
            view["phase"] == "blind" && view["revision"] == *revision,
            "review changed"
        );
        let jobs = view["jobs"].as_array().context("missing jobs")?;
        ensure!(
            jobs.len() == 2
                && jobs.iter().all(|job| matches!(
                    job["state"].as_str(),
                    Some("reserved" | "done")
                ) && matches!(
                    job["native"]["state"].as_str(),
                    Some("started" | "done")
                )),
            "both starts must be acknowledged"
        );
        let jobs: Vec<_> = jobs.iter().map(|j|json!({
            "job":j["job"], "seat":j["seat"], "state":j["state"], "native":{"state":j["native"]["state"]}
        })).collect();
        tx.commit()?;
        Ok(json!({"id":id,"phase":"blind","jobs":jobs}))
    }
    pub fn accept(self, db: &mut Connection) -> Result<(Value, bool)> {
        self.accept_with_preflight(db, |_| Ok(()))
    }

    /// Check local launch prerequisites only for a new delivery. The caller
    /// must authorize access before entry. A matching receipt starts nothing.
    pub fn accept_with_preflight(
        mut self,
        db: &mut Connection,
        ready: impl FnOnce(&[String]) -> Result<()>,
    ) -> Result<(Value, bool)> {
        use Action::*;
        let count = match &self.message {
            Chat { members, .. } if !members.is_empty() => members.len(),
            Discuss { id, .. } => participants::count(db, id)?,
            New { reviewer, .. } if !reviewer.is_empty() => reviewer.len(),
            New { .. } | ProjectChat { .. } | Topic { .. } | Chat { .. } => 2,
            Recheck(req) if req.approve.is_some() => {
                ensure!(
                    self.profiles.as_slice() == req.client.as_slice(),
                    "Repeat the profile from the recheck preview."
                );
                1
            }
            Add { .. } => 0,
            Check { .. } | Challenge { .. } => 1,
            Voice(req) if !req.preview => {
                ensure!(
                    self.profiles.len() == 1 && req.profile.as_ref() == self.profiles.first(),
                    "Supply the same fresh client profile as in the preview"
                );
                1
            }
            _ => anyhow::bail!("expected a new room or message"),
        };
        ensure!(
            self.resume.is_none()
                || (matches!(
                    self.message,
                    Challenge {
                        criterion: false,
                        ..
                    }
                ) && self.profiles.len() == 1),
            "only direct follow-ups may resume"
        );
        ensure!(
            self.profiles.is_empty() || self.profiles.len() == count,
            "expected {count} profiles"
        );
        ensure!(
            !self.token.trim().is_empty() && self.token.len() <= 128,
            "invalid send ID"
        );
        if self.token.starts_with("mm-files-") {
            ensure!(
                matches!(
                    self.message,
                    Discuss { .. }
                        | Challenge {
                            shared_context: true,
                            ..
                        }
                ),
                "Files need a shared message"
            );
        }
        let digest = self.fingerprint()?;
        let prior: Option<(String, Option<String>)> = db
            .query_row(
                "SELECT digest,review FROM sent_messages WHERE token=?",
                [&self.token],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((hash, id)) = prior {
            ensure!(
                digest == hash,
                "send ID already used for a different request"
            );
            let id = id.context("This room was deleted. Nothing was sent.")?;
            return Ok((state(db, &id)?, false));
        }
        if let (Some(prior), Challenge { id, .. }) = (&self.resume, &self.message) {
            ensure!(!delivery::vm(db, id)?, "Use fresh in VM mode.");
            ensure!(
                !db.prepare("SELECT 1 FROM check_material WHERE job=?")?
                    .exists([prior])?,
                "Start a fresh session after a check."
            );
        }
        ensure!(
            self.mattermost.is_none()
                || matches!(
                    self.message,
                    Challenge { .. }
                        | Discuss { .. }
                        | Check { .. }
                        | Voice(_)
                        | New { .. }
                        | ProjectChat { .. }
                        | Chat { .. }
                        | Topic { .. }
                ),
            "unsupported channel message"
        );
        ensure!(
            self.mattermost.is_none()
                || !matches!(
                    self.message,
                    Challenge {
                        shared_context: false,
                        ..
                    }
                ),
            "A private question stays out of the channel. Add --shared-context or leave the channel out"
        );
        // A channel approval names a frozen snapshot. Retries above need only the receipt.
        if let Some(code) = self.token.strip_prefix("mm-sources-") {
            let setup = match &mut self.message {
                New { setup, .. }
                | ProjectChat { setup, .. }
                | Chat { setup, .. }
                | Topic { setup, .. } => setup.get_or_insert_with(Default::default),
                _ => anyhow::bail!("Expected a new room"),
            };
            setup.sources.extend(channel_sources(db, code)?);
            setup.validate()?;
        }
        let mut opening = None;
        if let New {
            budget,
            seconds,
            setup,
            ..
        }
        | ProjectChat {
            budget,
            seconds,
            setup,
            ..
        }
        | Chat {
            budget,
            seconds,
            setup,
            ..
        }
        | Topic {
            budget,
            seconds,
            setup,
            ..
        } = &self.message
        {
            opening = Some(launch::Opening {
                profiles: self.profiles.clone(),
                budget: *budget,
                seconds: *seconds,
                label: self.label,
            });
            defaults::validate_launch(
                &self.profiles,
                &budget.to_string(),
                &seconds.div_euclid(3600).max(1).to_string(),
                setup.as_deref().unwrap_or(&meeting::Setup::default()),
            )?;
        }
        // A seat a running session holds starts no client: its stand-in profile needs none.
        let held = match &self.message {
            Discuss { id, .. } => participants::list(db, id)?,
            Challenge { id, seat, .. } | Check { id, seat, .. } => participants::list(db, id)?
                .into_iter()
                .filter(|p| p["seat"] == *seat)
                .collect(),
            _ => vec![],
        };
        let needed: Vec<String> = self
            .profiles
            .iter()
            .enumerate()
            .filter(|(i, _)| held.get(*i).is_none_or(|p| p["session"] != true))
            .map(|(_, profile)| profile.clone())
            .collect();
        ready(&needed)?;
        let receipt = Receipt(
            self.token,
            digest,
            self.mattermost,
            count,
            opening,
            self.profiles,
            None,
        );
        Ok((
            apply_inner(db, self.message, false, Some(receipt), None)?,
            true,
        ))
    }
}
