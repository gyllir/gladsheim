//! An owner approves a bounded plan once. Provider text cannot extend it.
use super::*;
use gladsheim_core::{Order, guide, secrets::Scan, send::Submission};
use sha2::{Digest, Sha256};

#[derive(clap::Args)]
pub struct Plan {
    pub id: String,
    #[arg(
        long,
        required_unless_present = "template",
        conflicts_with = "template"
    )]
    ask: Vec<String>,
    /// Resolve a checked guide against the current points. Keep current roles.
    #[arg(long)]
    template: Option<String>,
    /// Resolve a tie with QUESTION=DESTINATION from the preview.
    #[arg(long, requires = "template")]
    choose: Vec<String>,
    /// Repeat in seat order.
    #[arg(long, required = true)]
    participant: Vec<String>,
    #[arg(long, value_enum, default_value = "round-robin")]
    order: Order,
    #[arg(long)]
    approve: Option<String>,
}
fn jobs(view: &Value) -> Result<&Vec<Value>> {
    view["jobs"].as_array().context("missing jobs")
}
fn deferred(view: &Value) -> bool {
    view["points"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|p| p["status"] == "deferred")
}
const BUDGET: &str = "insufficient budget";
const RUNNING: &str = "finish the current round";
const EXPIRED: &str = "room time expired. Extend the room first";
/// `from` is where the running plan started. What was missing before is the owner's to judge.
fn ready(view: &Value, from: usize, single: bool) -> Result<bool> {
    ensure!(
        view["phase"] == "open" && view["paused"] == false,
        "room closed or paused"
    );
    let jobs = jobs(view)?;
    ensure!(
        !jobs
            .iter()
            .enumerate()
            .any(|(i, j)| j["state"] == "uncertain"
                || i >= from && j["omission"].is_string() && j["repeated"] != true),
        "incomplete delivery. Inspect this room first"
    );
    // A question among participants that nobody started gives way to one owner question.
    Ok(jobs.iter().all(|j| {
        j["state"] == "done" || single && j["state"] == "ready" && j["asked_by"].is_string()
    }))
}
pub fn digest(value: &Value) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(value)?)))
}
impl Plan {
    pub fn run(mut self, home: &Path) -> Result<Value> {
        ensure!(
            env::var_os("GLADSHEIM_JOB").is_none(),
            "requires owner context"
        );
        let show = || {
            call(
                home,
                Action::Show {
                    id: self.id.clone(),
                },
            )
        };
        let mut view = show()?;
        // A guide preview also serves whoever sends one question at a time.
        let single = self.template.is_some() && self.approve.is_none();
        let from = jobs(&view)?.len();
        ensure!(ready(&view, from, single)?, RUNNING);
        let branch = deferred(&view);
        let mut path = Vec::new();
        let mut template = None;
        let mut choices = std::collections::BTreeMap::new();
        for choice in &self.choose {
            let (q, n) = choice
                .split_once('=')
                .context("use --choose QUESTION=DESTINATION")?;
            ensure!(
                choices
                    .insert(q.parse::<usize>()?, n.parse::<usize>()?)
                    .is_none(),
                "choose once per question"
            );
        }
        if let Some(name) = &self.template {
            let mut setup = presets::Config::load(home)?.resolve(name)?;
            setup.validate()?;
            template = Some(setup.clone());
            let room: gladsheim_core::meeting::Setup = serde_json::from_value(call(
                home,
                Action::RoomSetup {
                    id: self.id.clone(),
                },
            )?)?;
            setup.sources = room.sources;
            while let Some(question) = setup.guide.get(setup.step) {
                let options = guide::choices(&setup, &view)?;
                let n = setup.step + 1;
                let selected = if options.len() == 1 {
                    &options[0]
                } else if let Some(chosen) = choices.remove(&n) {
                    options
                        .iter()
                        .find(|c| c.next == chosen)
                        .context("choice changed. Preview again")?
                } else {
                    ensure!(
                        self.approve.is_none(),
                        "guide changed. Resolve the tie and preview again"
                    );
                    let mut tie = json!({"question":question,"step":n,"choices":options,"reason":"Equal priority. Use --choose QUESTION=DESTINATION to preview. No turns spent.","max_turns":0});
                    let mut scan = Scan::default();
                    scan.fields("question", &mut tie);
                    scan.preview(&mut tie);
                    return Ok(tie);
                };
                let answered = guide::repeated(&view, question);
                path.push(json!({"step":n,"choice":selected,"already_discussed":answered}));
                if !answered {
                    self.ask.push(question.clone());
                }
                guide::advance(&mut setup, selected.next);
            }
            ensure!(
                choices.is_empty(),
                "Unused choice. Preview the current guide again."
            );
            if self.ask.is_empty() {
                ensure!(
                    self.approve.is_none(),
                    "Guide already discussed. Preview again."
                );
                return Ok(json!({"status":"already discussed","path":path,"max_turns":0}));
            }
        }
        ensure!(
            !self
                .ask
                .iter()
                .enumerate()
                .any(|(i, q)| guide::repeated(&view, q)
                    || self.ask[..i].iter().any(|s| s.trim() == q.trim())),
            "Repeated question. Check previous answers first."
        );
        ensure!(
            (1..=10).contains(&self.ask.len())
                && self.ask.iter().all(|s| !s.trim().is_empty()
                    && s.len() <= 4096
                    && !s.chars().any(char::is_control)),
            "use up to ten short questions"
        );
        let count = self.participant.len();
        ensure!(
            Some(count) == view["participants"].as_array().map(Vec::len),
            "provide one --participant profile per seat"
        );
        for p in &self.participant {
            parse_profile(p)?;
        }
        let max = self.ask.len() * count;
        let remaining = view["remaining"].as_u64().unwrap_or_default();
        let short = remaining < max as u64;
        ensure!(!short || single && remaining >= count as u64, BUDGET);
        let mut preview = json!({"id":self.id,"room":view["question"],"revision":view["revision"],"context":view["setup"],"participants":view["participants"],"profiles":self.participant,"template":self.template,"deferred":branch,"order":self.order,"questions":self.ask,"max_turns":max,"vm":view["vm"]});
        // Whether a session polls right now changes every few seconds.
        for person in preview["participants"].as_array_mut().into_iter().flatten() {
            person.as_object_mut().map(|p| p.remove("listening"));
        }
        preview["path"] = json!(path);
        preview["guide_sha256"] = json!(digest(&json!(template))?);
        preview["guard"] = json!(format!("guide:{}", guide::series(&view)?));
        let points = view["points"].clone();
        let recipients = guide::recipients(&view);
        let unchanged = |view: &Value| {
            ensure!(
                guide::recipients(view) == recipients,
                "participants or VM setting changed. Preview again"
            );
            Ok(())
        };
        let hash = digest(&preview)?;
        let Some(token) = self.approve else {
            preview["approve"] = json!(hash);
            // For a channel. `questions` stays as it will be sent.
            let mut shown = json!({"questions":self.ask,"path":path});
            let mut scan = Scan::default();
            scan.fields("question", &mut shown);
            scan.preview(&mut preview);
            preview["shown"] = shown;
            if view["can"]["ask"] == "expired" {
                preview["blocked"] = json!(EXPIRED);
            } else if short {
                preview["blocked"] = json!(BUDGET);
            } else if !ready(&view, from, false)? {
                preview["blocked"] = json!(RUNNING);
            }
            return Ok(preview);
        };
        ensure!(token == hash, "plan or room changed. Preview again");
        for (i, q) in self.ask.iter().enumerate() {
            if let Some(name) = &self.template {
                ensure!(
                    template.as_ref() == Some(&presets::Config::load(home)?.resolve(name)?),
                    "template changed. Preview again"
                );
            }
            ensure!(
                view["points"] == points,
                "guide branch changed. Preview again"
            );
            unchanged(&view)?;
            let previous = jobs(&view)?;
            let after = previous
                .last()
                .and_then(|j| j["job"].as_str())
                .context("no prior turn")?
                .to_owned();
            let next = call(
                home,
                Action::Send(Box::new(Submission {
                    mattermost: None,
                    message: Action::Discuss {
                        guard: Some(format!("series:{}", guide::series(&view)?)),
                        id: self.id.clone(),
                        question: q.clone(),
                        after: Some(after),
                        order: Some(self.order),
                        setup: None,
                        guide: match (&self.template, &template) {
                            (Some(name), Some(t)) => Some(format!("{name}={}", digest(&json!(t))?)),
                            _ => None,
                        },
                    },
                    resume: None,
                    profiles: self.participant.clone(),
                    token: format!("round-{hash}-{i}"),
                    label: Default::default(),
                })),
            )?;
            ensure!(
                next["notice"].is_null() && jobs(&next)?.len() == previous.len() + count,
                "plan interrupted. Check saved turns"
            );
            let expected = jobs(&next)?.last().unwrap()["job"].clone();
            // A client's turn ends by its own time limits. A running session has none.
            let mut moved = std::time::Instant::now();
            loop {
                view = show()?;
                ensure!(
                    gladsheim_core::mention::latest(jobs(&view)?)
                        .is_some_and(|j| j["job"] == expected),
                    "another message arrived"
                );
                unchanged(&view)?;
                if ready(&view, from, false)? {
                    break;
                }
                if let Some(job) = jobs(&view)?[from..]
                    .iter()
                    .find(|j| j["not_sent"].is_object())
                {
                    bail!("{}", clients::outcome(job).unwrap_or_default());
                }
                if jobs(&view)?
                    .iter()
                    .any(|j| j["state"] != "done" && j["native"].is_object())
                {
                    moved = std::time::Instant::now();
                }
                ensure!(
                    moved.elapsed() < Duration::from_secs(900),
                    "wait expired. Inspect active turn before continuing"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        Ok(json!({"id":self.id,"completed":self.ask.len(),"remaining":view["remaining"]}))
    }
}
