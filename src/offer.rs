//! A project proposal: which commit, for whom, within which limits, for which
//! question. One approval covers all of it. A surface shows the pin and keeps it
//! with its card; everything is compared again here before a conversation starts.
use crate::{call, presets, rounds, settings};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use gladsheim_core::{Action, approvals, github};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Seconds an approval stays valid, and an expired choice may be offered again.
const VALID: u32 = 600;
const RENEWABLE: u32 = 86400;

/// A project as a channel configures it. `github` follows the public HEAD,
/// `github_snapshot` names one public commit that may still need its download.
#[derive(Deserialize)]
struct Source {
    path: PathBuf,
    revision: String,
    github: Option<String>,
    github_snapshot: Option<String>,
    reserve_mib: Option<u64>,
}

#[derive(Subcommand)]
pub enum Op {
    /// Preview quoted material for a channel message.
    Material {
        #[arg(long)]
        scope: String,
        #[arg(long)]
        binding: String,
        #[arg(long)]
        files: bool,
        #[arg(last = true)]
        request: String,
    },
    /// Check the question and supplied diff for likely secrets. Approve the exact commit, recipients and limits.
    Preview {
        #[arg(long)]
        files: bool,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        source: String,
        /// Follow the public HEAD if the source allows it.
        #[arg(long)]
        live: bool,
        /// Compare the pinned revision with this local Git revision.
        #[arg(long)]
        base: Option<String>,
        /// Preview the project test for a review with native clients.
        #[arg(long)]
        test: bool,
        /// Preview the roles, criteria and guide for a two-seat Git review.
        #[arg(long, value_name = "NAME")]
        template: Option<String>,
        /// Override the template criteria.
        #[arg(long, requires = "template")]
        criteria: Option<String>,
        /// The pin shown before, to name what changed since.
        #[arg(long)]
        before: Option<String>,
        #[arg(last = true)]
        request: String,
    },
    /// Compare everything with the preview again, use the approval once and
    /// download a first copy if the preview announced it.
    Take {
        #[arg(long)]
        scope: String,
        #[arg(long)]
        source: String,
        #[arg(long)]
        pin: String,
        /// The approval was already used for this selection.
        #[arg(long)]
        selected: bool,
        /// Only select. Nothing is downloaded yet. With --selected only compare
        /// source, recipients and question, without deadline.
        #[arg(long)]
        hold: bool,
        #[arg(last = true)]
        request: String,
    },
}

/// Recipients and limits a new conversation starts with, complete or refused.
/// Without seats only the limits, for a saved group that brings its own recipients.
pub fn recipients(config: &presets::Config, seats: &str) -> Result<Value> {
    let choice = config.choices();
    let pair = seats
        .chars()
        .map(|s| choice.profiles.get(&s.to_string()).cloned())
        .collect::<Option<Vec<_>>>()
        .context("Set a profile for each participant in gladsheim defaults")?;
    ensure!(
        choice.limits.turns as usize >= pair.len(),
        "Each participant needs a turn. Raise the limit in gladsheim defaults"
    );
    Ok(json!({"pair":pair,"source":choice.source,
        "turns":choice.limits.turns,"hours":choice.limits.hours}))
}

impl Source {
    fn parse(text: &str) -> Result<Self> {
        serde_json::from_str(text).context("invalid source")
    }
    fn snapshot(&self) -> Result<Option<github::Source>> {
        let Some(slug) = &self.github_snapshot else {
            return Ok(None);
        };
        Ok(Some(github::Source {
            github_snapshot: slug.clone(),
            revision: self.revision.clone(),
            path: self.path.clone(),
            reserve_mib: self.reserve_mib.context("missing reserve_mib")?,
        }))
    }
    fn config(&self, home: &Path) -> Result<presets::Config> {
        let project = match self.snapshot()? {
            Some(s) => home.join(format!("project-{}.toml", s.preview()?.project_key)),
            None => settings::project_for(home, &self.path)?,
        };
        presets::Config::load_for(home, Some(project))
    }

    fn choice(
        &self,
        home: &Path,
        template: Option<&str>,
        own_criteria: bool,
        scan: &mut gladsheim_core::secrets::Scan,
    ) -> Result<Value> {
        let config = self.config(home)?;
        let mut choice = recipients(&config, "ab")?;
        if let Some(name) = template {
            let setup = json!(config.review(name, 2)?);
            for seat in ["a", "b"] {
                if let Some(brief) = setup[seat]["brief"].as_str() {
                    scan.inspect("role", brief);
                }
            }
            let mut criteria = setup["criteria"].clone();
            // Replaced criteria are not sent. Mask them without a warning.
            let mut unsent = Default::default();
            let scan = if own_criteria { &mut unsent } else { scan };
            scan.field("criteria", &mut criteria);
            choice["template"] = json!({
                "name":name, "a":setup["a"]["name"], "b":setup["b"]["name"],
                "criteria":criteria, "sha256":rounds::digest(&setup)?
            });
        }
        Ok(choice)
    }
}

