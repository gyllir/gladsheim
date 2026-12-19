//! Effective opening settings. A running conversation owns its choices.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub turns: i64,
    pub hours: i64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            turns: 20,
            hours: 24,
        }
    }
}
impl Limits {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (1..=100).contains(&self.turns) && (1..=720).contains(&self.hours),
            "Use 1 to 100 turns and 1 to 720 hours"
        );
        Ok(())
    }
}
#[derive(Default, Serialize)]
pub struct Opening {
    pub source: &'static str,
    pub profiles: BTreeMap<String, String>,
    pub limits: Limits,
}
impl Opening {
    pub fn profile(&self, seat: &str, remembered: String) -> String {
        self.profiles.get(seat).cloned().unwrap_or(remembered)
    }
}

/// The same location is used to configure a project and to read its opening
/// settings. Callers must surface resolution errors for an explicit target.
pub fn project_path(home: &std::path::Path, dir: &std::path::Path) -> Result<std::path::PathBuf> {
    Ok(home.join(format!("project-{}.toml", crate::project::key(dir)?)))
}

/// Values intentionally set for one opening survive a change of checkout.
/// Limits stay textual until validation so switching never drops an unfinished edit.
#[derive(Clone, Default)]
pub struct Overrides {
    pub profiles: BTreeMap<String, String>,
    pub turns: Option<String>,
    pub hours: Option<String>,
    pub setup: Option<crate::meeting::Setup>,
}

impl Opening {
    pub fn participant(
        &self,
        seat: &str,
        remembered: &str,
        edits: &Overrides,
    ) -> (String, &'static str) {
        if let Some(value) = edits.profiles.get(seat) {
            (value.clone(), "custom")
        } else if let Some(value) = self.profiles.get(seat) {
            (value.clone(), self.source)
        } else {
            (remembered.to_owned(), "recent")
        }
    }
    pub fn budget(&self, edits: &Overrides) -> (String, String) {
        (
            edits
                .turns
                .clone()
                .unwrap_or_else(|| self.limits.turns.to_string()),
            edits
                .hours
                .clone()
                .unwrap_or_else(|| self.limits.hours.to_string()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switch_checkout_preserves_only_explicit_choices() {
        let home = Opening {
            source: "home",
            profiles: BTreeMap::from([("a".into(), "medium".into())]),
            ..Opening::default()
        };
        let project = Opening {
            source: "project",
            profiles: BTreeMap::from([("a".into(), "high".into()), ("b".into(), "low".into())]),
            limits: Limits { turns: 7, hours: 2 },
        };
        let mut edits = Overrides::default();
        assert_eq!(
            home.participant("a", "old", &edits),
            ("medium".into(), "home")
        );
        edits.profiles.insert("b".into(), "chosen".into());
        edits.hours = Some("10".into());
        assert_eq!(
            project.participant("a", "old", &edits),
            ("high".into(), "project")
        );
        assert_eq!(
            project.participant("b", "old", &edits),
            ("chosen".into(), "custom")
        );
        assert_eq!(project.budget(&edits), ("7".into(), "10".into()));
        assert_eq!(home.budget(&edits), ("20".into(), "10".into()));
        assert_eq!(
            home.participant("c", "last", &edits),
            ("last".into(), "recent")
        );
    }
}

pub fn validate_profile(provider: &str, model: &str, effort: &str) -> Result<()> {
    ensure!(matches!(provider, "codex" | "claude"), "unknown provider");
    ensure!(
        !model.is_empty()
            && !model.starts_with('-')
            && model
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)),
        "invalid model"
    );
    ensure!(
        matches!(effort, "low" | "medium" | "high"),
        "unsupported effort"
    );
    Ok(())
}
pub fn parse_profile(spec: &str) -> Result<(&str, &str, &str)> {
    let mut parts = spec.splitn(3, ':');
    let provider = parts.next().unwrap_or_default();
    let model = parts.next().unwrap_or_default();
    let effort = parts.next().context("expected provider:model:effort")?;
    validate_profile(provider, model, effort)?;
    Ok((provider, model, effort))
}

impl Overrides {
    pub fn plan(&self, default: crate::meeting::Setup) -> Result<crate::meeting::Setup> {
        let plan = self.setup.clone().unwrap_or(default);
        plan.validate()?;
        Ok(plan)
    }
}

/// Validate the effective launch after merging defaults and edits. Manual
/// clients can queue work without specifying a native profile.
pub fn validate_launch(
    profiles: &[String],
    turns: &str,
    hours: &str,
    plan: &crate::meeting::Setup,
) -> Result<Limits> {
    for (seat, p) in crate::participants::SEATS.into_iter().zip(profiles) {
        parse_profile(p).with_context(|| format!("Invalid profile for {seat}"))?;
    }
    let limits = Limits {
        turns: turns.parse().context("Check turn budget")?,
        hours: hours.parse().context("Check hours")?,
    };
    limits.validate()?;
    ensure!(
        (profiles.len() as i64) <= limits.turns
            && profiles.len() <= crate::participants::SEATS.len(),
        "Allow at least one turn for each participant"
    );
    plan.validate()?;
    Ok(limits)
}

#[test]
fn validate_overrides_before_launch() {
    let bad = crate::meeting::Setup {
        a: Some(crate::meeting::Role {
            name: String::new(),
            brief: String::new(),
        }),
        ..Default::default()
    };
    let edits = Overrides {
        setup: Some(bad),
        ..Default::default()
    };
    assert!(edits.plan(Default::default()).is_err());
    let p = [
        "claude:fixture:medium".to_owned(),
        "codex:fixture:high".to_owned(),
    ];
    let plan = crate::meeting::Setup::default();
    assert!(validate_launch(&p, "1", "2", &plan).is_err());
    assert!(validate_launch(&p, "10", "-", &plan).is_err());
    assert!(validate_launch(&["invalid".into()], "2", "1", &plan).is_err());
    assert_eq!(validate_launch(&p, "7", "2", &plan).unwrap().turns, 7);
}

/// Suggest a cursor position only. A missing provider must never fall
/// through to an unrelated profile. Keep the saved choice if still listed.
pub fn provider_choice<'a>(
    listed: impl IntoIterator<Item = &'a str>,
    provider: &str,
    saved: &str,
) -> Option<usize> {
    let mut first = None;
    for (index, spec) in listed.into_iter().enumerate() {
        if parse_profile(spec).is_ok_and(|(p, _, _)| p == provider) {
            if spec == saved {
                return Some(index);
            }
            first.get_or_insert(index);
        }
    }
    first
}

#[test]
fn provider_jump_respects_saved_profile_and_missing_clients() {
    let mut catalog = vec!["claude:sonnet:low"; 45];
    catalog.extend(["codex:bad:x", "codex:x:low", "codex:x:high"]);
    assert_eq!(
        provider_choice(catalog.iter().copied(), "codex", ""),
        Some(46)
    );
    assert_eq!(
        provider_choice(catalog.iter().copied(), "codex", "codex:x:high"),
        Some(47)
    );
    assert_eq!(
        provider_choice(catalog.iter().copied(), "claude", "codex:x:low"),
        Some(0)
    );
    assert_eq!(
        provider_choice(["claude:sonnet:low"], "codex", "codex:x:low"),
        None
    );
}
