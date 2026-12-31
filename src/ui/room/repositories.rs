//! Bridge pins are read-only suggestions. Local history never grants channel access.
use super::*;

use crate::channel::catalog;
fn recent(home: &Path) -> Vec<String> {
    fs::read(home.join("recent-repos.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub(super) fn remember(home: &Path, path: &str) -> Result<()> {
    let path = gladsheim_core::repository_root(Path::new(path))?;
    let path = path.to_str().context("non UTF-8 repository")?;
    let mut list = recent(home);
    list.retain(|p| p != path);
    list.insert(0, path.to_owned());
    list.truncate(12);
    let mut file = tempfile::NamedTempFile::new_in(home)?;
    serde_json::to_writer(&mut file, &list)?;
    file.persist(home.join("recent-repos.json"))?;
    Ok(())
}

// A managed source may have moved since the catalog was loaded.
// Use the same entry for the label, the details and the selected checkout.
fn pin<'a>(spec: &'a Value, source: Option<&'a Entry>) -> Result<(&'a str, &'a str)> {
    let (path, rev) = match source {
        Some(e) => (
            e.path.to_str().context("non UTF-8 repository")?,
            e.revision(),
        ),
        None => (field(&spec["path"]), field(&spec["revision"])),
    };
    ensure!(
        Path::new(path).is_absolute()
            && matches!(rev.len(), 40 | 64)
            && rev.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid Mattermost project pin"
    );
    Ok((path, rev))
}

#[test]
fn selected_pin_matches_the_displayed_source() {
    let path = env::temp_dir();
    let spec = json!({"path": path.join("old"), "revision": "a".repeat(40)});
    let entry: Entry = serde_json::from_value(json!({
        "name":"project", "path":path, "managed":false, "head":"b".repeat(40), "pinned":"c".repeat(40)
    })).unwrap();
    let (selected, revision) = pin(&spec, Some(&entry)).unwrap();
    assert_eq!(Path::new(selected), entry.path);
    assert_eq!(revision, entry.revision());
    assert!(detail(&entry).contains(revision));
    assert!(label(&entry).contains(&revision[..12]));
}

pub(super) fn choose(home: &Path, automatic: bool) -> Result<Option<(String, String)>> {
    let mut entries = Vec::new();
    let mut public = std::collections::BTreeMap::new();
    let mut labels = Vec::new();
    let data = catalog(home)?;
    let managed = crate::channel::sources(home);
    if let Some(projects) = data["projects"].as_object() {
        for (name, spec) in projects {
            let source = managed.iter().find(|e| &e.name == name);
            let (path, rev) = pin(spec, source)?;
            if let Some(e) = source {
                labels.push((label(e), detail(e)));
                entries.push((path.to_owned(), rev.to_owned()));
                continue;
            }
            let kind = if spec.get("github_snapshot").is_some() {
                public.insert(entries.len(), (name.clone(), spec.clone()));
                "GitHub snapshot"
            } else {
                "Mattermost"
            };
            labels.push((
                format!("{name}   ·   {kind}   ·   {}", &rev[..12]),
                format!("Pinned commit {rev}\n{path}"),
            ));
            entries.push((path.to_owned(), rev.to_owned()));
        }
    }
    for path in recent(home) {
        if entries.iter().any(|(p, _)| p == &path) {
            continue;
        }
        let name = Path::new(&path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&path);
        labels.push((format!("{name}   ·   Recent   ·   HEAD"), path.clone()));
        entries.push((path, "HEAD".into()));
    }
    if automatic && entries.is_empty() {
        return Ok(Some((String::new(), "HEAD".into())));
    }
    labels.push((
        "Enter a local path".into(),
        "Choose a checkout on this machine. Only committed changes are included.".into(),
    ));
    labels.push((
        "Manage repositories".into(),
        "Add from a Git URL, update, pin, unpin, switch branch or remove. Same list as the channel.".into(),
    ));
    let Some(i) = setup::choose("Repository   ·   choose a checkout", labels)? else {
        return Ok(None);
    };
    if i == entries.len() + 1 {
        manage(home)?;
        return choose(home, automatic);
    }
    if let Some((name, spec)) = public.get(&i) {
        ensure!(
            std::env::var_os("GLADSHEIM_JOB").is_none(),
            "Owner required"
        );
        let source: gladsheim_core::github::Source = serde_json::from_value(spec.clone())?;
        let plan = source.preview()?;
        if plan.download {
            if !setup::download(&plan)? {
                return Ok(None);
            }
            ensure!(
                catalog(home)?["projects"][name] == *spec,
                "Project changed. Choose it again."
            );
            setup::fetching(&plan)?;
            source.acquire(&plan.approval)?;
        }
    }
    Ok(Some(
        entries
            .get(i)
            .cloned()
            .unwrap_or_else(|| (String::new(), "HEAD".into())),
    ))
}

use crate::presets::Config;
use gladsheim_core::{defaults::Overrides, meeting::Setup, participants::SEATS};

/// Per unsent Git message. Never change an existing room's settings.
#[derive(Clone, Default)]
pub(super) struct Target {
    pub count: usize,
    pub remembered: Vec<String>,
    pub fallback: Setup,
    pub edits: Overrides,
    applied: Option<String>,
    labels: Vec<String>,
    previous: Vec<String>,
    /// The settings the checkout brought, without the owner's edits.
    supplied: Option<Setup>,
}

/// The settings of another checkout. What the owner changed since `before` comes `from`
/// one of the two instead: from `before` it still counts as changed at the next checkout.
fn carry(now: &Setup, before: &Setup, mut next: Setup, from: &Setup) -> Setup {
    for (((slot, now), before), from) in next
        .roles_mut()
        .into_iter()
        .zip(now.roles())
        .zip(before.roles())
        .zip(from.roles())
    {
        if now != before {
            slot.clone_from(from);
        }
    }
    if now.criteria != before.criteria {
        next.criteria.clone_from(&from.criteria);
    }
    if now.sources != before.sources {
        next.sources.clone_from(&from.sources);
    }
    let guide = |s: &Setup| (s.guide.clone(), s.routes.clone(), s.step, s.previous_step);
    if guide(now) != guide(before) {
        (next.guide, next.routes, next.step, next.previous_step) = guide(from);
    }
    next
}
#[test]
fn edits_before_the_first_loaded_checkout_stay() -> Result<()> {
    let home = tempfile::tempdir()?;
    let config = home.path().join("config.toml");
    fs::write(&config, "broken")?;
    let mut target = Target {
        count: 2,
        remembered: vec!["claude:own:low".into(), String::new()],
        ..Default::default()
    };
    let mut plan = Setup::default();
    let mut values = ["Question", "", "", "", "HEAD", "8", "24"].map(String::from);
    let mut sync = |values: &mut [String]| {
        let mut config = Config::parse("")?;
        target.sync(home.path(), &mut config, &mut plan, values, false)
    };
    assert!(sync(&mut values).is_err());
    values[2] = "codex:mine:high".into();
    values[5] = "17".into();
    assert!(sync(&mut values).is_err());
    fs::write(&config, "")?;
    sync(&mut values)?;
    assert_eq!(values[1..3], ["claude:own:low", "codex:mine:high"]);
    assert_eq!(values[5], "17");
    Ok(())
}
#[test]
fn another_checkout_brings_its_roles_but_keeps_an_attached_source() -> Result<()> {
    let role = |name: &str| json!({"name":name,"brief":"Brief"});
    let setup = |value: Value| serde_json::from_value::<Setup>(value);
    let empty = json!({"sources":[],"guide":[],"step":0,"history_start":0});
    let with = |fields: Value| {
        let mut value = empty.clone();
        for (key, field) in fields.as_object().unwrap() {
            value[key] = field.clone();
        }
        setup(value)
    };
    let source = json!([{"label":"notes","text":"one"}]);
    let before = with(json!({"a":role("X"),"b":role("X"),"criteria":"x"}))?;
    let now = with(json!({"a":role("X"),"b":role("Mine"),"criteria":"x","sources":source}))?;
    let next = with(json!({"a":role("Y"),"b":role("Y"),"criteria":"y","guide":["Why?"]}))?;
    let want = with(
        json!({"a":role("Y"),"b":role("Mine"),"criteria":"y","guide":["Why?"],
        "sources":source}),
    )?;
    assert!(carry(&now, &before, next, &now) == want);
    // The next checkout has the owner's role as its default, the one after it does not.
    let same = with(json!({"a":role("Y"),"b":role("Mine")}))?;
    let last = with(json!({"a":role("Z"),"b":role("Z")}))?;
    let (now, before) = (
        carry(&now, &before, same.clone(), &now),
        carry(&now, &before, same, &before),
    );
    let got = carry(&now, &before, last, &now);
    assert!(got == with(json!({"a":role("Z"),"b":role("Mine"),"sources":source}))?);
    Ok(())
}
impl Target {
    pub fn reopen(&mut self) {
        self.applied = None;
    }
    pub fn label(&self, index: usize) -> Option<&str> {
        self.labels.get(index.checked_sub(1)?).map(String::as_str)
    }
    pub fn sync(
        &mut self,
        home: &Path,
        config: &mut Config,
        plan: &mut Setup,
        values: &mut [String],
        editing_path: bool,
    ) -> Result<()> {
        let i = values.len() - 4;
        let n = self.remembered.len();
        let shown = |values: &[String]| {
            let budget = &values[i + 2..];
            values[1..=n].iter().chain(budget).cloned().collect()
        };
        let before = self.supplied.get_or_insert_with(|| plan.clone());
        if self.previous.is_empty() {
            self.previous = shown(values);
        } else {
            for (j, &seat) in SEATS.iter().take(n).enumerate() {
                if self.previous[j] != values[j + 1] {
                    self.edits
                        .profiles
                        .insert(seat.into(), values[j + 1].clone());
                    if let Some(label) = self.labels.get_mut(j) {
                        *label = format!("Profile {}   ·   custom", seat.to_uppercase());
                    }
                }
            }
            if self.previous[n] != values[i + 2] {
                self.edits.turns = Some(values[i + 2].clone());
            }
            if self.previous[n + 1] != values[i + 3] {
                self.edits.hours = Some(values[i + 3].clone());
            }
        }
        if !editing_path
            && let Some(rest) = values[i].strip_prefix('~')
            && rest.starts_with(std::path::is_separator)
            && let Some(user) = env::home_dir()
        {
            let rest = rest.trim_start_matches(std::path::is_separator);
            values[i] = user.join(rest).to_string_lossy().into_owned();
        }
        let path = &values[i];
        if (!editing_path || path.is_empty()) && self.applied.as_ref() != Some(path) {
            let target = if path.is_empty() {
                None
            } else {
                Some(crate::settings::project_for(home, Path::new(path))?)
            };
            let next = Config::load_for(home, target)?;
            let mut base = next.opening('n')?;
            if base == Setup::default() {
                base = self.fallback.clone();
            }
            let mut base = self.edits.plan(base)?;
            base.restrict(self.count);
            let merged = carry(plan, before, base.clone(), plan);
            merged.validate()?;
            *before = carry(plan, before, base, before);
            *plan = merged;
            let choices = next.choices();
            self.applied = Some(path.clone());
            self.labels.clear();
            let path = path.clone(); // ponytail: owned copy, values are rewritten below
            for (j, &seat) in SEATS.iter().take(n).enumerate() {
                let (spec, source) = choices.participant(seat, &self.remembered[j], &self.edits);
                values[j + 1] = spec;
                // A project deviation names its own undo, no file to look for.
                let undo = if source == "project" && !path.is_empty() {
                    " (undo: defaults --reset --repo)"
                } else {
                    ""
                };
                self.labels.push(format!(
                    "Profile {}   ·   {source}{undo}",
                    seat.to_uppercase()
                ));
            }
            (values[i + 2], values[i + 3]) = choices.budget(&self.edits);
            *config = next;
        }
        self.previous = shown(values);
        Ok(())
    }
}

use gladsheim_core::sources::{Entry, Op};

fn label(e: &Entry) -> String {
    let state = match &e.pinned {
        Some(p) if *p != e.head => format!("pinned {}   ·   branch at {}", &p[..12], &e.head[..12]),
        Some(p) => format!("pinned {}", &p[..12]),
        None => format!(
            "{}   ·   {}",
            e.branch.as_deref().unwrap_or("HEAD"),
            &e.head[..12]
        ),
    };
    format!("{}   ·   {state}", e.name)
}

fn detail(e: &Entry) -> String {
    let origin = e
        .remote
        .clone()
        .unwrap_or_else(|| "Local checkout, read only".into());
    format!("Commit {}\n{origin}\n{}", e.revision(), e.path.display())
}

/// Same operations and checks as `!glad repo` and `gladsheim source`.
pub(super) fn manage(home: &Path) -> Result<()> {
    let entries = crate::channel::sources(home);
    let mut items: Vec<_> = entries.iter().map(|e| (label(e), detail(e))).collect();
    items.push((
        "Add from a Git URL".into(),
        "Shows branch and commit before any download. Private repositories use this computer's Git login.".into(),
    ));
    items.push((
        "Add a local checkout".into(),
        "Gladsheim only reads it.".into(),
    ));
    let Some(i) = setup::choose("Repositories   ·   manage", items)? else {
        return Ok(());
    };
    let op = if i == entries.len() {
        let Some(url) = setup::ask(
            "Add repository   ·   URL",
            "https, ssh or git@host:owner/repo",
        )?
        else {
            return Ok(());
        };
        let Some(name) = setup::ask(
            "Add repository   ·   name",
            "Letters, digits, dot, dash or underscore",
        )?
        else {
            return Ok(());
        };
        let branch = setup::ask(
            "Add repository   ·   branch",
            "Enter a branch, or Esc for the default branch",
        )?;
        Op::Add {
            name,
            url,
            branch,
            reserve_mib: 1024,
            approve: None,
        }
    } else if i == entries.len() + 1 {
        let Some(path) = setup::ask(
            "Add local checkout   ·   path",
            "Absolute path on this computer",
        )?
        else {
            return Ok(());
        };
        let Some(name) = setup::ask(
            "Add local checkout   ·   name",
            "Letters, digits, dot, dash or underscore",
        )?
        else {
            return Ok(());
        };
        Op::Local {
            name,
            path: path.into(),
        }
    } else {
        let e = &entries[i];
        let name = e.name.clone();
        let mut actions = vec![
            (
                "Update",
                if e.managed {
                    "Fetch the branch and fast-forward. Local edits or a rewritten branch stop it."
                } else {
                    "Read the current HEAD of your checkout. Nothing is changed."
                },
            ),
            (
                "Pin a commit",
                "Keep new conversations on one commit while the branch moves on.",
            ),
        ];
        if e.pinned.is_some() {
            actions.push(("Unpin", "Follow the branch again."));
        }
        if e.managed {
            actions.push((
                "Switch branch",
                "Follow another branch of the same repository. Shows a preview first.",
            ));
        }
        actions.push((
            "Remove",
            "Shows first whether a copy is deleted. Existing conversations keep their copies.",
        ));
        let titles: Vec<_> = actions
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        let Some(a) = setup::choose(&format!("Repositories   ·   {name}"), titles)? else {
            return Ok(());
        };
        match actions[a].0 {
            "Update" => Op::Update { name },
            "Pin a commit" => {
                let Some(revision) = setup::ask(
                    "Pin   ·   commit",
                    "Commit, tag or branch. Stored as a full commit.",
                )?
                else {
                    return Ok(());
                };
                Op::Pin { name, revision }
            }
            "Unpin" => Op::Unpin { name },
            "Switch branch" => {
                let Some(branch) = setup::ask(
                    "Switch branch   ·   branch",
                    &format!(
                        "A branch of the remote. Now on {}",
                        e.branch.as_deref().unwrap_or("HEAD")
                    ),
                )?
                else {
                    return Ok(());
                };
                Op::Switch {
                    name,
                    branch,
                    approve: None,
                }
            }
            _ => Op::Remove {
                name,
                approve: None,
            },
        }
    };
    let run = |op: Op| {
        gladsheim_core::sources::run(
            &crate::presets::Config::sources_dir(home)?,
            op,
            crate::channel::sources(home),
            |a| call(home, a),
        )
    };
    let result = match op.clone() {
        Op::Add {
            name,
            url,
            reserve_mib,
            ..
        } => run(op).and_then(|v| {
            let p = &v["preview"];
            // Branch, commit and target first, the long URL last, all scrollable (N28).
            let text = format!(
                "Branch {}\nCommit {}\nSaved at {}\nNeeds {} MiB free before the download starts.\nFrom {}",
                p["branch"].as_str().unwrap_or_default(),
                p["revision"].as_str().unwrap_or_default(),
                p["path"].as_str().unwrap_or_default(),
                reserve_mib,
                p["url"].as_str().unwrap_or_default(),
            );
            setup::read(
                "Download this repository?",
                "Read the whole preview before deciding",
                &text,
            )?;
            if !confirm("Download this repository?", "Download", &text)? {
                return Ok(None);
            }
            setup::waiting("Repository   ·   downloading", &text)?;
            let approve = p["approval"].as_str().map(String::from);
            run(Op::Add {
                name,
                url,
                branch: Some(p["branch"].as_str().unwrap_or_default().into()),
                reserve_mib,
                approve,
            })
            .map(Some)
        }),
        Op::Remove { name, .. } => run(op).and_then(|v| {
            let text = if v["delete_copy"] == true {
                "The copy Gladsheim created is deleted."
            } else {
                "Only the entry is removed. Your checkout stays unchanged."
            };
            if !confirm(&format!("Remove {name}?"), "Remove", text)? {
                return Ok(None);
            }
            let approve = v["approval"].as_str().map(String::from);
            run(Op::Remove { name, approve }).map(Some)
        }),
        Op::Update { .. } => {
            setup::waiting("Repository   ·   updating", "Fetching the branch")?;
            run(op).map(Some)
        }
        Op::Switch { name, branch, .. } => {
            setup::waiting("Repository   ·   reading the remote branch", &branch)?;
            run(op).and_then(|v| {
                // The core's preview text, unchanged.
                let p = &v["preview"];
                let text = p["summary"].as_str().unwrap_or_default();
                setup::read(
                    "Switch branch?",
                    "Read the whole preview before deciding",
                    text,
                )?;
                if !confirm(&format!("Switch {name} to {branch}?"), "Switch", text)? {
                    return Ok(None);
                }
                setup::waiting("Repository   ·   switching", &branch)?;
                let approve = p["approval"].as_str().map(String::from);
                run(Op::Switch {
                    name,
                    branch,
                    approve,
                })
                .map(Some)
            })
        }
        _ => run(op).map(Some),
    };
    match result {
        Ok(None) => Ok(()),
        Ok(Some(v)) => setup::read(
            "Repositories",
            v["result"].as_str().unwrap_or("done"),
            &serde_json::from_value::<Entry>(v["source"].clone())
                .map(|e| format!("{}\n{}", label(&e), detail(&e)))
                .unwrap_or_default(),
        ),
        Err(e) => setup::read("Repositories", "Not changed", &format!("{e:#}")),
    }
}

/// Back comes first, so Enter alone changes nothing (N28).
pub(super) fn confirm(title: &str, action: &str, text: &str) -> Result<bool> {
    Ok(setup::choose(
        title,
        vec![
            ("Back".into(), "Nothing changes.".into()),
            (action.into(), text.into()),
        ],
    )? == Some(1))
}