/// Recipients for a source as configured, also before its first download.
pub fn defaults(home: &Path, source: &str, seats: &str) -> Result<Value> {
    recipients(&Source::parse(source)?.config(home)?, seats)
}

/// What an approval covers: source settings, commit, recipients, limits and question.
fn binding(pin: &Value) -> Result<String> {
    let mut fields = vec![
        &pin["config"],
        &pin["revision"],
        &pin["choice"],
        &pin["request"],
    ];
    if let Some(material) = pin.get("material") {
        fields.push(material);
    }
    if let Some(scan) = pin.get("secrets") {
        fields.extend([scan, &pin["secret_notice"], &pin["shown_request"]]);
    }
    if let Some(test) = pin.get("test") {
        fields.push(test);
    }
    if let Some(base) = pin.get("base") {
        fields.push(base);
    }
    rounds::digest(&json!(fields))
}

fn facts(source: &str, request: &str) -> Result<(Value, Value)> {
    let source: Value = serde_json::from_str(source).context("invalid source")?;
    Ok((
        json!(rounds::digest(&source)?),
        json!(rounds::digest(&json!(request))?),
    ))
}

fn material(
    files: bool,
    issues: &[String],
    scan: &mut gladsheim_core::secrets::Scan,
    pin: &mut Value,
) -> Result<Vec<gladsheim_core::meeting::Source>> {
    use std::io::Read;
    let mut setup = gladsheim_core::meeting::Setup::default();
    if files {
        setup.sources = serde_json::from_reader(std::io::stdin().take(500_000))?;
        ensure!(
            (1..=4).contains(&setup.sources.len()),
            "Expected one to four text files"
        );
        setup.validate()?;
    }
    let count = setup.sources.len();
    gladsheim_core::sources::attach_issues(&mut setup, issues)?;
    if !setup.sources.is_empty() {
        let mut info = vec![];
        for (i, s) in setup.sources.iter().enumerate() {
            let mut summary = s.summary();
            // Findings name the source, so mask the name first.
            scan.field("source name", &mut summary["label"]);
            scan.inspect(summary["label"].as_str().unwrap_or("source"), &s.text);
            summary["bytes"] = json!(s.text.len());
            if i >= count {
                summary["snapshot"] = json!(s.text.lines().next());
            }
            info.push(summary);
        }
        pin["material"] = json!(info);
    }
    Ok(setup.sources)
}

