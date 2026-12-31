use super::*;
use gladsheim_core::meeting::Source;

fn local(path: &str) -> Result<PathBuf> {
    if let Some(sub) = path.strip_prefix('~')
        && sub.starts_with(std::path::is_separator)
    {
        return Ok(PathBuf::from(
            env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .context("No home directory")?,
        )
        .join(sub.trim_start_matches(std::path::is_separator)));
    }
    Ok(path.into())
}

fn excerpt(mut s: Source, lines: &str) -> Result<Source> {
    if !lines.trim().is_empty() {
        let (first, last) = lines
            .trim()
            .split_once('-')
            .context("Expected first-last, for example 3-12")?;
        let (first, last) = (first.parse::<usize>()?, last.parse::<usize>()?);
        ensure!(
            first > 0 && last >= first && last <= s.text.lines().count(),
            "Lines outside the source"
        );
        s.text = s
            .text
            .split_inclusive('\n')
            .skip(first - 1)
            .take(last - first + 1)
            .collect();
        s.label += &format!(" L{first}-{last}");
    }
    Ok(s)
}
pub(super) fn file(home: &Path, git: bool) -> Result<Option<Source>> {
    let range = ("Lines   ·   optional, e.g. 10-40", String::new());
    let (source, lines) = if git {
        let Some(v) = form(
            "Committed file",
            "Share one file at a commit. Working tree changes stay local.",
            &[
                ("Repository", env::current_dir()?.display().to_string()),
                ("Revision", "HEAD".into()),
                ("Path from repository root", "README.md".into()),
                range,
            ],
        )?
        else {
            return Ok(None);
        };
        let (sha, text) = gladsheim_core::git_text(&local(&v[0])?, &v[1], &v[2])?;
        (
            Source {
                label: format!("{} @ {sha}", v[2]),
                text,
            },
            v[3].clone(),
        )
    } else {
        let Some(v) = form(
            "File or vault note",
            "Use vault:Folder/Note.md, a relative file, ~/ or an absolute path.",
            &[("File", String::new()), range],
        )?
        else {
            return Ok(None);
        };
        if let Some(note) = v[0].strip_prefix("vault:") {
            let text = presets::Config::load(home)?
                .knowledge
                .read(Path::new(note))?;
            return Ok(Some(excerpt(
                Source {
                    label: note.into(),
                    text,
                },
                &v[1],
            )?));
        }
        let path = local(&v[0])?;
        let md = path.symlink_metadata().context("Cannot open this file")?;
        ensure!(
            md.is_file() && md.len() <= 2_097_152,
            "Choose a regular file up to 2 MiB"
        );
        let bytes = fs::read(&path).context("Cannot read the file")?;
        ensure!(!bytes.contains(&0), "Choose a text file");
        let text = String::from_utf8_lossy(&bytes).into_owned();
        (
            Source {
                label: path
                    .file_name()
                    .context("Missing file name")?
                    .to_string_lossy()
                    .into_owned(),
                text,
            },
            v[1].clone(),
        )
    };
    Ok(Some(excerpt(source, &lines)?))
}
/// Import only the published paragraph chosen by the owner. Never copy
/// the source room title, other answers, historical roles or sessions.
pub(super) fn selected_reply(home: &Path) -> Result<Option<Source>> {
    let Some(id) = browse::choose(home, None, env::var_os("NO_COLOR").is_none())? else {
        return Ok(None);
    };
    let view = call(home, Action::Show { id })?;
    paragraph(&view)
}
pub(super) fn paragraph(view: &Value) -> Result<Option<Source>> {
    let mut choices = vec![];
    for (i, j) in view["jobs"]
        .as_array()
        .context("missing turns")?
        .iter()
        .enumerate()
    {
        if j["room_reply"] != true
            && j["repeat"] != true
            && j["discussion"].is_null()
            && (i >= view["participants"].as_array().map_or(2, Vec::len)
                || view["jobs"][0]["discussion"].is_object())
        {
            continue;
        }
        if let Some(text) = j["answer"].as_str() {
            for (p, part) in gladsheim_core::paragraphs(text).into_iter().enumerate() {
                choices.push((
                    format!(
                        "Answer {} · {} · paragraph {}  {}",
                        i + 1,
                        reading::author(view, j),
                        p + 1,
                        browse::short(part, 38)
                    ),
                    part.to_string(),
                ));
            }
        }
    }
    let Some(i) = setup::choose("Share one paragraph only", choices.clone())? else {
        return Ok(None);
    };
    Ok(Some(Source {
        label: "Selected paragraph".into(),
        text: choices.swap_remove(i).1,
    }))
}
pub(super) fn thread(home: &Path) -> Result<Option<Source>> {
    let Some(id) = browse::choose(home, None, env::var_os("NO_COLOR").is_none())? else {
        return Ok(None);
    };
    let view = call(home, Action::Show { id })?;
    Ok(Some(transcript(&view)?))
}
pub(super) fn transcript(view: &Value) -> Result<Source> {
    let mut text = gladsheim_core::channel::transcript(view)?;
    if let Some(d) = view["decision"].as_str() {
        text += &format!("Decision\n{d}\n");
    }
    Ok(Source {
        label: format!(
            "Thread · {}",
            browse::short(
                &gladsheim_core::secrets::Scan::default()
                    .redact("question", field(&view["question"])),
                40
            )
        ),
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn home_accepts_the_separators_of_the_system() {
        let home = local("~/").unwrap();
        assert!(home.is_absolute());
        assert_eq!(local("~/a").unwrap(), home.join("a"));
        if cfg!(windows) {
            assert_eq!(local(r"~\a").unwrap(), home.join("a"));
        }
        assert_eq!(local("~a").unwrap(), PathBuf::from("~a"));
    }

    #[test]
    fn published_only() -> Result<()> {
        let mut v = json!({"phase":"blind","question":"hello","jobs":[
            {"seat":"a","question":"hello","answer":"one"},{"seat":"b","answer":"two"},
            {"seat":"b","question":"PRIVATE","answer":"PRIVATE"},
            {"seat":"b","room_reply":false,"question":"PRIVATE","answer":"PRIVATE"},
            {"seat":"a","room_reply":true,"question":"what changed?","answer":"new idea"},
            {"seat":"b","discussion":{"first":true},"question":"why","answer":"three"},
            {"seat":"a","room_reply":true,"point":{"material":"argument"},"answer":"PRIVATE"},
            {"seat":"a","room_reply":true,"point":{"material":"original"},"answer":"PRIVATE"},
            {"seat":"check1","room_reply":true,"voice":{"kind":"check"},"answer":"PRIVATE"},
            {"seat":"a","room_reply":true,"reassessment":true,"answer":"PRIVATE"},
            {"seat":"a","room_reply":true,"point":{"number":4},"answer":"ordinary check"}]});
        assert!(transcript(&v).is_err());
        v["phase"] = json!("open");
        let t = transcript(&v)?;
        assert!(t.text.contains("ordinary check"));
        assert!(t.text.contains("three") && !t.text.contains("PRIVATE"));
        assert!(t.text.contains("You to A\nwhat changed?") && t.text.contains("new idea"));
        assert_eq!(excerpt(t, "2-2")?.text, "hello\n");
        Ok(())
    }
}

pub(super) fn decision(home: &Path) -> Result<Option<Source>> {
    let Some(id) = browse::choose(home, None, env::var_os("NO_COLOR").is_none())? else {
        return Ok(None);
    };
    let view = call(home, Action::Show { id })?;
    Ok(Some(record(&view)?))
}
fn record(view: &Value) -> Result<Source> {
    ensure!(view["phase"] == "decided", "Select a decided thread");
    let mut text = format!(
        "Historical decision at {}\n{}\n\nEvidence\n{}",
        field(&view["revision"]),
        field(&view["decision"]),
        field(&view["evidence"])
    );
    for k in ["scope", "objection", "acceptance"] {
        if let Some(value) = view["record"][k].as_str() {
            text += &format!("\n{k}\n{value}")
        }
    }
    Ok(Source {
        label: format!("Decision {}", field(&view["id"])),
        text,
    })
}
#[test]
fn no_incidental_history() {
    let mut v = json!({"phase":"open","id":"one","question":"private","decision":"test","revision":"123","evidence":"file","record":{"owner":"private","scope":"local"},"jobs":[{"answer":"private"}]});
    assert!(record(&v).is_err());
    v["phase"] = json!("decided");
    let source = record(&v).unwrap();
    assert!(source.text.contains("local") && !source.text.contains("private"));
}

/// Only the chosen text and a coarse origin label enter room settings.
pub(super) fn session(audience: &str) -> Result<Option<Source>> {
    let Some(choice) = setup::choose(
        "Private session   ·   choose a source",
        vec![
            (
                "Atuin".into(),
                "Enter an explicit session ID. No history search.".into(),
            ),
            (
                "Claude Code".into(),
                "Choose a local JSONL file and one record.".into(),
            ),
            (
                "Codex".into(),
                "Choose a local JSONL file and one record.".into(),
            ),
        ],
    )?
    else {
        return Ok(None);
    };
    let provider = ["atuin", "claude", "codex"][choice];
    let mut fields = vec![
        (
            if choice == 0 {
                "Session UUID"
            } else {
                "Local JSONL file"
            },
            String::new(),
        ),
        (
            if choice == 0 {
                "Message number"
            } else {
                "Record number"
            },
            "1".into(),
        ),
        ("Text block", "1".into()),
        ("Lines from this block   ·   first-last", "1-1".into()),
        (
            "Omit original lines   ·   optional, e.g. 3,6-8",
            String::new(),
        ),
    ];
    let mut hint = "The selection stays local until you send your draft.".to_owned();
    loop {
        let Some(v) = form("Select a passage", &hint, &fields)? else {
            return Ok(None);
        };
        for ((_, old), value) in fields.iter_mut().zip(&v) {
            *old = value.clone();
        }
        let extract = || -> Result<_> {
            let path = if choice == 0 {
                v[0].clone()
            } else {
                local(&v[0])?
                    .to_str()
                    .context("invalid filename")?
                    .to_owned()
            };
            crate::import::read(
                provider,
                path,
                v[1].parse()?,
                v[2].parse()?,
                v[3].clone(),
                v[4].clone(),
            )
        };
        let (text, origin) = match extract() {
            Ok(v) => v,
            Err(e) => {
                hint = format!("Check the selection. {e}");
                continue;
            }
        };
        let source = Source {
            label: format!("Prior context · {origin}"),
            text,
        };
        if setup::passage(audience, &source)? {
            return Ok(Some(source));
        }
        hint = "Adjust the lines or omit a passage. Esc cancels the import.".into();
    }
}
