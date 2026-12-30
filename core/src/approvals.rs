//! One-time approvals with a deadline. A client shows the code; the engine alone
//! decides whether it is still valid, bound to the same content and unused.
use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, clap::Subcommand, Serialize, Deserialize)]
pub enum Op {
    #[command(skip)]
    GrantSources {
        scope: String,
        binding: String,
        replace: bool,
        sources: Vec<crate::meeting::Source>,
    },
    #[command(skip)]
    ReadSources { code: String },
    /// Issue a code for this scope and binding, valid for TTL seconds.
    Grant {
        #[arg(long)]
        scope: String,
        #[arg(long)]
        binding: String,
        #[arg(long, default_value_t = 600)]
        ttl: u32,
        /// Withdraw the scope's other open codes: only the newest preview counts.
        #[arg(long)]
        #[serde(default)]
        replace: bool,
    },
    /// Use a code exactly once. Fails if expired, used, withdrawn or bound to other content.
    Redeem {
        code: String,
        #[arg(long)]
        scope: String,
        #[arg(long)]
        binding: String,
        /// Validate only; the code stays open (for a send that must happen first).
        #[arg(long)]
        #[serde(default)]
        check: bool,
        /// The code was used for a selection that is still open: confirm its deadline.
        #[arg(long, conflicts_with = "check")]
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
    },
    /// Withdraw all open codes of a scope, e.g. after cancel.
    Withdraw {
        #[arg(long)]
        scope: String,
    },
    /// Open codes that expired since the last call, once each, for a notice.
    Expired,
}

fn clean(s: &str) -> Result<()> {
    ensure!(
        (1..=512).contains(&s.len()) && !s.chars().any(char::is_control),
        "invalid approval scope or binding"
    );
    Ok(())
}

