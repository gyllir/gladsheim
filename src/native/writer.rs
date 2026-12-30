//! What the writer of an assignment may do: a shell inside Claude's own sandbox and,
//! if the owner asked for it, Gjallarhorn's rules before every command and edit.
use super::*;

/// Older versions of Claude Code ignore parts of these settings.
const CLAUDE: (u32, u32, u32) = (2, 1, 345);

pub(super) const RULES: &str = "Bash runs in a sandbox without network. The home directory is hidden and \
    .git is read-only. Change files only inside the checkout.";

/// Why the writer gets no shell on this host, or None if it gets one.
pub(crate) fn missing() -> Option<String> {
    // ponytail: Linux only. Claude's sandbox also runs on macOS, but the hidden folders
    // below are only checked here.
    if !cfg!(target_os = "linux") {
        return Some("needs an engine on Linux".into());
    }
    if let Some(tool) = ["bwrap", "socat"]
        .into_iter()
        .find(|t| !settings::installed(t))
    {
        return Some(format!("install {tool} on the engine host"));
    }
    // Settings of an administrator outrank ours and could switch the sandbox off.
    if Path::new("/etc/claude-code").exists() {
        return Some("managed settings in /etc/claude-code may change the sandbox".into());
    }
    let version = sandbox::output("claude", &["--version".as_ref()], Duration::from_secs(10))
        .ok()
        .and_then(|text| version(&text));
    (version.is_none_or(|v| v < CLAUDE)).then(|| {
        format!(
            "update Claude Code to {}.{}.{}",
            CLAUDE.0, CLAUDE.1, CLAUDE.2
        )
    })
}

fn version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.split_whitespace().next()?.split('.');
    let mut next = || parts.next()?.parse().ok();
    Some((next()?, next()?, next()?))
}

/// Every top folder but the system's, so another disk or a second home stays out too.
fn hidden() -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir("/")? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let system = matches!(
            &*name,
            "usr"
                | "bin"
                | "sbin"
                | "lib"
                | "lib32"
                | "lib64"
                | "libx32"
                | "etc"
                | "nix"
                | "opt"
                | "dev"
                | "proc"
                | "sys"
                | "run"
        );
        if !system && entry.path().is_dir() {
            paths.push(entry.path());
        }
    }
    paths.extend(
        ["/run/user", "/run/media", "/run/secrets"]
            .map(PathBuf::from)
            .into_iter()
            .filter(|p| p.is_dir()),
    );
    paths.extend(env::home_dir());
    Ok(paths)
}

/// Settings for Claude: with `scratch` it gets a shell and may write there as well.
pub(super) fn claude(
    checkout: &Path,
    scratch: Option<&Path>,
    gjallarhorn: Option<&str>,
) -> Result<Value> {
    let mut out = match gjallarhorn {
        Some(config) => hooks("claude", config)?,
        None => json!({}),
    };
    if let Some(scratch) = scratch {
        let (checkout, scratch) = (checkout.canonicalize()?, scratch.canonicalize()?);
        // json! would panic on a path that is not UTF-8. Such a path only holds the assignment.
        let hidden = serde_json::to_value(hidden()?)?;
        let allowed = serde_json::to_value([&checkout, &scratch])?;
        out["sandbox"] = json!({
            "enabled":true,
            // Without a sandbox there is no command at all, not a free one.
            "failIfUnavailable":true,
            "allowUnsandboxedCommands":false,
            "autoAllowBashIfSandboxed":true,
            "filesystem":{
                "denyRead":hidden,
                "allowRead":allowed,
                "allowWrite":[scratch],
                "denyWrite":[checkout.join(".git")]},
            "network":{"allowedDomains":[],"strictAllowlist":true}});
    }
    Ok(out)
}

