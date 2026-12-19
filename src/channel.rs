//! Local channel metadata. Credentials stay in the bridge.
use super::*;
/// Channel pins from the bridge plus the engine's sources. The engine wins on a
/// name clash, so every client offers the same commit for the same name.
pub fn catalog(home: &Path) -> Result<Value> {
    let path = home.join("mattermost.json");
    let mut data = match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data).context("Cannot read Mattermost project list")?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Value::Null,
        Err(e) => return Err(e.into()),
    };
    for e in sources(home) {
        data["projects"][&e.name] = json!({"path":e.path,"revision":e.revision()});
    }
    Ok(data)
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
    let catalog = catalog(home)?;
    call(
        home,
        Action::SharePreview {
            id,
            catalog,
            bind_digest,
        },
    )
}
