//! Only a seat or an assignment step can reuse its own Codex sessions.
use super::*;
use uuid::Uuid;

pub(crate) const LOGIN: &str = "Codex needs a ChatGPT login in auth.json. Set cli_auth_credentials_store = \"file\" in the owner's Codex config and run codex login again. Keyring and API key logins cannot start a turn.";
pub(super) const DISABLE: [&str; 6] = [
    "--disable",
    "apps",
    "--disable",
    "plugins",
    "--disable",
    "hooks",
];

fn owner() -> Result<PathBuf> {
    env::var_os("CODEX_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|h| h.join(".codex")))
        .context(LOGIN)
}

// Read only the expiry claim. Codex handles authentication.
fn expiry(token: &str) -> Option<i64> {
    let payload = token.split('.').nth(1)?;
    let mut bytes = Vec::new();
    let (mut value, mut bits) = (0u16, 0);
    for b in payload.trim_end_matches('=').bytes() {
        let digit = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        value = (value << 6) | u16::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((value >> bits) as u8);
        }
    }
    serde_json::from_slice::<Value>(&bytes).ok()?["exp"].as_i64()
}

pub(crate) fn login() -> Result<(Value, i64)> {
    let file = owner()?.join("auth.json");
    let mut auth: Value = fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .context(LOGIN)?;
    ensure!(
        (auth["auth_mode"].is_null() || auth["auth_mode"] == "chatgpt")
            && auth["OPENAI_API_KEY"].is_null(),
        LOGIN
    );
    let tokens = auth.get_mut("tokens").context(LOGIN)?;
    let exp = tokens["access_token"]
        .as_str()
        .and_then(expiry)
        .context(LOGIN)?;
    tokens
        .as_object_mut()
        .context(LOGIN)?
        .retain(|k, _| matches!(k.as_str(), "access_token" | "id_token" | "account_id"));
    tokens["refresh_token"] = json!("");
    Ok((json!({"auth_mode":"chatgpt","tokens":tokens}), exp))
}

fn turn_login(db: &Connection, job: &str, deadline: i64) -> Result<Value> {
    // A room may stay open longer than any login lasts. The copy cannot renew itself,
    // so it has to cover this turn. ponytail: six hours, longer turns need a relay.
    let deadline = db.query_row("SELECT min(?,unixepoch()+21600)", [deadline], |r| r.get(0))?;
    // Two seats can outlive the same token. Only one should rotate it.
    static REFRESH: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut current = login()?;
    if current.1 <= deadline {
        let _guard = REFRESH.lock().map_err(|_| anyhow::anyhow!(LOGIN))?;
        current = login()?;
        if current.1 <= deadline {
            let tmp = tempfile::tempdir()?;
            let mut p = Process::spawn(owner_command("codex", tmp.path()).arg("app-server"))?;
            p.until = Instant::now() + Duration::from_secs(30);
            account(&mut p, db, job, true)?;
            current = login()?;
            ensure!(
                current.1 > deadline,
                "Codex login expires during this turn. Run codex login again."
            );
        }
    }
    let now: String = db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')", [], |r| {
        r.get(0)
    })?;
    current.0["last_refresh"] = json!(now);
    Ok(current.0)
}

fn hello(p: &mut Process, db: &Connection, job: &str, refresh: bool) -> Result<()> {
    p.rpc(
        db,
        job,
        1,
        "initialize",
        json!({"clientInfo":{"name":"gladsheim","version":"0.1.0"},"capabilities":{"experimentalApi":!refresh}}),
    )?;
    p.write(json!({"method":"initialized","params":{}}))
}

fn account(p: &mut Process, db: &Connection, job: &str, refresh: bool) -> Result<()> {
    // A refresh holds the login lock for the whole handshake.
    p.renew_idle = !refresh;
    hello(p, db, job, refresh)?;
    let acct = p.rpc(db, job, 2, "account/read", json!({"refreshToken":refresh}))?;
    if acct["account"]["type"] != "chatgpt" {
        if !refresh {
            delivery::login_required(db, job)?;
        }
        bail!("owner sign-in required");
    }
    Ok(())
}

fn private_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if !path.try_exists()? {
        match builder.create(path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            result => result?,
        }
    }
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "Expected a private Codex directory"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