pub fn apply(db: &Connection, op: Op) -> Result<Value> {
    match op {
        Op::GrantSources {
            scope,
            binding,
            replace,
            sources,
        } => {
            let setup = crate::meeting::Setup {
                sources,
                ..Default::default()
            };
            setup.validate()?;
            let grant = apply(
                db,
                Op::Grant {
                    scope,
                    binding,
                    replace,
                    ttl: 600,
                },
            )?;
            db.execute(
                "INSERT INTO source_previews(code,body) VALUES(?,?)",
                params![
                    grant["code"].as_str(),
                    serde_json::to_string(&setup.sources)?
                ],
            )?;
            Ok(grant)
        }
        Op::ReadSources { code } => {
            let body: String = db
                .query_row(
                    "SELECT body FROM source_previews JOIN approvals USING(code)
                WHERE code=? AND scope='second' AND state IN ('open','used') AND expires>unixepoch()",
                    [code],
                    |r| r.get(0),
                )
                .map_err(|_| anyhow::anyhow!("Source preview unavailable. Preview again"))?;
            Ok(serde_json::from_str(&body)?)
        }
        Op::Grant {
            scope,
            binding,
            ttl,
            replace,
        } => {
            clean(&scope)?;
            clean(&binding)?;
            ensure!((10..=86400).contains(&ttl), "choose 10 seconds to one day");
            if replace {
                db.execute(
                    "UPDATE approvals SET state='withdrawn' WHERE scope=? AND state='open'",
                    [&scope],
                )?;
            }
            db.execute("DELETE FROM source_previews WHERE code IN (SELECT code FROM approvals WHERE expires<=unixepoch()-120 OR state='withdrawn')",[])?;
            // Old entries go when new ones come; nothing else needs to call for cleanup.
            db.execute(
                "DELETE FROM approvals WHERE expires<unixepoch()-7*86400",
                [],
            )?;
            let code = uuid::Uuid::new_v4().simple().to_string()[..10].to_owned();
            let expires: i64 = db.query_row(
                "INSERT INTO approvals(code,scope,binding,expires) VALUES(?,?,?,unixepoch()+?) RETURNING expires",
                params![code, scope, binding, ttl],
                |r| r.get(0),
            )?;
            Ok(json!({"code":code,"expires":expires}))
        }
        Op::Redeem {
            code,
            scope,
            binding,
            check,
            again,
        } => {
            let row: Option<(String, String, String, bool)> = db
                .query_row(
                    "SELECT scope,binding,state,expires<=unixepoch() FROM approvals WHERE code=?",
                    [&code],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((s, b, state, expired)) = row else {
                bail!("Unknown approval. Show the preview again")
            };
            ensure!(s == scope, "This approval belongs to another conversation");
            match state.as_str() {
                "used" if again => {}
                _ if again => bail!("Approval was never used. Show the preview again"),
                "used" => bail!("Approval already used. Nothing started twice"),
                "withdrawn" => bail!("Approval was withdrawn. Show the preview again"),
                _ => {}
            }
            ensure!(!expired, "Approval expired. Show the preview again");
            ensure!(
                b == binding,
                "Content changed since the preview. Check it again"
            );
            if check || again {
                return Ok(json!({"code":code,"state":state}));
            }
            ensure!(
                db.execute(
                    "UPDATE approvals SET state='used' WHERE code=? AND state='open'",
                    [&code]
                )? == 1,
                "Approval already used. Nothing started twice"
            );
            Ok(json!({"code":code,"state":"used"}))
        }
        Op::Withdraw { scope } => {
            let n = db.execute(
                "UPDATE approvals SET state='withdrawn' WHERE scope=? AND state='open'",
                [&scope],
            )?;
            db.execute("DELETE FROM source_previews WHERE code IN (SELECT code FROM approvals WHERE state='withdrawn')",[])?;
            Ok(json!({"withdrawn":n}))
        }
        Op::Expired => {
            let mut q = db.prepare(
                "UPDATE approvals SET state='expired' WHERE state='open' AND expires<=unixepoch() RETURNING code,scope",
            )?;
            let rows = q
                .query_map([], |r| {
                    Ok(json!({"code":r.get::<_,String>(0)?,"scope":r.get::<_,String>(1)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            db.execute(
                "DELETE FROM approvals WHERE expires<unixepoch()-7*86400",
                [],
            )?;
            db.execute("DELETE FROM source_previews WHERE code IN (SELECT code FROM approvals WHERE expires<=unixepoch()-120)",[])?;
            Ok(json!(rows))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn once_in_scope_with_the_same_content_before_the_deadline() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = crate::open(&dir.path().join("db"))?;
        let grant = |binding: &str, ttl| {
            apply(
                &db,
                Op::Grant {
                    scope: "mm:root".into(),
                    binding: binding.into(),
                    ttl,
                    replace: false,
                },
            )
            .unwrap()["code"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let redeem = |code: &str, scope: &str, binding: &str| {
            apply(
                &db,
                Op::Redeem {
                    code: code.into(),
                    scope: scope.into(),
                    binding: binding.into(),
                    check: false,
                    again: false,
                },
            )
            .map_err(|e| e.to_string())
        };
        let code = grant("a", 600);
        assert!(
            redeem(&code, "mm:other", "a")
                .unwrap_err()
                .contains("another conversation")
        );
        assert!(
            redeem(&code, "mm:root", "b")
                .unwrap_err()
                .contains("Content changed")
        );
        redeem(&code, "mm:root", "a").unwrap();
        assert!(
            redeem(&code, "mm:root", "a")
                .unwrap_err()
                .contains("already used")
        );
        let again = |code: &str| {
            let (scope, binding) = ("mm:root".into(), "a".into());
            let (code, check, again) = (code.into(), false, true);
            apply(
                &db,
                Op::Redeem {
                    code,
                    scope,
                    binding,
                    check,
                    again,
                },
            )
        };
        again(&code).unwrap();
        assert!(again(&grant("a", 600)).is_err(), "again never uses a code");
        db.execute(
            "UPDATE approvals SET expires=unixepoch()-1 WHERE code=?",
            [&code],
        )?;
        assert!(again(&code).unwrap_err().to_string().contains("expired"));
        db.execute("DELETE FROM approvals", [])?;
        let late = grant("a", 10);
        db.execute(
            "UPDATE approvals SET expires=unixepoch()-1 WHERE code=?",
            [&late],
        )?;
        assert!(
            redeem(&late, "mm:root", "a")
                .unwrap_err()
                .contains("expired")
        );
        assert_eq!(apply(&db, Op::Expired)?[0]["code"], late);
        assert_eq!(
            apply(&db, Op::Expired)?,
            json!([]),
            "each expiry reported once"
        );
        let open = grant("a", 600);
        assert_eq!(
            apply(
                &db,
                Op::Withdraw {
                    scope: "mm:root".into()
                }
            )?["withdrawn"],
            1
        );
        assert!(
            redeem(&open, "mm:root", "a")
                .unwrap_err()
                .contains("withdrawn")
        );
        assert!(
            redeem("nope", "mm:root", "a")
                .unwrap_err()
                .contains("Unknown")
        );
        let older = grant("a", 600);
        let newer = apply(
            &db,
            Op::Grant {
                scope: "mm:root".into(),
                binding: "a".into(),
                ttl: 600,
                replace: true,
            },
        )?["code"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            redeem(&older, "mm:root", "a")
                .unwrap_err()
                .contains("withdrawn")
        );
        redeem(&newer, "mm:root", "a").unwrap();
        Ok(())
    }
}
