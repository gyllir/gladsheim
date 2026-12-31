//! Owner-only local configuration. Never load a client's credentials here.
use super::*;

pub fn installed(name: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|p| {
            if !p.is_absolute() {
                return false;
            }
            let Ok(meta) = p
                .join(format!("{name}{}", env::consts::EXE_SUFFIX))
                .metadata()
            else {
                return false;
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.permissions().mode() & 0o111 == 0 {
                    return false;
                }
            }
            meta.is_file()
        })
    })
}

pub fn setup(home: &Path) -> Result<()> {
    let dest = home.join("config.toml");
    ensure!(
        !dest.try_exists()?,
        "config.toml exists. Edit your settings instead"
    );
    let mut choices = Vec::new();
    for provider in ["claude", "codex"] {
        if !installed(provider) {
            println!("{provider} · not found");
            continue;
        }
        match native::models(provider) {
            Ok(models) => {
                println!("{provider} · signed in");
                for model in models {
                    let Some(name) = model["model"].as_str() else {
                        continue;
                    };
                    let efforts = model["efforts"].as_array().context("missing effort list")?;
                    let allowed = if efforts.is_empty() {
                        vec!["medium"]
                    } else {
                        efforts.iter().filter_map(Value::as_str).collect()
                    };
                    for effort in allowed {
                        if native::validate_profile(provider, name, effort).is_ok() {
                            choices.push(format!("{provider}:{name}:{effort}"));
                            println!(
                                "  {}   {}{}",
                                choices.len(),
                                choices.last().unwrap(),
                                if efforts.is_empty() {
                                    " (effort unconfirmed)"
                                } else {
                                    ""
                                }
                            );
                        }
                    }
                }
            }
            Err(_) => {
                println!(
                    "{provider} · sign-in or model list unavailable. {}",
                    clients::login(provider)
                )
            }
        }
    }
    if choices.is_empty() {
        println!("No profiles available. Use gladsheim room in manual mode.");
        return Ok(());
    }
    println!(
        "Choose seat numbers in order, e.g. 1 3. Repeat a number for the same model. Empty cancels."
    );
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let mut text = String::from("[profiles]\n");
    if line.trim().is_empty() {
        return Ok(());
    }
    for (index, n) in line.split_whitespace().enumerate() {
        let seat = gladsheim_core::participants::SEATS
            .get(index)
            .context("choose up to eight seats")?;
        let spec = choices
            .get(
                n.parse::<usize>()?
                    .checked_sub(1)
                    .context("number from list required")?,
            )
            .context("unknown profile")?;
        text += &format!("{seat} = \"{spec}\"\n");
    }
    let mut tmp = tempfile::NamedTempFile::new_in(home)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dest)?;
    println!(
        "Saved profiles. Start gladsheim room --enable-native to use them. Press o to ask one participant. F7 in the message checks both logins."
    );
    Ok(())
}

pub fn project_path(home: &Path) -> Result<PathBuf> {
    project_for(home, &env::current_dir()?)
}
pub use gladsheim_core::defaults::project_path as project_for;

pub fn reset(home: &Path) -> Result<()> {
    match reset_at(home, &project_path(home)?, None)? {
        Some(archive) => println!(
            "Home defaults restored for new conversations. Previous project settings saved at {}",
            archive.display()
        ),
        None => println!("Already using home settings."),
    }
    Ok(())
}

/// Move a project's own settings aside. Returns the backup, or None if there were none.
/// With `expect`, the moved file must still be the previewed one; else it goes back.
pub fn reset_at(home: &Path, path: &Path, expect: Option<&str>) -> Result<Option<PathBuf>> {
    if read_settings(path)?.is_none() {
        ensure!(
            expect.is_none(),
            "Project settings changed since the preview"
        );
        return Ok(None);
    }
    let archive = home.join(format!("project-backup-{}.toml", uuid::Uuid::new_v4()));
    fs::rename(path, &archive)?;
    let seen = || -> Option<String> {
        use sha2::Digest;
        Some(format!(
            "{:x}",
            sha2::Sha256::digest(read_settings(&archive).ok()??)
        ))
    };
    if expect.is_some_and(|want| seen().as_deref() != Some(want)) {
        restore(&archive, path)?;
    }
    Ok(Some(archive))
}

