//! An explicit owner probe. Never send a prompt or include a CLI diagnostic.
use super::*;

pub struct Client {
    pub provider: &'static str,
    pub next: &'static str,
    pub profiles: Vec<(String, bool)>,
}
/// Installed and signed in. Checked before a room or turn uses any budget.
/// A missing client is named before any sign-in check.
pub fn required_all<'a>(specs: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let mut providers = specs
        .into_iter()
        .map(|spec| Ok(parse_profile(spec)?.0))
        .collect::<Result<Vec<_>>>()?;
    providers.sort_unstable();
    providers.dedup();
    providers.iter().try_for_each(|p| available(p))?;
    providers.iter().try_for_each(|p| native::signed_in(p))
}
pub fn available(provider: &str) -> Result<()> {
    ensure!(
        settings::installed(provider),
        "{provider} is unavailable. Install the CLI on the engine host {} or choose another profile.",
        gladsheim_core::capacity::hostname()
    );
    Ok(())
}
pub fn login(provider: &str) -> &'static str {
    if provider == "claude" {
        "Check claude auth login"
    } else {
        "Check codex login"
    }
}
pub fn probe(provider: &'static str) -> Client {
    let mut client = Client {
        provider,
        next: "Install the CLI and check PATH",
        profiles: Vec::new(),
    };
    if !settings::installed(provider) {
        return client;
    }
    // The CLI can be signed in through a keyring. A turn cannot use that login.
    if provider == "codex" && native::codex::login().is_err() {
        client.next = native::codex::LOGIN;
        return client;
    }
    client.next = login(provider);
    let Ok(data) = native::models(provider) else {
        return client;
    };
    client.next = "No supported models listed";
    for model in data {
        let Some(name) = model["model"].as_str() else {
            continue;
        };
        let efforts = model["efforts"].as_array();
        let unknown = efforts.is_none_or(Vec::is_empty);
        for effort in ["low", "medium", "high"] {
            if (unknown || efforts.is_some_and(|es| es.iter().any(|e| e == effort)))
                && native::validate_profile(provider, name, effort).is_ok()
            {
                client
                    .profiles
                    .push((format!("{provider}:{name}:{effort}"), unknown));
            }
        }
    }
    if !client.profiles.is_empty() {
        client.next = "CLI reports signed in. Provider access untested.";
    }
    client
}

pub fn inspect() -> [Client; 2] {
    std::thread::scope(|s| {
        let first = s.spawn(|| probe("claude"));
        let second = probe("codex");
        [
            first.join().unwrap_or(Client {
                provider: "claude",
                next: "Client check failed",
                profiles: vec![],
            }),
            second,
        ]
    })
}

pub fn report(home: &Path, report: &mut Value) -> Result<()> {
    ensure!(
        report["home"] != "unsafe home",
        "check home permissions first"
    );
    let clients = inspect();
    report["auth"] = json!("client and model discovery only");
    for c in &clients {
        report["clients"][c.provider] = json!({"next":c.next,"listed_profiles":c.profiles.len()});
    }
    report["claude_shell"] = json!(match native::writer::missing() {
        None => "sandboxed when Claude writes an assignment".into(),
        Some(why) => format!("none, Claude writes with its file tools only · {why}"),
    });
    let project = settings::project_path(home).ok().filter(|p| p.exists());
    let source = if project.is_some() { "project" } else { "home" };
    report["profile_source"] = json!(source);
    match presets::Config::load_for(home, project) {
        Ok(config) => {
            for (seat, spec) in config.choices().profiles {
                let client = clients
                    .iter()
                    .find(|c| spec.starts_with(c.provider))
                    .context("unknown provider")?;
                let state = if client.profiles.is_empty() {
                    client.next
                } else if let Some((_, unknown)) = client.profiles.iter().find(|(s, _)| s == &spec)
                {
                    if *unknown {
                        "listed model, effort unconfirmed"
                    } else {
                        "listed"
                    }
                } else {
                    "not listed, check the selected profile"
                };
                report["seats"][seat] = json!({"provider":client.provider,"status":state});
            }
            report["next"] = json!(if clients.iter().any(|c| !c.profiles.is_empty()) {
                "gladsheim room --enable-native · o to ask one · F7 to choose a model"
            } else if report["claude"] == false && report["codex"] == false {
                "Install Claude Code or Codex on the engine host, check PATH and run doctor --clients again"
            } else {
                "Check CLI sign-in and run doctor --clients again"
            });
        }
        Err(_) => {
            report["next"] = json!(if source == "project" {
                "gladsheim configure --project"
            } else {
                "gladsheim configure"
            })
        }
    }
    Ok(())
}

/// Owner-facing diagnostics only. Never include these in an agent's answer.
pub fn outcome(job: &Value) -> Option<String> {
    if let Some(provider) = job["not_sent"]["provider"].as_str() {
        let host = job["not_sent"]["host"].as_str()?;
        let reason = match job["failure"].as_str() {
            Some("sandbox") if job["vm"] == true => native::sandbox::ERROR,
            Some("sandbox") => native::codex::PROBE_ERROR,
            _ if job["login_required"] == true && job["vm"] == true => native::sandbox::LOGIN,
            _ if job["login_required"] == true => login(provider),
            _ => "Client could not start.",
        };
        return Some(format!(
            "Not sent · {provider} on {host}. {}. No turn used.",
            reason.trim_end_matches('.')
        ));
    }
    if job["omission"] != "missing" {
        return None;
    }
    let reason = match job["failure"].as_str() {
        Some("usage_limit") => "Usage limit. No automatic retry.".into(),
        Some("empty") => "The client returned an empty answer.".into(),
        _ if job["login_required"] == true && job["vm"] == true => native::sandbox::LOGIN.into(),
        _ if job["login_required"] == true => {
            login(job["native"]["provider"].as_str().unwrap_or_default()).into()
        }
        _ => job["provider_message"]
            .as_str()
            .map(|text| format!("Provider: {text}"))
            .unwrap_or_default(),
    };
    Some(format!("No answer received. {reason}"))
}