pub fn run(home: &Path, op: Op, issues: &[String]) -> Result<Value> {
    match op {
        Op::Material {
            scope,
            binding,
            files,
            request,
        } => {
            let mut scan = gladsheim_core::secrets::Scan::default();
            let mut pin = json!({"shown_request":scan.redact("question",&request),"valid":VALID});
            let sources = material(files, issues, &mut scan, &mut pin)?;
            ensure!(!sources.is_empty(), "Missing sources");
            scan.preview(&mut pin);
            pin["digest"] = json!(rounds::digest(&pin)?);
            let op = approvals::Op::GrantSources {
                scope,
                binding: format!("{}-{}", binding, pin["digest"].as_str().unwrap()),
                replace: true,
                sources,
            };
            pin["code"] = call(home, Action::Approval { op })?["code"].take();
            Ok(pin)
        }
        Op::Preview {
            files,
            scope,
            source,
            live,
            base,
            template,
            criteria,
            test,
            before,
            request,
        } => {
            let spec = Source::parse(&source)?;
            let mut scan = gladsheim_core::secrets::Scan {
                committed: true,
                ..Default::default()
            };
            let shown_request = scan.redact("question", &request);
            let (config, request) = facts(&source, &request)?;
            let mut pin = json!({"config":config,"request":request,
                "choice":spec.choice(home, template.as_deref(), criteria.is_some(), &mut scan)?,
                "valid":VALID,"renewable":RENEWABLE});
            if scan.count > 0 {
                pin["shown_request"] = json!(shown_request);
            }
            if let Some(value) = criteria {
                gladsheim_core::meeting::Setup {
                    criteria: Some(value.clone()),
                    ..Default::default()
                }
                .validate()?;
                let shown = scan.redact("criteria", &value);
                if shown != value {
                    pin["choice"]["criteria_digest"] = json!(rounds::digest(&json!(value))?);
                }
                pin["choice"]["criteria"] = json!(shown);
            }
            if let Some(snapshot) = spec.snapshot()? {
                ensure!(base.is_none(), "A single commit snapshot has no base");
                let plan = snapshot.preview()?;
                pin["revision"] = json!(plan.revision);
                pin["acquire"] = json!(plan.approval);
                pin["download"] = json!(plan.download);
                pin["host"] = json!(plan.host);
            } else {
                let wanted = match &spec.github {
                    Some(slug) if live => gladsheim_core::sources::public_head(slug)?,
                    _ => spec.revision.clone(),
                };
                let repo = gladsheim_core::repository_root(&spec.path)?;
                let found = gladsheim_core::resolve_commit(&repo, &wanted)?;
                ensure!(found == wanted, "Name the full commit of this source");
                if let Some(base) = base {
                    let base = gladsheim_core::resolve_commit(&repo, &base)?;
                    ensure!(base != found, "Choose an older base");
                    scan.review(&repo, &base, &found)?;
                    pin["base"] = json!(base);
                }
                pin["revision"] = json!(found);
            }
            if test {
                pin["test"] = call(
                    home,
                    Action::ProjectTest {
                        revision: pin["revision"].as_str().context("missing commit")?.into(),
                    },
                )?;
            }
            let sources = material(files, issues, &mut scan, &mut pin)
                .context("Attached source unavailable")?;
            scan.preview(&mut pin);
            if let Some(old) = before {
                let old: Value = serde_json::from_str(&old).context("invalid pin")?;
                pin["changed"] = json!(
                    ["revision", "base", "request", "choice", "test", "material"]
                        .into_iter()
                        .filter(|k| old[*k] != pin[*k])
                        .collect::<Vec<_>>()
                );
            }
            pin["code"] = call(
                home,
                Action::Approval {
                    op: if sources.is_empty() {
                        approvals::Op::Grant {
                            scope,
                            binding: binding(&pin)?,
                            ttl: VALID,
                            replace: true,
                        }
                    } else {
                        approvals::Op::GrantSources {
                            scope,
                            binding: binding(&pin)?,
                            replace: true,
                            sources,
                        }
                    },
                },
            )?["code"]
                .take();
            Ok(pin)
        }
        Op::Take {
            scope,
            source,
            pin,
            selected,
            hold,
            request,
        } => {
            let spec = Source::parse(&source)?;
            let pin: Value = serde_json::from_str(&pin).context("invalid pin")?;
            let (config, request) = facts(&source, &request)?;
            let same = || -> Result<bool> {
                if let Some(test) = pin.get("test")
                    && *test
                        != call(
                            home,
                            Action::ProjectTest {
                                revision: pin["revision"]
                                    .as_str()
                                    .context("missing commit")?
                                    .into(),
                            },
                        )?
                {
                    return Ok(false);
                }
                let mut choice = spec.choice(
                    home,
                    pin["choice"]["template"]["name"].as_str(),
                    false,
                    &mut Default::default(),
                )?;
                if let Some(value) = pin["choice"].get("criteria") {
                    choice["criteria"] = value.clone();
                    if let Some(digest) = pin["choice"].get("criteria_digest") {
                        choice["criteria_digest"] = digest.clone();
                    }
                }
                Ok(pin["config"] == config && pin["request"] == request && pin["choice"] == choice)
            };
            if !same().unwrap_or(false) {
                return Ok(json!({"refused":"changed"}));
            }
            let revision = pin["revision"].as_str().unwrap_or_default();
            let snapshot = spec.snapshot()?;
            if snapshot.is_none() {
                let Ok(repo) = gladsheim_core::repository_root(&spec.path) else {
                    return Ok(json!({"refused":"source"}));
                };
                for sha in std::iter::once(&pin["revision"]).chain(pin.get("base")) {
                    let sha = sha.as_str().unwrap_or_default();
                    if !gladsheim_core::resolve_commit(&repo, sha).is_ok_and(|found| found == sha) {
                        return Ok(json!({"refused":"source"}));
                    }
                }
            } else if pin.get("base").is_some() {
                return Ok(json!({"refused":"source"}));
            }
            // Selected and held: a started conversation is only compared again.
            let approved = |again| -> Result<bool> {
                let op = approvals::Op::Redeem {
                    code: pin["code"].as_str().unwrap_or_default().into(),
                    scope: scope.clone(),
                    binding: binding(&pin)?,
                    check: false,
                    again,
                };
                Ok(call(home, Action::Approval { op }).is_ok())
            };
            if !(selected && hold) && !approved(selected)? {
                return Ok(json!({"refused":"approval"}));
            }
            if let (Some(snapshot), false) = (snapshot, hold) {
                let plan = snapshot.acquire(pin["acquire"].as_str().unwrap_or_default())?;
                // Settings or the deadline may have passed while the copy was on its way.
                if plan.download || plan.revision != revision || !same().unwrap_or(false) {
                    return Ok(json!({"refused":"changed"}));
                }
                if !approved(true)? {
                    return Ok(json!({"refused":"approval"}));
                }
            }
            let mut selected = json!({"path":spec.path,"revision":revision});
            if let Some(base) = pin.get("base") {
                selected["base"] = base.clone();
            }
            Ok(selected)
        }
    }
}