/// Gjallarhorn prints the settings for a client and checks its configuration and rules
/// first. If it fails, the assignment ends before its prompt.
pub(crate) fn hooks(provider: &str, config: &str) -> Result<Value> {
    let read = || -> Result<Value> {
        let mut cmd = Command::new("gjallarhorn");
        if provider == "claude" {
            cmd.args(["claude-settings", "--profile", "standard"]);
        } else {
            cmd.args(["host-settings", "--host", provider]);
        }
        let mut child = Process::read_process(cmd.args(["--config", config]), true)?;
        let deadline = Instant::now() + Duration::from_secs(15);
        let out = child
            .lines
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))??;
        child.finish_document(deadline)?;
        let hooks = &out["hooks"];
        ensure!(
            hooks["PreToolUse"].as_array().is_some_and(|h| {
                !h.is_empty()
                    && h.iter()
                        .all(|h| h["hooks"][0]["command"].as_str().is_some())
            }),
            "no hook"
        );
        Ok(json!({"hooks":hooks}))
    };
    read().context(
        // The message can reach a channel, so it leaves the path out.
        "Gjallarhorn is not ready. Check its configuration and rules on the engine host with gjallarhorn validate"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_new_client_gets_a_shell() {
        assert!(version("2.1.355 (Claude Code)").unwrap() >= CLAUDE);
        assert!(version("2.1.99").unwrap() < CLAUDE);
        for unknown in ["", "claude", "2.1", "2.1.x"] {
            assert_eq!(version(unknown), None);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_shell_sees_the_checkout_and_never_the_home() -> Result<()> {
        let (checkout, scratch) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let out = claude(checkout.path(), Some(scratch.path()), None)?;
        let sandbox = &out["sandbox"];
        for key in ["enabled", "failIfUnavailable"] {
            assert_eq!(sandbox[key], true);
        }
        assert_eq!(sandbox["allowUnsandboxedCommands"], false);
        let files = &sandbox["filesystem"];
        let denied = files["denyRead"].as_array().unwrap();
        assert!(denied.contains(&json!("/tmp")) && denied.contains(&json!("/var")));
        assert!(denied.contains(&json!(env::home_dir().unwrap())));
        assert!(!denied.contains(&json!("/usr")));
        assert_eq!(
            files["denyWrite"],
            json!([checkout.path().canonicalize()?.join(".git")])
        );
        assert!(claude(checkout.path(), None, None)?["sandbox"].is_null());
        Ok(())
    }

    /// Starts the client fixture: what reaches Claude decides, not the settings alone.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_writer_gets_a_shell_only_inside_the_sandbox() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        // Set the client path in a separate test process. Other tests share PATH.
        let Some(root) = env::var_os("GLADSHEIM_WRITER_ROOT").map(PathBuf::from) else {
            let tmp = tempfile::tempdir()?;
            let root = tmp.path();
            for name in ["claude", "bwrap", "socat", "gjallarhorn"] {
                let file = root.join(name);
                if name == "claude" {
                    fs::copy("tests/fixtures/harness.py", &file)?;
                } else {
                    fs::write(
                        &file,
                        "#!/bin/sh\necho '{\"hooks\":{\"PreToolUse\":[{\"hooks\":[{\"command\":\"check\"}]}]}}'\n",
                    )?;
                }
                fs::set_permissions(file, fs::Permissions::from_mode(0o700))?;
            }
            let path = env::join_paths(
                std::iter::once(root.to_owned())
                    .chain(env::split_paths(&env::var_os("PATH").unwrap())),
            )?;
            let status = Command::new(env::current_exe()?)
                .args([
                    "--exact",
                    "native::writer::tests::a_writer_gets_a_shell_only_inside_the_sandbox",
                    "--nocapture",
                ])
                .env("PATH", path)
                .env("GLADSHEIM_WRITER_ROOT", root)
                .env("CALL_LOG", root.join("calls"))
                .env("FIXTURE_SECRET", "private")
                .status()?;
            assert!(status.success());
            return Ok(());
        };
        let checkout = root.join("checkout");
        fs::create_dir_all(checkout.join(".git"))?;
        let db = open(&root.join("state.sqlite3"))?;
        db.execute("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','test','x',1,unixepoch()+60)",[])?;
        db.execute("INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES('t','r','running','{}','')",[])?;
        for (i, (version, rules)) in [
            ("2.1.355 (Claude Code)", true),
            ("2.1.355", false),
            ("2.1.99", true),
        ]
        .into_iter()
        .enumerate()
        {
            fs::write(root.join("claude-version"), version)?;
            let job = format!("impl-{}", uuid::Uuid::new_v4());
            db.execute("INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome) VALUES(?,'t',?,'writer','test','','x',unixepoch()+60,'running')",params![job,i])?;
            let prompt = "Gladsheim assignment · writer\nprivate-home-test".into();
            assignment(
                &root,
                &job,
                &checkout,
                "claude:fixture:low",
                prompt,
                true,
                rules.then_some("/rules.toml"),
            )?;
            let seen: Value = serde_json::from_slice(&fs::read(root.join("claude-writer"))?)?;
            let shell = i < 2 && !Path::new("/etc/claude-code").exists();
            assert_eq!(seen["shell"], shell);
            assert_eq!(seen["secret"], !shell);
            assert_eq!(seen["settings"]["sandbox"]["enabled"] == true, shell);
            assert_eq!(seen["settings"]["hooks"]["PreToolUse"].is_array(), rules);
        }
        fs::write(
            root.join("gjallarhorn"),
            "#!/bin/sh\necho '{\"hooks\":{\"PreToolUse\":[{}]}}'\n",
        )?;
        assert!(
            hooks("claude", "/rules.toml").is_err(),
            "an entry without a command"
        );
        Ok(())
    }
}