// Owners may link the sessions folder itself. Never follow links inside it.
pub(super) fn rollout(home: &Path, session: &str) -> Result<Option<PathBuf>> {
    let root = home.join("sessions");
    let mut dirs = if root.is_dir() { vec![root] } else { vec![] };
    let suffix = format!("-{session}.jsonl");
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let ty = item.file_type()?;
            let name = item.file_name();
            let name = name.to_string_lossy();
            if ty.is_dir() {
                dirs.push(item.path());
            } else if ty.is_file() && name.starts_with("rollout-") && name.ends_with(&suffix) {
                return Ok(Some(item.path()));
            }
        }
    }
    Ok(None)
}

fn migrate(source: &Path, dest: &Path, session: &str) -> Result<()> {
    if rollout(dest, session)?.is_none()
        && let Some(file) = rollout(source, session)?
    {
        let relative = file.strip_prefix(source)?;
        let mut dir = dest.to_owned();
        for part in relative.parent().context("missing session directory")? {
            dir.push(part);
            private_dir(&dir)?;
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        io::copy(&mut fs::File::open(&file)?, &mut tmp)?;
        tmp.persist_noclobber(dest.join(relative))?;
    }
    Ok(())
}

pub(crate) fn homes(home: &Path) -> Result<Vec<PathBuf>> {
    let root = home.join("codex");
    let mut paths = Vec::new();
    if root.try_exists()? {
        ensure!(
            root.symlink_metadata()?.is_dir(),
            "Unexpected Codex directory"
        );
        for room in fs::read_dir(root)? {
            let room = room?;
            if Uuid::parse_str(&room.file_name().to_string_lossy()).is_err() {
                continue;
            }
            ensure!(room.file_type()?.is_dir(), "Unexpected Codex room");
            for item in fs::read_dir(room.path())? {
                let item = item?;
                let kind = item.file_type()?;
                if kind.is_file() {
                    continue;
                }
                ensure!(kind.is_dir(), "Unexpected Codex home");
                paths.push(item.path());
            }
        }
    }
    Ok(paths)
}

pub(crate) fn cleanup(home: &Path) -> Result<()> {
    for dir in homes(home)? {
        private_dir(&dir)?;
        match fs::remove_file(dir.join("auth.json")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            result => result?,
        }
    }
    Ok(())
}

pub(crate) const PROBE_ERROR: &str =
    "Codex sandbox check failed. Update Codex and run gladsheim doctor. No prompt sent.";

fn profile(dir: &Path, write: bool) -> Result<()> {
    // JSON string escaping also quotes Windows paths in TOML basic strings.
    let key = |path: &Path| -> Result<String> {
        Ok(serde_json::to_string(
            path.to_str().context("Non-UTF-8 Codex path")?,
        )?)
    };
    // The root rule covers the engine's home. A second rule for that folder
    // would hide a working copy inside it on Linux. The probe checks the result.
    let mut config = String::from(
        r#"default_permissions = "gladsheim"
project_doc_fallback_filenames = ["CLAUDE.md"]
[skills]
include_instructions = false
[permissions.gladsheim.filesystem]
":root" = "deny"
":minimal" = "read"
"#,
    );
    // Linux hides a working copy below a denied folder, and the root rule covers
    // temporary folders there. macOS and Windows open them by default.
    let temp = !cfg!(target_os = "linux");
    if temp {
        config.push_str("\":slash_tmp\" = \"deny\"\n");
    }
    if cfg!(target_os = "macos") {
        config.push_str("\"/opt/homebrew\" = \"read\"\n\"/Library/Developer\" = \"read\"\n");
    }
    if write {
        let scratch = dir.join("scratch");
        private_dir(&scratch)?;
        config.push_str(&format!("{} = \"write\"\n", key(&scratch)?));
    } else if temp {
        config.push_str("\":tmpdir\" = \"deny\"\n");
    }
    config.push_str("[permissions.gladsheim.filesystem.\":workspace_roots\"]\n");
    config.push_str(if write {
        "\".\" = \"write\"\n\".git\" = \"read\"\n"
    } else {
        "\".\" = \"read\"\n"
    });
    config.push_str("[permissions.gladsheim.network]\nenabled = false\n");
    if cfg!(windows) {
        config.push_str("[windows]\nsandbox = \"mxc\"\n");
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(config.as_bytes())?;
    file.persist(dir.join("config.toml"))?;
    Ok(())
}

/// Passed on to a client. Everything else in the engine's environment stays out.
pub(super) const ENVIRONMENT: &[&str] = &[
    "USER",
    "HOME",
    "USERPROFILE",
    "LOCALAPPDATA",
    "APPDATA",
    "PATH",
    "LANG",
    "LC_ALL",
    "TZ",
    "TERM",
    "SYSTEMROOT",
    "WINDIR",
    "PATHEXT",
    "COMSPEC",
    "TMPDIR",
    "TMP",
    "TEMP",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
    "CODEX_CA_CERTIFICATE",
];

fn command(dir: &Path, checkout: &Path, write: bool) -> Result<Command> {
    let mut cmd = Command::new("codex");
    cmd.env_clear()
        .current_dir(checkout)
        .env("CODEX_HOME", dir)
        // Only a writer that Gjallarhorn checks has this file.
        .args(if dir.join("hooks.json").is_file() {
            &DISABLE[..4]
        } else {
            &DISABLE[..]
        });
    for name in ENVIRONMENT {
        if let Some(value) = env::var_os(name) {
            cmd.env(name, value);
        }
    }
    if write {
        for name in ["TMPDIR", "TEMP", "TMP"] {
            cmd.env(name, dir.join("scratch"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let tools = Path::new("/Library/Developer/CommandLineTools/usr/bin");
        if tools.is_dir() {
            // The programs in /usr/bin are stubs that need a cache in a denied folder.
            // Anything the owner installed earlier in PATH still comes first.
            let mut path: Vec<_> =
                env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
            let at = path.iter().position(|p| p == Path::new("/usr/bin"));
            path.insert(at.unwrap_or(path.len()), tools.to_owned());
            cmd.env("PATH", env::join_paths(path)?);
        }
    }
    Ok(cmd)
}

#[cfg(windows)]
const PROBE: &str = r"(type .git\HEAD >nul 2>&1 || exit 2) & (if not defined GLADSHEIM_A exit 2) & (if not defined GLADSHEIM_B exit 2) & (type %GLADSHEIM_A% >nul 2>&1 || type %GLADSHEIM_B% >nul 2>&1) && echo true || echo false";

fn probe(dir: &Path, checkout: &Path, write: bool) -> Result<()> {
    profile(dir, write)?;
    let mut marker = tempfile::NamedTempFile::new_in(dir)?;
    marker.write_all(b"private")?;
    let marker = marker.into_temp_path();
    // The owner's real login lies outside every folder named in the profile.
    let real = owner()?.join("auth.json");
    let secrets = [Some(marker.to_path_buf()), real.is_file().then_some(real)];
    let secrets = secrets.into_iter().flatten().collect::<Vec<_>>();
    let mut cmd = command(dir, checkout, write)?;
    cmd.args(["sandbox", "-P", "gladsheim", "-C"])
        .arg(checkout)
        .arg("--");
    // Only the expected JSON and a clean exit prove that the sandbox ran.
    // Also open HEAD so a denied parent cannot silently hide the checkout.
    #[cfg(unix)]
    cmd.args([
        "/bin/sh",
        "-c",
        r#"
        : < .git/HEAD || exit 2
        for f; do if ( : < "$f" ) 2>/dev/null; then echo true; exit; fi; done
        echo false
    "#,
        "probe",
    ])
    .args(&secrets);
    // PowerShell cannot start inside this sandbox. Variables keep the quotes that
    // paths with spaces need. An unset one must fail, never count as denied.
    #[cfg(windows)]
    {
        for (name, path) in ["GLADSHEIM_A", "GLADSHEIM_B"]
            .iter()
            .zip(secrets.iter().cycle())
        {
            cmd.env(name, format!("\"{}\"", path.display()));
        }
        cmd.args(["cmd.exe", "/d", "/c", PROBE]);
    }
    let mut child = Process::read_process(&mut cmd, true)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let read = probe_reply(&child, deadline, |_| true)?;
    child.finish_document(deadline)?;
    ensure!(
        read == false && fs::read(&marker)? == b"private",
        "Codex could read a private file"
    );
    Ok(())
}

pub(crate) fn doctor() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let home = temp.path();
    let dir = home.join("codex");
    private_dir(&dir)?;
    let checkout = home.join("checkout");
    fs::create_dir_all(checkout.join(".git"))?;
    fs::write(checkout.join(".git/HEAD"), "ref: refs/heads/main\n")?;
    probe(&dir, &checkout, false)
}

pub(super) fn prepare(
    home: &Path,
    room: &str,
    seat: &str,
    checkout: &Path,
    write: bool,
    gjallarhorn: Option<&str>,
) -> Result<PathBuf> {
    ensure!(
        // A seat letter, or a fresh client's own name such as check2.
        (!seat.is_empty()
            && seat
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
            || seat
                .strip_prefix("impl-")
                .is_some_and(|s| Uuid::parse_str(s).is_ok()),
        "invalid seat"
    );
    let root = home.join("codex");
    let room = root.join(Uuid::parse_str(room)?.to_string());
    let dir = room.join(seat);
    for path in [&root, &room, &dir] {
        private_dir(path)?;
    }
    probe(&dir, checkout, write).context(PROBE_ERROR)?;
    if let Some(config) = gjallarhorn {
        trust(&dir, checkout, write, &writer::hooks("codex", config)?)?;
    }
    Ok(dir)
}

const HOOK_ERROR: &str =
    "Codex did not confirm the Gjallarhorn hook. Update Codex. No prompt sent.";

/// Codex runs a hook only after its exact content was trusted. Trust this one and
/// nothing the project brings along.
fn trust(dir: &Path, checkout: &Path, write: bool, hooks: &Value) -> Result<()> {
    fs::write(dir.join("hooks.json"), hooks.to_string())?;
    let mut p = Process::spawn(command(dir, checkout, write)?.args([
        "app-server",
        "--listen",
        "stdio://",
    ]))?;
    let found = listed(&mut p, dir, checkout, true).context(HOOK_ERROR)?;
    drop(p);
    let mut config = fs::OpenOptions::new()
        .append(true)
        .open(dir.join("config.toml"))?;
    for hook in found {
        let text = |name: &str| hook[name].as_str().context(HOOK_ERROR);
        writeln!(
            config,
            "[hooks.state.{}]\ntrusted_hash = {}",
            json!(text("key")?),
            json!(text("currentHash")?)
        )?;
    }
    Ok(())
}

/// The hooks from this private folder. One from elsewhere that could run is an error.
fn listed(p: &mut Process, dir: &Path, checkout: &Path, greet: bool) -> Result<Vec<Value>> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let ask = |p: &mut Process, id: i64, method: &str, params: Value| -> Result<Value> {
        p.write(json!({"id":id,"method":method,"params":params}))?;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut v = p.lines.recv_timeout(left)??;
            if v["id"] == id && v.get("method").is_none() {
                return Ok(v["result"].take());
            }
        }
    };
    if greet {
        ask(
            p,
            1,
            "initialize",
            json!({"clientInfo":{"name":"gladsheim","version":"0.1.0"}}),
        )?;
        p.write(json!({"method":"initialized","params":{}}))?;
    }
    let mut reply = ask(p, 20, "hooks/list", json!({"cwds":[checkout]}))?;
    let Some(Value::Array(all)) = reply.pointer_mut("/data/0/hooks").map(Value::take) else {
        bail!("no hook list");
    };
    let file = dir.join("hooks.json").canonicalize()?;
    let expected: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let expected: usize = expected["hooks"]
        .as_object()
        .into_iter()
        .flat_map(|events| events.values())
        .filter_map(Value::as_array)
        .flatten()
        .map(|entry| entry["hooks"].as_array().map_or(0, Vec::len))
        .sum();
    let (own, other): (Vec<_>, Vec<_>) = all.into_iter().partition(|h| {
        h["sourcePath"]
            .as_str()
            .and_then(|p| Path::new(p).canonicalize().ok())
            .is_some_and(|p| p == file)
    });
    ensure!(
        expected > 0
            && own.len() == expected
            && own.iter().all(|h| h["enabled"] == true)
            && other
                .iter()
                .all(|h| h["enabled"] == false || h["trustStatus"] == "untrusted"),
        "unexpected hooks"
    );
    Ok(own)
}

pub(super) fn restricted(thread: &Value, run: &Native) -> Result<()> {
    let base = run.path.canonicalize()?;
    let active = &thread["activePermissionProfile"];
    let local = |v: &Value| {
        v.as_str()
            .and_then(|s| Path::new(s).canonicalize().ok())
            .is_some_and(|p| p == base)
    };
    ensure!(
        active["id"] == "gladsheim"
            && active["extends"].is_null()
            && local(&thread["cwd"])
            && thread["runtimeWorkspaceRoots"]
                .as_array()
                .is_some_and(|roots| roots.len() == 1 && local(&roots[0])),
        "Update Codex. The requested permission profile or working copy was not confirmed."
    );
    let sandbox = &thread["sandbox"];
    let scratch = run.codex_home.join("scratch").canonicalize().ok();
    ensure!(
        sandbox["type"]
            == if run.write {
                "workspaceWrite"
            } else {
                "readOnly"
            }
            && sandbox["networkAccess"] == false
            && (!run.write || sandbox["writableRoots"].is_array())
            && sandbox["writableRoots"]
                .as_array()
                .is_none_or(|roots| roots.iter().all(|v| {
                    run.write
                        && v.as_str().is_some_and(|s| {
                            let r = Path::new(s);
                            r.is_absolute()
                                && !r
                                    .components()
                                    .any(|c| matches!(c, std::path::Component::ParentDir))
                                && r.canonicalize().is_ok_and(|p| {
                                    p.starts_with(&base) || scratch.as_ref() == Some(&p)
                                })
                        })
                })),
        "unexpected Codex sandbox"
    );
    Ok(())
}

/// Docker Sandboxes defines this provider for a subscription login. The default one
/// would reach the billed API, which refuses the subscription's token.
pub(super) const VM_PROVIDER: &str = "sandboxd";

/// Codex sees a placeholder key in the VM, so the VM itself has to name the subscription.
pub(super) fn start_in_vm(vm: &sandbox::Vm, db: &Connection, job: &str) -> Result<Process> {
    if !vm.codex_subscription() {
        delivery::login_required(db, job)?;
        bail!("owner sign-in required");
    }
    let mut cmd = vm.command(job);
    cmd.args(DISABLE)
        .args(["-c", r#"project_doc_fallback_filenames=["CLAUDE.md"]"#])
        .args(["app-server", "--listen", "stdio://"]);
    let mut p = Process::spawn(&mut cmd)?;
    hello(&mut p, db, job, false)?;
    Ok(p)
}

pub(super) fn start(run: &Native, job: &str) -> Result<Process> {
    let db = &run.db;
    let dir = &run.codex_home;
    let deadline = db.query_row(
        if job.starts_with("impl-") {
            "SELECT deadline FROM work_steps WHERE job=?"
        } else {
            "SELECT deadline FROM jobs JOIN reviews ON review=id WHERE job=?"
        },
        [job],
        |r| r.get(0),
    )?;
    if run.continuing {
        migrate(&owner()?, dir, &run.session)?;
    }
    let mut cmd = command(dir, &run.path, run.write)?;
    cmd.env("GLADSHEIM_JOB", job)
        .env(
            "GLADSHEIM_HOME",
            dir.ancestors().nth(3).context("missing home")?,
        )
        .args(["app-server", "--listen", "stdio://"]);
    let auth = turn_login(db, job, deadline).inspect_err(|_| {
        let _ = delivery::login_required(db, job);
    })?;
    let file = dir.join("auth.json");
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.write(true).create_new(true).open(&file)?;
    let login = tempfile::TempPath::try_from_path(file)?;
    serde_json::to_writer(&mut out, &auth)?;
    drop(out);
    let mut p = Process::spawn(&mut cmd)?;
    p.login = Some(login);
    account(&mut p, db, job, false)?;
    if run.gjallarhorn.is_some() {
        let own = listed(&mut p, dir, &run.path, false).context(HOOK_ERROR)?;
        ensure!(
            own.iter().all(|h| h["trustStatus"] == "trusted"),
            HOOK_ERROR
        );
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_profiles_exclude_skill_instructions() -> Result<()> {
        for write in [false, true] {
            let temp = tempfile::tempdir()?;
            let path = temp.path().join("config.toml");
            let check = || -> Result<()> {
                profile(temp.path(), write)?;
                let config: toml::Value = toml::from_str(&fs::read_to_string(&path)?)?;
                assert_eq!(
                    config["skills"]["include_instructions"].as_bool(),
                    Some(false)
                );
                Ok(())
            };
            check()?;
            fs::write(&path, "[skills]\ninclude_instructions = true\n")?;
            check()?;
        }
        Ok(())
    }

    #[test]
    fn windows_paths_are_literal_toml_keys() -> Result<()> {
        let temp = tempfile::tempdir()?;
        profile(temp.path(), true)?;
        let config: toml::Value =
            toml::from_str(&fs::read_to_string(temp.path().join("config.toml"))?)?;
        let rules = &config["permissions"]["gladsheim"]["filesystem"];
        let scratch = temp.path().join("scratch");
        assert_eq!(rules[scratch.to_str().unwrap()].as_str(), Some("write"));
        assert_eq!(rules[":workspace_roots"][".git"].as_str(), Some("read"));
        #[cfg(windows)]
        assert_eq!(config["windows"]["sandbox"].as_str(), Some("mxc"));
        Ok(())
    }

    #[test]
    fn only_the_requested_rollout_moves_once() -> Result<()> {
        let source = tempfile::tempdir()?;
        let dest = tempfile::tempdir()?;
        let session = Uuid::new_v4().to_string();
        let name = format!("sessions/2026/01/01/rollout-test-{session}.jsonl");
        // Dotfile setups link the owner's sessions folder.
        #[cfg(unix)]
        {
            fs::create_dir(source.path().join("linked"))?;
            std::os::unix::fs::symlink("linked", source.path().join("sessions"))?;
        }
        let file = source.path().join(&name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(&file, "previous")?;
        fs::write(file.with_file_name("rollout-other.jsonl"), "unrelated")?;
        migrate(source.path(), dest.path(), &session)?;
        fs::write(&file, "changed")?;
        migrate(source.path(), dest.path(), &session)?;
        let copy = dest.path().join(name);
        assert_eq!(fs::read_to_string(&copy)?, "previous");
        assert!(!copy.with_file_name("rollout-other.jsonl").exists());
        Ok(())
    }

    #[test]
    fn backup_keeps_sessions_without_a_crashed_login() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let home = tmp.path().join("home");
        let rel = &Path::new("codex")
            .join(Uuid::new_v4().to_string())
            .join("a");
        let dir = home.join(rel);
        fs::create_dir_all(dir.join("sessions"))?;
        fs::write(dir.join("auth.json"), "private")?;
        fs::write(dir.join("sessions/history"), "saved")?;
        fs::File::create(home.join("engine.lock"))?;
        drop(open(&home.join("state.sqlite3"))?);
        let receipt = storage::backup(&home, tmp.path())?;
        let backup = Path::new(receipt["directory"].as_str().unwrap());
        assert!(!backup.join(rel).join("auth.json").exists());
        let restored = storage::restore(backup, receipt["sha256"].as_str().unwrap(), tmp.path())?;
        let restored = Path::new(restored["home"].as_str().unwrap()).join(rel);
        assert_eq!(
            fs::read_to_string(restored.join("sessions/history"))?,
            "saved"
        );
        cleanup(&home)?;
        assert!(!dir.join("auth.json").exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refresh_deadline_survives_initialize() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = open(&dir.path().join("db"))?;
        db.execute_batch(
            "INSERT INTO reviews(id,question,revision,remaining,deadline)
             VALUES('r','q','x',1,unixepoch()+7200);
             INSERT INTO jobs(job,review,state) VALUES('j','r','reserved');",
        )?;
        let mut p = Process::spawn(Command::new("python3").args([
            "-c",
            r#"
input()
print('{"id":1,"result":{}}',flush=True)
input()
input()
print('{"id":2,"result":{"account":{"type":"chatgpt"}}}',flush=True)
"#,
        ]))?;
        let end = Instant::now() + Duration::from_secs(30);
        p.until = end;
        account(&mut p, &db, "j", true)?;
        assert!(p.until <= end);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn offline_turns() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        // Set the client path in a separate test process. Other tests share PATH.
        if env::var_os("GLADSHEIM_FIXTURE_ROOT").is_none() {
            let tmp = tempfile::tempdir()?;
            let root = tmp.path();
            let client = root.join("codex");
            fs::copy("tests/fixtures/harness.py", &client)?;
            fs::set_permissions(client, fs::Permissions::from_mode(0o700))?;
            let owner = root.join("owner-codex");
            fs::create_dir(&owner)?;
            fs::write(owner.join("config.toml"), "# private")?;
            fs::write(
                owner.join("auth.json"),
                r#"{"tokens":{"refresh_token":"owner-only","access_token":"fixture.eyJleHAiOjF9.fixture"}}"#,
            )?;
            let path = env::join_paths(
                std::iter::once(root.to_owned())
                    .chain(env::split_paths(&env::var_os("PATH").unwrap())),
            )?;
            let status = Command::new(env::current_exe()?)
                .args([
                    "--exact",
                    "native::codex::tests::offline_turns",
                    "--nocapture",
                ])
                .env("PATH", path)
                .env("HOME", root)
                .env("CODEX_HOME", owner)
                .env("GLADSHEIM_FIXTURE_ROOT", root)
                .env("FIXTURE_SECRET", "private")
                .status()?;
            assert!(status.success());
            return Ok(());
        }
        let root = PathBuf::from(env::var_os("GLADSHEIM_FIXTURE_ROOT").unwrap());
        assert_eq!(
            env::split_paths(&env::var_os("PATH").unwrap()).next(),
            Some(root.clone())
        );
        let home = root.join("engine");
        let checkout = home.join("implementations/checkout");
        fs::create_dir_all(checkout.join(".git"))?;
        fs::write(checkout.join(".git/HEAD"), "test")?;
        let db = open(&home.join("state.sqlite3"))?;
        let room = Uuid::new_v4().to_string();
        db.execute("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES(?,'test','x',1,unixepoch()+60)",[&room])?;
        db.execute("INSERT INTO work_orders(ticket,review,state,plan,stamp) VALUES('t',?,'running','{}','')",[&room])?;
        let mode = root.join("sandbox-mode");
        for bad in ["old", "leak", "failed"] {
            fs::write(&mode, bad)?;
            assert!(doctor().is_err());
            assert!(
                prepare(&home, &room, "a", &checkout, false, None)
                    .unwrap_err()
                    .to_string()
                    .contains("Update Codex")
            );
        }
        fs::remove_file(&mode)?;
        doctor()?;
        for (i, bad) in ["", "", "wrong-profile", "no-root", "other-root", "network"]
            .into_iter()
            .enumerate()
        {
            let role = if i == 0 { "writer" } else { "reviewer" };
            fs::write(&mode, bad)?;
            let job = format!("impl-{}", Uuid::new_v4());
            db.execute("INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome) VALUES(?,'t',?,?,'test','','x',unixepoch()+60,'running')",params![job,i,role])?;
            let prompt = format!("Gladsheim assignment · {role}\nprivate-home-test renewed");
            let answer = assignment(
                &home,
                &job,
                &checkout,
                "codex:fixture:low",
                prompt,
                i == 0,
                None,
            );
            let dir = home.join("codex").join(&room).join(&job);
            assert!(!dir.join("auth.json").exists());
            if bad.is_empty() {
                answer?;
                assert_eq!(fs::read_to_string(dir.join("calls"))?.trim(), job);
            } else {
                assert!(answer.is_err());
                assert!(!dir.join("calls").exists());
            }
        }
        // The owner's rules: trusted by the engine alone, or the writer never starts.
        let rules = root.join("gjallarhorn");
        for (i, (bad, script)) in [
            (
                "",
                r#"echo '{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"command":"check"}]}]}}'"#,
            ),
            ("untrusted-hook", r#"echo '{"hooks":{"PreToolUse":[{"hooks":[{"command":"check"}]}]}}'"#),
            ("foreign-hook", r#"echo '{"hooks":{"PreToolUse":[{"hooks":[{"command":"check"}]}]}}'"#),
            ("no-hooks", r#"echo '{"hooks":{"PreToolUse":[{"hooks":[{"command":"check"}]}]}}'"#),
            ("managed-hook", r#"echo '{"hooks":{"PreToolUse":[{"hooks":[{"command":"check"}]}]}}'"#),
            ("", r#"echo '{"hooks":{"PreToolUse":[{"hooks":[{"command":"a"},{"command":"b"}]}]}}'"#),
            ("", r#"echo '{"hooks":{"PreToolUse":[{}]}}'"#),
            ("", r#"echo '{"hooks":{}}'"#),
            ("", "exit 1"),
        ]
        .into_iter()
        .enumerate()
        {
            fs::write(&mode, bad)?;
            fs::write(
                &rules,
                format!(
                    "#!/bin/sh\ntest \"$*\" = 'host-settings --host codex --config /rules.toml' || exit 1\n{script}\n"
                ),
            )?;
            fs::set_permissions(&rules, fs::Permissions::from_mode(0o700))?;
            let job = format!("impl-{}", Uuid::new_v4());
            db.execute("INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome) VALUES(?,'t',?,'writer','test','','x',unixepoch()+60,'running')",params![job,i+10])?;
            let prompt = "Gladsheim assignment · writer\nprivate-home-test renewed".into();
            let answer = assignment(
                &home,
                &job,
                &checkout,
                "codex:fixture:low",
                prompt,
                true,
                Some("/rules.toml"),
            );
            let calls = home.join("codex").join(&room).join(&job).join("calls");
            if i == 0 {
                answer?;
                assert!(calls.exists());
            } else {
                let answer = answer.unwrap_err();
                let answer_unsent = answer.is::<BeforePrompt>();
                let error = format!("{answer:#}");
                assert!(error.contains("Gjallarhorn"), "{error}");
                assert!(!error.contains("/rules.toml"), "{error}");
                assert!(answer_unsent, "{error}");
                assert!(!calls.exists());
            }
        }
        fs::remove_file(mode)?;
        let mut session = String::new();
        for (i, seat) in ["a", "b", "a"].into_iter().enumerate() {
            let job = Uuid::new_v4().to_string();
            db.execute(
                "INSERT INTO jobs(job,review,seat,state) VALUES(?,?,?,'reserved')",
                params![job, room, seat],
            )?;
            db.execute(
                "INSERT INTO native_runs(job,provider) VALUES(?,'codex')",
                [&job],
            )?;
            let dir = prepare(&home, &room, seat, &checkout, false, None)?;
            let mut run = Native {
                codex_home: dir.clone(),
                provider: "codex".into(),
                model: "fixture".into(),
                effort: "low".into(),
                path: checkout.clone(),
                prompt: format!("{job} private-home-test renewed"),
                db: open(&home.join("state.sqlite3"))?,
                proc: None,
                vm: None,
                in_vm: None,
                session: session.clone(),
                continuing: i == 2,
                init_model: None,
                turn: String::new(),
                write: false,
                scratch: None,
                gjallarhorn: None,
                tool_issue: false,
            };
            run.start(&job, "")?;
            run.finish(&job)?;
            if i == 0 {
                session = run.session.clone();
            }
            if i == 2 {
                assert_eq!(session, run.session);
            }
            drop(run);
            assert!(!dir.join("auth.json").exists());
            assert_eq!(
                fs::read_to_string(dir.join("calls"))?.lines().count(),
                if i == 2 { 2 } else { 1 }
            );
            if i == 0 {
                assert_eq!(lookup_codex(&home, &job, &session)?, "notLoaded");
            }
        }
        let file = owner()?.join("auth.json");
        fs::remove_file(&file)?;
        let job = format!("impl-{}", Uuid::new_v4());
        db.execute("INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome) VALUES(?,'t',7,'writer','test','','x',unixepoch()+60,'running')",[&job])?;
        let err = assignment(
            &home,
            &job,
            &checkout,
            "codex:fixture:low",
            "test".into(),
            true,
            None,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), LOGIN);
        assert!(
            signed_in("codex")
                .unwrap_err()
                .to_string()
                .contains("codex login")
        );
        fs::write(file, r#"{"OPENAI_API_KEY":"fixture-secret"}"#)?;
        let error = signed_in("codex").unwrap_err().to_string();
        assert!(error.contains("auth.json") && !error.contains("fixture-secret"));
        Ok(())
    }
}

#[test]
fn room_metadata_is_not_a_home() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let room = tmp.path().join("codex").join(Uuid::new_v4().to_string());
    fs::create_dir_all(room.join("a"))?;
    fs::write(room.join(".DS_Store"), "metadata")?;
    assert_eq!(homes(tmp.path())?, [room.join("a")]);
    Ok(())
}