/// Like Change group in the terminal, keep the old room and take only the
/// published conversation into a fresh room. Bind the exact send to the preview.
pub fn change_group(
    home: &Path,
    id: String,
    thread: String,
    name: String,
    approve: Option<String>,
    token: String,
    mattermost: Option<String>,
) -> Result<Value> {
    let view = call(home, Action::Show { id: id.clone() })?;
    let limits = presets::Config::load_for(home, None)?.choices().limits;
    let (send, mut preview) = gladsheim_core::send::Submission::change_group(
        &view,
        &call(home, Action::Lineups)?,
        name,
        limits,
        token,
        mattermost,
    )?;
    let scope = format!("group:{thread}");
    let binding = rounds::digest(&json!([
        id,
        preview["group"]["version"],
        preview["secrets"],
        send.fingerprint()?,
        gladsheim_core::guide::guard(&view)?
    ]))?;
    if let Some(code) = approve {
        call(
            home,
            Action::Approval {
                op: approvals::Op::Redeem {
                    scope,
                    binding,
                    code,
                    check: false,
                    again: false,
                },
            },
        )?;
        return call(home, Action::Send(Box::new(send)));
    }
    let grant = call(
        home,
        Action::Approval {
            op: approvals::Op::Grant {
                scope,
                binding,
                ttl: VALID,
                replace: true,
            },
        },
    )?;
    preview["code"] = grant["code"].clone();
    Ok(preview)
}

#[test]
fn approval_covers_role_instructions_without_showing_them() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let repo = dir.path().join("repo");
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .status()?
            .success()
    );
    let source = Source::parse(&json!({"path":repo,"revision":"tip"}).to_string())?;
    let config = settings::project_for(dir.path(), &repo)?;
    let profiles = "[profiles]\na='claude:fixture:low'\nb='codex:fixture:low'\n";
    std::fs::write(&config, profiles)?;
    let name = Some("Requirements and rules");
    let mut pin =
        json!({"choice":source.choice(dir.path(), name, false, &mut Default::default())?});
    let original = binding(&pin)?;
    let roles = pin["choice"]["template"].clone();
    assert!(roles["criteria"].is_string());
    let mut edited = pin.clone();
    edited["choice"]["criteria"] = json!("Edited criteria");
    assert_ne!(original, binding(&edited)?);
    assert_eq!(roles["a"], "Requirements");
    assert_eq!(roles["b"], "Project rules");
    std::fs::write(
        config,
        format!("{profiles}[[roles]]\nname='Requirements'\nbrief='Private brief'"),
    )?;
    pin["choice"] = source.choice(dir.path(), name, false, &mut Default::default())?;
    assert!(!pin.to_string().contains("Private brief"));
    assert_ne!(original, binding(&pin)?);
    Ok(())
}

#[test]
fn approval_covers_the_base() -> Result<()> {
    let mut pin = json!({"config":"project","revision":"tip","choice":"pair","request":"why"});
    let original = binding(&pin)?;
    assert_eq!(
        original,
        rounds::digest(&json!(["project", "tip", "pair", "why"]))?
    );
    pin["secrets"] = json!({"count":1});
    let warning = binding(&pin)?;
    assert_ne!(original, warning);
    pin["secrets"]["count"] = json!(0);
    assert_ne!(warning, binding(&pin)?);
    pin["base"] = json!("one");
    let change = binding(&pin)?;
    assert_ne!(original, change);
    pin["base"] = json!("two");
    assert_ne!(change, binding(&pin)?);
    Ok(())
}