/// SHA-256 of a settings file, None if there is none.
pub fn digest(path: &Path) -> Result<Option<String>> {
    use sha2::Digest;
    Ok(read_settings(path)?.map(|b| format!("{:x}", sha2::Sha256::digest(b))))
}

/// Put a moved file back only where nothing newer was saved meanwhile (N22).
/// Without hard links (some file systems) an atomic no-replace rename does it (R17).
pub fn put_back(archive: &Path, path: &Path) -> Result<()> {
    let linked = fs::hard_link(archive, path);
    match linked {
        Ok(()) => {
            let _ = fs::remove_file(archive);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => anyhow::bail!(
            "a newer file was saved meanwhile. The moved version is kept at {}",
            archive.display()
        ),
        #[cfg(unix)]
        Err(_) => rustix::fs::renameat_with(
            rustix::fs::CWD,
            archive,
            rustix::fs::CWD,
            path,
            rustix::fs::RenameFlags::NOREPLACE,
        )
        .with_context(|| format!("the moved version is kept at {}", archive.display())),
        #[cfg(not(unix))]
        Err(e) => {
            Err(e).with_context(|| format!("the moved version is kept at {}", archive.display()))
        }
    }
}

fn restore(archive: &Path, path: &Path) -> Result<()> {
    match put_back(archive, path) {
        Ok(()) => anyhow::bail!("Project settings changed since the preview. Nothing reset"),
        Err(e) => anyhow::bail!("Project settings changed since the preview. Nothing reset; {e:#}"),
    }
}

// The old pair stays in room.json to authenticate existing bridge state.
// Only new threads follow shared settings after explicit adoption.
pub fn adopt(home: &Path, path: &Path) -> Result<()> {
    let old = read_settings(path)?.context("missing room.json")?;
    let mut room: Value = serde_json::from_slice(&old)?;
    let pair = room["profiles"]
        .as_array()
        .context("missing legacy profiles")?;
    ensure!(pair.len() == 2, "expected two legacy profiles");
    let mut text = String::from("[limits]\nturns = 12\nhours = 24\n\n[profiles]\n");
    for (seat, p) in ["a", "b"].into_iter().zip(pair) {
        parse_profile(p.as_str().context("invalid profile")?)?;
        text += &format!("{seat} = {p}\n");
    }
    let previous = presets::Config::parse(&text)?.choices();
    let dest = home.join("config.toml");
    if read_settings(&dest)?.is_none() {
        let mut tmp = tempfile::NamedTempFile::new_in(home)?;
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&dest)?;
    }
    let current = presets::Config::load_for(home, None)?.choices();
    ensure!(
        current.limits.turns == 12
            && current.limits.hours == 24
            && ["a", "b"]
                .iter()
                .all(|k| current.profiles.get(*k) == previous.profiles.get(*k)),
        "Home defaults differ. Existing room unchanged. Compare gladsheim defaults --global before opting in."
    );
    room["shared_defaults"] = json!(true);
    let mut tmp = tempfile::NamedTempFile::new_in(
        path.canonicalize()?.parent().context("missing directory")?,
    )?;
    serde_json::to_writer_pretty(tmp.as_file_mut(), &room)?;
    tmp.as_file().sync_all()?;
    ensure!(
        read_settings(path)? == Some(old),
        "room changed during migration"
    );
    tmp.persist(path)?;
    println!(
        "Preserved both profiles and the 12-turn, 24-hour limit. Restart the bridge once. Project overrides apply to new project reviews."
    );
    Ok(())
}

/// The home settings without what only the home may set. Comments and formatting
/// stay, including multiline strings.
fn project_seed(mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    use std::collections::BTreeMap;
    use toml::{Spanned, Value};
    #[derive(serde::Deserialize)]
    struct Seed {
        sources: Option<Spanned<Value>>,
        vm: Option<Spanned<Value>>,
        #[serde(default)]
        templates: Vec<BTreeMap<String, Spanned<Value>>>,
    }
    // The span of a table is only its header.
    #[derive(serde::Deserialize)]
    struct Entries {
        #[serde(default)]
        vm: BTreeMap<String, Spanned<Value>>,
    }
    let text = std::str::from_utf8(&bytes)?;
    let seed: Seed = toml::from_str(text)?;
    let entries: Entries = toml::from_str(text)?;
    let mut spans: Vec<_> = seed
        .templates
        .iter()
        .filter_map(|t| t.get("criteria"))
        .chain(&seed.sources)
        .chain(&seed.vm)
        .chain(entries.vm.values())
        .map(|value| {
            let span = value.span();
            let start = text[..span.start].rfind('\n').map_or(0, |i| i + 1);
            start..span.end
        })
        .collect();
    // An entry can be inside another span. The outer one is enough.
    spans.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
    spans.dedup_by(|next, kept| next.start < kept.end);
    for span in spans.into_iter().rev() {
        bytes.drain(span);
    }
    Ok(bytes)
}

