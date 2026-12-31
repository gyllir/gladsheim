//! Only read owner configuration from the Gladsheim home. A project
//! cannot select its own reviewers or implicitly add a private source.
use super::*;
use gladsheim_core::meeting::{Role, Setup};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub knowledge: crate::knowledge::Access,
    pub notifications: bool,
    pub roles: Vec<Role>,
    pub templates: Vec<Template>,
    pub keys: std::collections::BTreeMap<String, char>,
    profiles: std::collections::BTreeMap<String, String>,
    limits: gladsheim_core::defaults::Limits,
    /// Folder for downloaded Git sources. Home config only.
    sources: Option<PathBuf>,
    /// Size of one virtual machine. Home config only.
    vm: Option<VmSize>,
    #[serde(skip)]
    pub project: bool,
    defaults: Defaults,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VmSize {
    pub cpus: u8,
    pub memory_gb: u16,
}
impl Default for VmSize {
    fn default() -> Self {
        Self {
            cpus: 4,
            memory_gb: 4,
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Defaults {
    chat: Option<String>,
    topic: Option<String>,
    review: Option<String>,
    brainstorm: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub name: String,
    pub a: String,
    pub b: Option<String>,
    pub c: Option<String>,
    pub d: Option<String>,
    pub e: Option<String>,
    pub f: Option<String>,
    pub g: Option<String>,
    pub h: Option<String>,

    #[serde(default)]
    pub guide: Vec<String>,
    pub criteria: Option<String>,
    #[serde(default)]
    pub routes: Vec<gladsheim_core::guide::Route>,
}
impl Template {
    pub fn names(&self) -> [Option<&str>; 8] {
        [
            Some(self.a.as_str()),
            self.b.as_deref(),
            self.c.as_deref(),
            self.d.as_deref(),
            self.e.as_deref(),
            self.f.as_deref(),
            self.g.as_deref(),
            self.h.as_deref(),
        ]
    }
}
impl Config {
    pub fn vm_size(home: &Path) -> Result<VmSize> {
        Self::load_for(home, None)?.vm_limits()
    }
    fn vm_limits(&self) -> Result<VmSize> {
        let size = self.vm.unwrap_or_default();
        ensure!(
            size.cpus > 0 && size.memory_gb > 0,
            "[vm] in config.toml needs at least 1 CPU and 1 GB of memory"
        );
        Ok(size)
    }
    /// What only shows once a source or a VM is used.
    pub fn check(&self, home: &Path) -> Result<()> {
        if self.sources.is_some() {
            self.downloads(home)?;
        }
        self.vm_limits().map(drop)
    }
    pub fn load(home: &Path) -> Result<Self> {
        Self::load_for(home, settings::project_path(home).ok())
    }
    pub fn load_for(home: &Path, project: Option<PathBuf>) -> Result<Self> {
        let (path, is_project) = match project {
            Some(p) if p.try_exists()? => (p, true),
            _ => (home.join("config.toml"), false),
        };
        let text = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
            Ok(m) => {
                ensure!(
                    m.is_file() && m.len() <= 131072,
                    "config.toml must be a regular file up to 128 KiB"
                );
                fs::read_to_string(path)?
            }
        };
        Self::parse_for(&text, is_project).context(if is_project {
            "Check the project settings with gladsheim configure --project"
        } else {
            "Check config.toml"
        })
    }
    pub fn parse_for(text: &str, is_project: bool) -> Result<Self> {
        let mut config: Config = toml::from_str(text)?;
        ensure!(
            !is_project || config.templates.iter().all(|t| t.criteria.is_none()),
            "Template criteria belong in the home config.toml"
        );
        // A project must not move where this home keeps its downloads.
        ensure!(
            !is_project || config.sources.is_none(),
            "sources belongs in the home config.toml, not in project settings"
        );
        ensure!(
            !is_project || config.vm.is_none(),
            "[vm] belongs in the home config.toml, not in project settings"
        );
        config.project = is_project;
        config.finish()
    }
    /// Where this home keeps downloaded Git sources: `sources` in its config.toml,
    /// else HOME-sources next to the home, one folder per home. Never inside the
    /// home, which holds state only.
    pub fn sources_dir(home: &Path) -> Result<PathBuf> {
        Self::load_for(home, None)?.downloads(home)
    }
    fn downloads(&self, home: &Path) -> Result<PathBuf> {
        let dir = match &self.sources {
            Some(dir) => dir.clone(),
            None => {
                let mut name = home.file_name().context("home has no name")?.to_owned();
                name.push("-sources");
                home.with_file_name(name)
            }
        };
        ensure!(
            dir.is_absolute()
                && dir
                    .components()
                    .all(|c| !matches!(c, std::path::Component::ParentDir))
                && !dir.starts_with(home),
            "sources in config.toml must be an absolute folder outside the Gladsheim home"
        );
        Ok(dir)
    }
    pub(crate) fn parse(text: &str) -> Result<Self> {
        Self::parse_for(text, false)
    }
    fn finish(self) -> Result<Self> {
        let mut c = self;
        c.limits.validate()?;
        let mut base: Config = toml::from_str(include_str!("presets.toml"))?;
        for (f, key) in &c.keys {
            ensure!(
                matches!(f.as_str(), "F7" | "F8" | "F9" | "F10" | "F11" | "F12")
                    && "ngto3zimwabcdfhjl,/=?".contains(*key),
                "choose F7..F12 and a room shortcut"
            );
        }
        base.roles
            .retain(|r| !c.roles.iter().any(|own| own.name == r.name));
        base.templates
            .retain(|t| !c.templates.iter().any(|own| own.name == t.name));
        c.roles.extend(base.roles);
        c.templates.extend(base.templates);
        for (seat, p) in &c.profiles {
            ensure!(
                gladsheim_core::participants::SEATS.contains(&seat.as_str()),
                "unknown seat"
            );
            parse_profile(p)?;
        }
        for (i, r) in c.roles.iter().enumerate() {
            ensure!(
                !c.roles[..i].iter().any(|other| other.name == r.name),
                "Duplicate role {}",
                r.name
            );
            Setup {
                a: Some(r.clone()),
                ..Setup::default()
            }
            .validate()?;
        }
        for (i, t) in c.templates.iter().enumerate() {
            ensure!(
                !t.name.trim().is_empty()
                    && t.name.len() <= 64
                    && !t.name.chars().any(char::is_control)
                    && !c.templates[..i].iter().any(|other| other.name == t.name),
                "Invalid or duplicate template {}",
                t.name
            );
            c.resolve(&t.name)?.validate()?;
        }
        for key in ['i', 'g', 't', 'n'] {
            c.opening(key)?;
        }
        Ok(c)
    }
    pub fn resolve(&self, name: &str) -> Result<Setup> {
        let t = self
            .templates
            .iter()
            .find(|t| t.name == name)
            .with_context(|| format!("Unknown template {name}"))?;
        let role = |s: &str| {
            self.roles
                .iter()
                .find(|r| r.name == s)
                .cloned()
                .with_context(|| format!("Unknown role {s}"))
        };
        let mut plan = Setup {
            guide: t.guide.clone(),
            criteria: t.criteria.clone(),
            routes: t.routes.clone(),
            ..Setup::default()
        };
        for (slot, name) in plan.roles_mut().into_iter().zip(t.names()) {
            *slot = name.map(role).transpose()?;
        }
        Ok(plan)
    }
    pub fn review(&self, name: &str, seats: usize) -> Result<Setup> {
        let setup = self.resolve(name)?;
        let roles = setup.roles();
        ensure!(
            roles.into_iter().flatten().count() == seats
                && roles.iter().take(seats).all(|r| r.is_some()),
            "Template '{name}' does not fit the reviewer count ({seats}). Choose one role per seat."
        );
        Ok(setup)
    }
    pub fn opening(&self, key: char) -> Result<Setup> {
        let name = match key {
            'g' | 'o' | '3' => &self.defaults.chat,
            'i' => &self.defaults.brainstorm,
            'n' | 'G' => &self.defaults.review,
            _ => &self.defaults.topic,
        };
        Ok(name
            .as_deref()
            .map(|n| self.resolve(n))
            .transpose()?
            .unwrap_or_default())
    }
    pub fn profile(&self, seat: &str, remembered: String) -> String {
        self.choices().profile(seat, remembered)
    }
    pub fn choices(&self) -> gladsheim_core::defaults::Opening {
        gladsheim_core::defaults::Opening {
            profiles: self.profiles.clone(),
            limits: self.limits,
            source: if self.project { "project" } else { "home" },
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_defaults_and_strict_validation() -> Result<()> {
        let defaults = Config::parse("")?;
        assert_eq!(defaults.profile("a", "last".into()), "last");
        assert_eq!((defaults.roles.len(), defaults.templates.len()), (9, 5));
        assert!(
            defaults
                .review("Diagnosis", 2)?
                .criteria
                .unwrap()
                .contains("falsifiable")
        );
        assert!(defaults.review("Diagnosis", 1).is_err());
        let example = Config::parse(include_str!("../examples/config.toml"))?;
        assert_eq!(example.profile("a", "last".into()), "claude:default:medium");
        assert_eq!(example.opening('t')?.a.unwrap().name, "Support");
        assert!(example.opening('g')?.a.is_none());
        assert_eq!(example.opening('t')?.routes.len(), 2);
        assert!(
            Config::parse(
                &include_str!("../examples/config.toml")
                    .replace("if_deferred = 2", "if_deferred = 1")
            )
            .is_err()
        );
        for bad in [
            "[profiles]\na='anything'",
            "[defaults]\nchat='missing'",
            "files=['file']",
            "[[roles]]\nname='Skeptic'\nbrief='one'\n[[roles]]\nname='Skeptic'\nbrief='two'",
            "[[templates]]\nname='Custom'\na='Architect'\n[[templates]]\nname='Custom'\na='Operations'",
        ] {
            assert!(Config::parse(bad).is_err());
        }
        Ok(())
    }
    #[test]
    fn only_home_templates_can_set_criteria() -> Result<()> {
        let config = "[[templates]]\nname='Build'\na='Architect'\ncriteria='Run the tests'";
        assert_eq!(
            Config::parse(config)?
                .review("Build", 1)?
                .criteria
                .as_deref(),
            Some("Run the tests")
        );
        assert!(Config::parse_for(config, true).is_err());
        assert!(Config::parse(&config.replace("Run the tests", " ")).is_err());
        assert!(
            Config::parse("")?
                .resolve("Architecture")?
                .criteria
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn review_templates_use_the_owners_roles_and_seat_count() -> Result<()> {
        let name = "Requirements and rules";
        let config = Config::parse("[[roles]]\nname='Requirements'\nbrief='Read the ticket.'")?;
        let review = config.review(name, 2)?;
        assert_eq!(review.a.unwrap().brief, "Read the ticket.");
        assert_eq!(review.b.unwrap().name, "Project rules");
        assert!(!review.guide.is_empty());
        assert!(config.review(name, 1).is_err());
        assert!(config.review(name, 3).is_err());
        let custom = Config::parse("[[templates]]\nname='Requirements and rules'\na='Skeptic'")?;
        assert_eq!(custom.review(name, 1)?.a.unwrap().name, "Skeptic");
        assert!(custom.review(name, 2).is_err());
        Ok(())
    }
    #[test]
    fn downloads_live_outside_the_home() -> Result<()> {
        let t = tempfile::tempdir()?;
        let home = t.path().join("home");
        fs::create_dir(&home)?;
        assert_eq!(Config::sources_dir(&home)?, t.path().join("home-sources"));
        let set = |v: &Path| fs::write(home.join("config.toml"), format!("sources={v:?}\n"));
        set(&t.path().join("mount"))?;
        assert_eq!(Config::sources_dir(&home)?, t.path().join("mount"));
        for bad in [
            home.join("sources"),
            "relative".into(),
            t.path().join("a/../b"),
        ] {
            set(&bad)?;
            assert!(Config::sources_dir(&home).is_err());
        }
        // A project file never moves the downloads.
        let project = t.path().join("project.toml");
        fs::write(&project, "sources='/elsewhere'\n")?;
        assert!(Config::load_for(&home, Some(project)).is_err());
        Ok(())
    }
}
