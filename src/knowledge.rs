//! An explicit Markdown exchange directory. No crawler and no ambient writes.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
pub mod exchange;

#[derive(Default, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Access {
    root: PathBuf,
    read: bool,
    write: bool,
}
impl Access {
    pub(crate) fn path(&self, note: &Path, write: bool) -> Result<PathBuf> {
        ensure!(
            if write { self.write } else { self.read },
            "knowledge access disabled for this operation"
        );
        ensure!(
            self.root.is_absolute() && self.root.is_dir(),
            "configure an absolute knowledge root"
        );
        let root = self.root.canonicalize()?;
        ensure!(
            note.extension().is_some_and(|s| s == "md")
                && note
                    .to_str()
                    .is_some_and(|s| !s.contains(':') && !s.chars().any(char::is_control)),
            "choose a relative .md note"
        );
        let mut path = root.clone();
        for part in note.components() {
            ensure!(
                matches!(part, std::path::Component::Normal(_)),
                "invalid note path"
            );
            path.push(part);
            if path.try_exists()? {
                ensure!(
                    !path.symlink_metadata()?.is_symlink(),
                    "linked note paths are disabled"
                );
            }
        }
        let parent = path.parent().context("missing parent")?.canonicalize()?;
        ensure!(parent.starts_with(root), "outside knowledge root");
        Ok(parent.join(path.file_name().context("missing note name")?))
    }
    pub(crate) fn original(&self, path: &Path) -> Result<(String, String)> {
        let exists = path.try_exists()?;
        let before = if exists {
            self.read(path.strip_prefix(self.root.canonicalize()?)?)?
        } else {
            String::new()
        };
        let digest = rounds::digest(&json!([exists, before]))?;
        Ok((before, digest))
    }

    pub fn read(&self, note: &Path) -> Result<String> {
        let path = self.path(note, false)?;
        let md = path.symlink_metadata()?;
        ensure!(
            md.is_file() && md.len() <= 2_097_152,
            "expected a regular note up to 2 MiB"
        );
        Ok(fs::read_to_string(path)?)
    }
}
#[derive(Subcommand, Serialize, Deserialize)]
pub enum Operation {
    /// Set one seat's access to one Markdown note in this room.
    Grant {
        id: String,
        seat: String,
        profile: String,
        note: PathBuf,
        permission: exchange::Permission,
    },
    /// Show effective access and pending changes in a room.
    Rights { id: String },
    /// Reviewer helper. Read a note with this job's permissions.
    Consult { note: PathBuf },
    /// Reviewer helper. Preview a proposal, addition or replacement.
    Change {
        note: PathBuf,
        text: String,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Inspect, approve or decline a proposed replacement.
    Inspect {
        ticket: String,
        #[arg(long, conflicts_with = "reject")]
        approve: Option<String>,
        #[arg(long)]
        reject: bool,
    },
    /// Preview a compact record of published replies with source links.
    Digest {
        id: String,
        note: PathBuf,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Read one explicitly named Markdown note.
    Read { note: PathBuf },
    /// Preview a human decision export. Never overwrite another note.
    Publish {
        id: String,
        note: PathBuf,
        #[arg(long)]
        approve: Option<String>,
        /// Retain the previous note and bind its content hash into this version.
        #[arg(long)]
        supersedes: Option<PathBuf>,
    },
}
pub fn run(home: &Path, cmd: Operation) -> Result<Value> {
    if !matches!(
        cmd,
        Operation::Read { .. } | Operation::Publish { .. } | Operation::Digest { .. }
    ) {
        return exchange::request(home, cmd);
    }
    ensure!(
        env::var_os("GLADSHEIM_JOB").is_none(),
        "requires owner context"
    );
    let access = presets::Config::load(home)?.knowledge;
    match cmd {
        Operation::Digest { id, note, approve } => {
            let path = access.path(&note, true)?;
            ensure!(!path.try_exists()?, "choose a new note name");
            let view = call(home, Action::Show { id: id.clone() })?;
            publish(&path, &id, &summary(&view)?, approve)
        }
        Operation::Read { note } => Ok(json!({"text":access.read(&note)?})),
        Operation::Publish {
            id,
            note,
            approve,
            supersedes,
        } => {
            let path = access.path(&note, true)?;
            ensure!(!path.try_exists()?, "choose a new note name");
            let body = call(home, Action::Export { id: id.clone() })?;
            let header = if let Some(previous) = supersedes {
                let old = access.read(&previous)?;
                let first = old.lines().next().context("empty predecessor")?;
                let version = first
                    .strip_prefix("<!-- Gladsheim ADR v")
                    .and_then(|s| s.strip_suffix(" -->"))
                    .and_then(|n| n.parse::<u32>().ok())
                    .and_then(|n| n.checked_add(1))
                    .context("expected a versioned Gladsheim decision")?;
                format!(
                    "<!-- Gladsheim ADR v{version} -->\n\nSupersedes\n\n    {}\n    SHA-256 {:x}\n",
                    previous.display(),
                    Sha256::digest(old.as_bytes())
                )
            } else {
                "<!-- Gladsheim ADR v1 -->\n".into()
            };
            let text = format!("{header}\n{}", body.as_str().context("no decision")?);
            publish(&path, &id, &text, approve)
        }
        _ => unreachable!(),
    }
}
fn publish(path: &Path, id: &str, text: &str, approve: Option<String>) -> Result<Value> {
    let mut preview = json!({"path":path,"id":id,"text":text});
    let digest = rounds::digest(&preview)?;
    if let Some(hash) = approve {
        ensure!(hash == digest, "preview changed");
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("missing parent")?)?;
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)?;
        let sha256 = format!("{:x}", Sha256::digest(text.as_bytes()));
        Ok(json!({"written":path,"sha256":sha256}))
    } else {
        preview["approve"] = json!(digest);
        Ok(preview)
    }
}

fn summary(v: &Value) -> Result<String> {
    let jobs = v["jobs"].as_array().context("missing answers")?;
    ensure!(
        match v["phase"].as_str() {
            Some("open" | "superseded" | "decided") => true,
            // The room view has answers after a stop only if they were published before.
            Some("stopped") => jobs
                .iter()
                .any(|j| j["shared"] == true && j["answer"].is_string()),
            _ => false,
        },
        "reveal answers first"
    );
    let mut body = format!(
        "# Conversation digest\n\nRoom {} at {}\n\n",
        v["id"], v["revision"]
    );
    let mut refs = String::new();
    if let Some(decision) = v["decision"].as_str() {
        body += "## Owner decision\n\n";
        for line in decision.lines() {
            body += &format!("    {line}\n")
        }
    } else {
        body += "No decision recorded.\n"
    }
    body += "\n## Published excerpts\n\n";
    for (i, j) in jobs.iter().enumerate() {
        if j["shared"] != true {
            continue;
        }
        let n = i + 1;
        let text = j["answer"].as_str().unwrap_or("[No published answer]");
        let excerpt = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut short = excerpt.chars().take(240).collect::<String>();
        if short.len() < excerpt.len() {
            short.push('…')
        }
        body += &format!("[Answer {n}](#answer-{n})\n\n    {short}\n\n");
        refs += &format!(
            "### Answer {n}\n\n    Seat {}   Job {}\n",
            j["seat"], j["job"]
        );
    }
    for p in v["points"].as_array().into_iter().flatten() {
        body += &format!("Point {} · {}\n\n", p["number"], p["status"]);
    }
    Ok(format!("{body}## Sources\n\n{refs}"))
}
