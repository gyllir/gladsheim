//! Local channel metadata. Credentials stay in the bridge.
use super::*;
/// Channel pins from the bridge plus the engine's sources. The engine wins on a
/// name clash, so every client offers the same commit for the same name.
pub fn catalog(home: &Path) -> Result<Value> {
    let mut data = bridge(home)?;
    for e in sources(home) {
        data["projects"][&e.name] = json!({"path":e.path,"revision":e.revision()});
    }
    Ok(data)
}

pub fn bridge(home: &Path) -> Result<Value> {
    let path = home.join("mattermost.json");
    Ok(match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data).context("Cannot read Mattermost project list")?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Value::Null,
        Err(e) => return Err(e.into()),
    })
}

/// Empty when the engine is not running or predates sources.
pub fn sources(home: &Path) -> Vec<gladsheim_core::sources::Entry> {
    call(home, Action::SourceList)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

pub fn preview(home: &Path, id: String, bind_digest: Option<String>) -> Result<Value> {
    ensure!(env::var_os("GLADSHEIM_JOB").is_none(), "Owner required");
    let mut catalog = catalog(home)?;
    let share = |catalog: &Value, bind_digest| {
        call(
            home,
            Action::SharePreview {
                id: id.clone(),
                catalog: catalog.clone(),
                bind_digest,
            },
        )
    };
    let data = share(&catalog, None)?;
    // A seat held by a running session has no profile of its own. The default
    // stands in for one-off reviewers and once the seat is released. Settings
    // that cannot be read must stop the preview, before anything is published.
    let known = |pair: &Vec<Value>| pair.iter().all(|p| p != "");
    if data["pair"].as_array().is_some_and(known) {
        return match bind_digest {
            None => Ok(data),
            digest => share(&catalog, digest),
        };
    }
    let project = data["project"]["name"]
        .as_str()
        .and_then(|name| catalog["projects"][name]["path"].as_str())
        .map(|path| crate::settings::project_for(home, Path::new(path)))
        .transpose()?;
    let config = crate::presets::Config::load_for(home, project)?;
    catalog["stand_in"] = json!(
        gladsheim_core::participants::SEATS
            .iter()
            .map(|seat| config.profile(seat, String::new()))
            .collect::<Vec<_>>()
    );
    match bind_digest {
        None => Ok(data),
        digest => share(&catalog, digest),
    }
}
