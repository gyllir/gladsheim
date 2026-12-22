//! Only the bridge has channel credentials. A request contains an expiring
//! digest, never the history. The bridge renders the preview again at delivery.
use super::*;

use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

pub(super) fn share(home: &Path, view: &Value) -> Result<Option<(String, String)>> {
    let data = crate::channel::preview(home, field(&view["id"]).to_owned(), None)?;
    let id = field(&data["room"]);
    let target = field(&data["destination"]);
    let body = format!(
        "{}\n\nShare these messages with everyone in the channel: you, the bot and the readers you invited. Future shared questions and replies go to this thread. Files and private notes stay local. Model answers may quote sources. Linking disables existing notebook grants and pending approvals. No model starts now.\n\n{}\n\n{}",
        target,
        field(&data["header"]),
        data["messages"]
            .as_array()
            .context("missing conversation")?
            .iter()
            .map(|m| field(&m["text"]))
            .collect::<String>()
    );
    if !setup::share_channel(
        target,
        &format!("{}\n\n{body}", field(&data["secret_notice"])),
    )? {
        return Ok(None);
    }
    let mut tmp = tempfile::NamedTempFile::new_in(home)?;
    serde_json::to_writer(
        &mut tmp,
        &json!({"digest":data["digest"],"scope":data["scope"],"expires":now()?+60}),
    )?;
    tmp.persist_noclobber(home.join(format!("share-{id}.request")))
        .context("A share request already exists. Check bridge status")?;
    Ok(Some((id.to_owned(), String::new())))
}

pub(in crate::ui) fn status(home: &Path, v: &Value) -> Option<String> {
    let id = v["id"].as_str()?;
    if v["mattermost"].is_string() {
        return Some("Mattermost · linked · shared replies return to this thread".into());
    }
    let path = home.join(format!("share-{id}.request"));
    if path.is_file() {
        let expiry = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v["expires"].as_u64())?;
        return Some(
            if expiry < now().ok()? {
                "Mattermost · expired · check bridge service"
            } else {
                "Mattermost · publishing · wait for the receipt"
            }
            .into(),
        );
    }
    match fs::read_to_string(home.join(format!("share-{id}.status")))
        .ok()?
        .as_str()
    {
        "changed" => {
            Some("Mattermost · not shared · check destination and preview again with M".into())
        }
        "uncertain" => {
            Some("Mattermost · delivery uncertain · check the channel before retrying".into())
        }
        _ => None,
    }
}