pub fn edit(home: &Path, project: bool) -> Result<()> {
    let path = if project {
        project_path(home).context("open a Git project first")?
    } else {
        home.join("config.toml")
    };
    let original = read_settings(&path)?;
    let seed = if project && original.is_none() {
        read_settings(&home.join("config.toml"))?
            .map(project_seed)
            .transpose()?
    } else {
        None
    };
    let template = include_str!("../examples/config.toml")
        .lines()
        .map(|l| format!("# {l}\n"))
        .collect::<String>();
    let mut tmp = tempfile::Builder::new()
        .prefix("settings-")
        .suffix(".toml")
        .tempfile_in(home)?;
    let draft = original
        .as_ref()
        .or(seed.as_ref())
        .map_or(template.as_bytes(), |b| b.as_slice());
    tmp.write_all(draft)?;
    tmp.flush()?;
    let editor = env::var_os("VISUAL")
        .or_else(|| env::var_os("EDITOR"))
        .unwrap_or_else(|| {
            if cfg!(windows) {
                "notepad.exe".into()
            } else {
                "vi".into()
            }
        });
    let status = std::process::Command::new(editor)
        .arg(tmp.path())
        .status()
        .context("set VISUAL to the editor executable")?;
    ensure!(status.success(), "editor cancelled");
    ensure!(tmp.path().try_exists()?, "editor removed the draft");
    let check = || -> Result<Option<Vec<u8>>> {
        let edited = read_settings(tmp.path())?.context("editor removed the draft")?;
        if edited == draft {
            return Ok(None);
        }
        presets::Config::parse_for(std::str::from_utf8(&edited)?, project)?;
        Ok(Some(edited))
    };
    let checked = check()
        .context("invalid edits, original retained")
        .and_then(|edited| {
            ensure!(
                edited.is_none() || read_settings(&path)? == original,
                "configuration changed during edit"
            );
            Ok(edited)
        });
    let edited = match checked {
        Ok(Some(edited)) => edited,
        Ok(None) => return Ok(()),
        Err(error) => {
            // Fixing a typo must not mean writing everything again.
            let (_, kept) = tmp.keep()?;
            return Err(error.context(format!("Not saved. Your edits are in {}", kept.display())));
        }
    };
    // Editors can replace the temporary inode. Publish a fresh private file.
    let mut saved = tempfile::NamedTempFile::new_in(home)?;
    saved.write_all(&edited)?;
    saved.as_file().sync_all()?;
    saved.persist(path)?;
    println!("Saved settings. Reopen the composer to use them.");
    Ok(())
}
pub fn read_settings(path: &Path) -> Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.is_file() && meta.len() <= 131072,
                "expected a regular file up to 128 KiB"
            );
            Ok(Some(fs::read(path)?))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn doctor(home: &Path, paths: bool) -> Result<Value> {
    ensure!(
        env::var_os("GLADSHEIM_JOB").is_none(),
        "requires owner context"
    );
    let exists = home.try_exists()?;
    let safe = if exists {
        let md = home.symlink_metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            md.is_dir() && md.mode() & 0o077 == 0 && md.uid() == rustix::process::geteuid().as_raw()
        }
        #[cfg(windows)]
        {
            md.is_dir()
        }
    } else {
        false
    };
    let status = if !exists {
        "not initialized"
    } else if !safe {
        "unsafe home"
    } else {
        "available"
    };
    let version = if safe && home.join("state.sqlite3").is_file() {
        let mut bytes = [0u8; 64];
        fs::File::open(home.join("state.sqlite3"))?
            .read_exact(&mut bytes)
            .ok()
            .filter(|_| bytes.starts_with(b"SQLite format 3\0"))
            .map(|_| u32::from_be_bytes(bytes[60..64].try_into().unwrap()))
    } else {
        None
    };
    let config = if safe {
        Some(presets::Config::load(home).is_ok())
    } else {
        None
    };
    let work = env::var_os("GLADSHEIM_WORK")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    let volume = gladsheim_core::capacity::probe(&work, 0);
    let mut report = json!({"home":status,"config_valid":config,"engine_reachable":safe&&name(home).is_ok_and(probe),"database_header_version":version,"work_directory":work.is_absolute()&&volume.is_ok(),"available_bytes":volume.ok(),"git":installed("git"),"claude":installed("claude"),"codex":installed("codex"),"auth":"not checked"});
    report["codex_isolation"] = json!(if report["codex"] != true {
        "Codex not installed. Sandbox not checked."
    } else if native::codex::doctor().is_ok() {
        "Private CODEX_HOME. Sandbox check passed."
    } else {
        "Sandbox check failed. Update Codex before starting a turn."
    });
    if config == Some(false) && project_path(home).is_ok_and(|p| p.exists()) {
        report["invalid_settings"] = json!("project");
    }
    if paths {
        report["paths"] = json!({"home":home,"config":home.join("config.toml"),"database":home.join("state.sqlite3"),"work":work,
            "sources":presets::Config::sources_dir(home).ok()});
    }
    Ok(report)
}

