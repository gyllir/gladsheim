//! A project is one local Git root on this engine. A commit can occur in many roots.
use crate::workspace;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(crate) fn root_key(root: &Path) -> String {
    format!("{:x}", Sha256::digest(root.as_os_str().as_encoded_bytes()))
}

pub fn key(dir: &Path) -> Result<String> {
    Ok(root_key(&workspace::repository_root(dir)?))
}

pub(crate) fn remember(db: &Connection, room: &str, root: &Path) -> Result<()> {
    db.execute(
        "INSERT INTO review_sources(review,root_key) VALUES(?,?)",
        params![room, root_key(root)],
    )?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
pub struct Pin {
    pub path: PathBuf,
    pub revision: String,
}

#[derive(Debug, serde::Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Match {
    Found { name: String, revision: String },
    UnknownSource,
    MissingCheckout,
    Ambiguous,
    ChangedRevision,
    NotPinned,
}

pub fn resolve(db: &Connection, room: &str, pins: &BTreeMap<String, Pin>) -> Result<Match> {
    let Some((source, revision)) = db
        .query_row(
            "SELECT root_key,revision FROM review_sources JOIN reviews ON id=review WHERE review=?",
            [room],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    else {
        return Ok(Match::UnknownSource);
    };
    let mut found = None;
    let mut missing = false;
    let mut changed = false;
    for (name, pin) in pins {
        let Some(k) = pin
            .path
            .is_absolute()
            .then(|| key(&pin.path).ok())
            .flatten()
        else {
            missing |= pin.revision == revision;
            continue;
        };
        if k != source {
            continue;
        }
        if pin.revision != revision {
            changed = true;
            continue;
        }
        if found.replace(name.clone()).is_some() {
            return Ok(Match::Ambiguous);
        }
    }
    Ok(if let Some(name) = found {
        Match::Found { name, revision }
    } else if changed {
        Match::ChangedRevision
    } else if missing {
        Match::MissingCheckout
    } else {
        Match::NotPinned
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};
    #[test]
    #[cfg_attr(
        windows,
        ignore = "fixture passes a Windows path to Git or into a file:// URL"
    )]
    fn same_revision_does_not_identify_a_checkout() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let other = root.join("other");
        let target = root.join("target");
        for repo in [&other, &target] {
            assert!(
                Command::new("git")
                    .args(["init", "-q"])
                    .arg(repo)
                    .status()?
                    .success()
            );
        }
        let sub = target.join("src");
        fs::create_dir(&sub)?;
        assert_eq!(key(&sub)?, key(&target)?);
        let file = root.join("state.db");
        let db = crate::open(&file)?;
        db.execute("INSERT INTO reviews(id,question,revision,remaining,deadline) VALUES('r','q','one',4,0)",[])?;
        let pin = |path: &Path| Pin {
            path: path.into(),
            revision: "one".into(),
        };
        let mut pins = BTreeMap::from([("aaa".into(), pin(&other)), ("zzz".into(), pin(&sub))]);
        assert_eq!(resolve(&db, "r", &pins)?, Match::UnknownSource);
        remember(&db, "r", &target)?;
        drop(db);
        let db = crate::open(&file)?;
        assert_eq!(
            resolve(&db, "r", &pins)?,
            Match::Found {
                name: "zzz".into(),
                revision: "one".into()
            }
        );
        pins.insert("alias".into(), pin(&target));
        assert_eq!(resolve(&db, "r", &pins)?, Match::Ambiguous);
        pins.remove("alias");
        pins.get_mut("zzz").unwrap().revision = "two".into();
        assert_eq!(resolve(&db, "r", &pins)?, Match::ChangedRevision);
        pins.remove("zzz");
        assert_eq!(resolve(&db, "r", &pins)?, Match::NotPinned);
        pins.insert("missing".into(), pin(&root.join("missing")));
        assert_eq!(resolve(&db, "r", &pins)?, Match::MissingCheckout);
        Ok(())
    }
}

#[test]
fn pin_and_opening_survive_restart() -> Result<()> {
    use crate::{Action, Mode, Order, apply, open};
    let d = tempfile::tempdir()?;
    let repo = d.path().join("repo");
    let other = d.path().join("twin");
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .status()?
            .success()
    );
    assert!(
        std::process::Command::new("git")
            .current_dir(&repo)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=",
                "commit",
                "--allow-empty",
                "-qm",
                "seed"
            ])
            .status()?
            .success()
    );
    assert!(
        std::process::Command::new("git")
            .args(["clone", "-q"])
            .arg(&repo)
            .arg(&other)
            .status()?
            .success()
    );
    let file = d.path().join("test.db");
    let mut db = open(&file)?;
    let root = Some(d.path().into());
    let revision = crate::resolve_commit(&repo, "HEAD")?;
    let pin = |path| Pin {
        path,
        revision: revision.clone(),
    };
    let pins = BTreeMap::from([
        ("aaa".into(), pin(other)),
        ("zzz".into(), pin(repo.clone())),
    ]);
    let blind = apply(
        &mut db,
        Action::New {
            test: None,
            test_sources: None,
            template: None,
            criteria: None,
            setup: None,
            question: "check".into(),
            repo: repo.clone(),
            revision: revision.clone(),
            base: None,
            root: root.clone(),
            budget: 7,
            seconds: 3600,
            checkpoints: Mode::Off,
            reviewer: vec![],
        },
    )?;
    let chat = apply(
        &mut db,
        Action::ProjectChat {
            test: None,
            test_sources: None,
            setup: None,
            question: "discuss".into(),
            repo,
            revision,
            base: None,
            root,
            budget: 7,
            seconds: 3600,
            order: Order::RoundRobin,
        },
    )?;
    drop(db);
    let mut db = open(&file)?;
    let id = chat["id"].as_str().unwrap().to_owned();
    let action = Action::ResolveProject {
        id: id.clone(),
        pins: pins.clone(),
    };
    assert!(crate::check_actor(Some("agent"), &action).is_err());
    assert_eq!(apply(&mut db, action)?["name"], "zzz");
    db.execute(
        "UPDATE jobs SET state='done',answer='ok' WHERE review=?",
        [&id],
    )?;
    let revised = apply(
        &mut db,
        Action::Revise {
            omit_rejected: false,
            approve: None,
            again: false,
            id,
            point: None,
            question: Some("check twin".into()),
            repo: pins["aaa"].path.clone(),
            revision: "HEAD".into(),
            root: Some(d.path().into()),
        },
    )?;
    assert_eq!(revised["material"]["opening"], "independent");
    assert!(
        matches!(resolve(&db,revised["id"].as_str().unwrap(),&pins)?,Match::Found{name,..} if name=="aaa")
    );
    for (room, expected) in [(blind, "independent"), (chat, "ordered")] {
        let id = room["id"].as_str().unwrap().to_owned();
        assert!(matches!(resolve(&db,&id,&pins)?,Match::Found{name,..} if name=="zzz"));
        let view = apply(&mut db, Action::Show { id })?;
        assert_eq!(view["material"]["opening"], expected);
        assert_eq!(
            serde_json::to_value(crate::material::Opening::planned(expected == "ordered"))?,
            expected
        );
    }
    Ok(())
}