pub fn show_doctor(report: &Value) {
    println!("Gladsheim · local checks");
    let status = report["home"].as_str().unwrap_or_default();
    let engine = if report["engine_reachable"] == true {
        "reachable"
    } else {
        "not reachable"
    };
    println!("Home     {status}   ·   Engine {engine}");
    if let Some(version) = report["database_header_version"].as_u64() {
        println!("Database header version {version}");
    }
    if status == "unsafe home" {
        println!("Check home ownership and access permissions before starting.");
    } else if report["invalid_settings"] == "project" {
        println!("Invalid project settings. Run gladsheim configure --project before starting.");
    } else if report["config_valid"] == false {
        println!("Invalid config.toml. Check the settings before starting.");
    } else if status == "not initialized" {
        println!(
            "First run creates your home. Use room for manual answers or room --enable-native for local clients."
        );
    } else {
        println!("Configuration OK. Open room to start or reconnect.");
    }
    if report["work_directory"] == true {
        println!(
            "Work     writable · {} MiB available here. Each checkout is checked separately.",
            report["available_bytes"].as_u64().unwrap_or_default() / 1_048_576
        );
    } else {
        println!(
            "Work     check free space and write access. Set GLADSHEIM_WORK to an existing absolute directory."
        );
    }
    for name in ["git", "claude", "codex"] {
        let detail = if let Some(next) = report["clients"][name]["next"].as_str() {
            next
        } else if report[name] == true {
            "found"
        } else if name == "git" {
            "missing · install Git before opening a conversation"
        } else {
            "missing · optional for manual rooms"
        };
        println!("{name:8} {detail}");
    }
    println!(
        "Codex    {}",
        report["codex_isolation"].as_str().unwrap_or_default()
    );
    if let Some(shell) = report["claude_shell"].as_str() {
        println!("Shell    {shell}");
    }
    if !report["clients"].is_object() {
        println!("Sign-in not checked. Use doctor --clients to check both logins and model lists.");
    }
    if let Some(paths) = report["paths"].as_object() {
        println!("Private paths for this account · keep these out of shared diagnostics");
        for name in ["home", "config", "database", "work"] {
            println!("{name:8} {}", paths[name]);
        }
        println!(
            "The work path is the default for new checkouts. Stop the engine before using backup."
        );
    } else {
        println!("Use doctor --paths to locate settings, history and the default work directory.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_reset_never_replaces_a_newer_file() {
        let t = tempfile::tempdir().unwrap();
        let (archive, path) = (t.path().join("archive"), t.path().join("project.toml"));
        fs::write(&archive, "B").unwrap();
        fs::write(&path, "C").unwrap();
        let e = restore(&archive, &path).unwrap_err().to_string();
        assert!(e.contains("kept at"), "{e}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "C");
        assert_eq!(fs::read_to_string(&archive).unwrap(), "B");
        fs::remove_file(&path).unwrap();
        assert!(restore(&archive, &path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "B");
        assert!(!archive.exists());
    }
}
