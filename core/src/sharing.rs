//! Shared request scope and disclosure rules, independent of chat transport.
use anyhow::{Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub type Hash = [u8; 32];

/// References are immutable identities, separated by recipient type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Recipient {
    Person(Uuid),
    Agent(Uuid),
    Provider(Uuid),
}

#[derive(Clone, Serialize)]
pub struct Scope {
    pub repository: Uuid,
    pub revision: String,
    pub question: String,
    pub inputs: BTreeMap<Uuid, Hash>,
    pub provider: Uuid,
    pub model: String,
    pub effort: String,
    pub budget: u64,
    pub audience: BTreeSet<Recipient>,
}

impl Scope {
    /// Versioned representation for a local coordinator. Chain, job and
    /// assignee are also checked separately by the storage contract.
    pub fn digest(&self) -> Result<Hash> {
        ensure!(
            !self.repository.is_nil() && !self.provider.is_nil(),
            "missing identity"
        );
        ensure!(
            matches!(self.revision.len(), 40 | 64)
                && self
                    .revision
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f')),
            "invalid revision"
        );
        ensure!(
            self.budget > 0
                && !self.model.trim().is_empty()
                && !self.effort.trim().is_empty()
                && !self.question.trim().is_empty(),
            "incomplete request"
        );
        ensure!(
            !self.audience.is_empty() && !self.inputs.keys().any(Uuid::is_nil),
            "incomplete scope"
        );
        for recipient in &self.audience {
            let (Recipient::Person(id) | Recipient::Provider(id) | Recipient::Agent(id)) =
                recipient;
            ensure!(!id.is_nil(), "missing recipient");
        }
        let mut h = Sha256::new();
        h.update(b"gladsheim-scope-v1\0");
        h.update(serde_json::to_vec(self)?);
        Ok(h.finalize().into())
    }

    /// The repository is always an input, even without attachments.
    pub fn may_send(&self, expected: Hash, grants: &Grants) -> bool {
        self.digest().is_ok_and(|hash| hash == expected)
            && self
                .audience
                .iter()
                .copied()
                .chain([Recipient::Provider(self.provider)])
                .all(|who| {
                    std::iter::once(&self.repository)
                        .chain(self.inputs.keys())
                        .all(|source| grants.get(source).is_some_and(|set| set.contains(&who)))
                })
    }
}

/// A fresh effective rights snapshot, including inherited source restrictions.
pub type Grants = BTreeMap<Uuid, BTreeSet<Recipient>>;

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Scope {
        Scope {
            repository: Uuid::from_u128(1),
            revision: "a".repeat(40),
            question: "Check equality".into(),
            inputs: BTreeMap::from([(Uuid::from_u128(2), [3; 32])]),
            provider: Uuid::from_u128(3),
            model: "model".into(),
            effort: "low".into(),
            budget: 2,
            audience: BTreeSet::from([Recipient::Person(Uuid::from_u128(3))]),
        }
    }
    #[test]
    fn exact_scope() {
        let s = sample();
        let hash = s.digest().unwrap();
        let mut changed = s.clone();
        changed.inputs.values_mut().next().unwrap()[0] = 4;
        for variant in [
            changed,
            Scope {
                budget: 3,
                ..s.clone()
            },
            Scope {
                model: "next".into(),
                ..s.clone()
            },
            Scope {
                question: "Other".into(),
                ..s.clone()
            },
            Scope {
                revision: "b".repeat(40),
                ..s.clone()
            },
            Scope {
                audience: BTreeSet::from([Recipient::Agent(s.provider)]),
                ..s.clone()
            },
        ] {
            assert_ne!(hash, variant.digest().unwrap());
        }
        assert!(
            Scope {
                audience: BTreeSet::new(),
                ..s
            }
            .digest()
            .is_err()
        );
    }
    #[test]
    fn provider_and_reader_must_retain_every_source() {
        let s = sample();
        let hash = s.digest().unwrap();
        let reader = Recipient::Person(s.provider);
        let provider = Recipient::Provider(s.provider);
        let source = *s.inputs.keys().next().unwrap();
        let mut grants = Grants::from([
            (s.repository, BTreeSet::from([reader, provider])),
            (source, BTreeSet::from([reader])),
        ]);
        assert!(!s.may_send(hash, &grants));
        grants.get_mut(&source).unwrap().insert(provider);
        assert!(s.may_send(hash, &grants));
        grants.get_mut(&s.repository).unwrap().remove(&reader);
        assert!(!s.may_send(hash, &grants));
    }
}

/// Snapshot supplied by the coordinator after checking the owner's right to
/// release *this summary* from every source and the current room membership.
/// None means the membership or authorization could not be established.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseContext {
    pub owner: Uuid,
    pub server: Uuid,
    pub channel: String,
    pub thread: String,
    pub audience: BTreeSet<Recipient>,
    pub policy_generation: u64,
    pub scope_hash: Hash,
}

pub struct SummaryRelease {
    context: ReleaseContext,
    text: String,
}

impl SummaryRelease {
    /// The caller authenticates the human independently of the submitted text.
    pub fn approve(actor: Recipient, context: ReleaseContext, text: String) -> Result<Self> {
        ensure!(
            actor == Recipient::Person(context.owner) && !context.owner.is_nil(),
            "owner confirmation required"
        );
        ensure!(
            !context.server.is_nil()
                && !context.channel.trim().is_empty()
                && !context.thread.trim().is_empty()
                && !context.audience.is_empty()
                && context.policy_generation > 0,
            "missing release context"
        );
        for who in &context.audience {
            let (Recipient::Person(id) | Recipient::Provider(id) | Recipient::Agent(id)) = who;
            ensure!(!id.is_nil(), "unknown recipient");
        }
        ensure!(!text.trim().is_empty(), "empty summary");
        Ok(Self { context, text })
    }

    /// Consume the approved text once. Never accept replacement text, an
    /// entire transcript or the agent's previous session as input here.
    pub fn disclose(self, current: Option<&ReleaseContext>) -> Result<String> {
        ensure!(current == Some(&self.context), "renew summary approval");
        Ok(self.text)
    }
}

#[cfg(test)]
mod disclosure_tests {
    use super::*;
    #[test]
    fn exact_summary_requires_fresh_authorization() {
        let id = Uuid::new_v4();
        let audience = BTreeSet::from([Recipient::Person(Uuid::new_v4())]);
        let context = ReleaseContext {
            owner: id,
            server: Uuid::new_v4(),
            channel: "dev".into(),
            thread: "A".into(),
            audience,
            policy_generation: 1,
            scope_hash: [1; 32],
        };
        let approve = || {
            SummaryRelease::approve(
                Recipient::Person(id),
                context.clone(),
                "Summary only".into(),
            )
            .unwrap()
        };
        assert!(
            SummaryRelease::approve(Recipient::Agent(id), context.clone(), "proposal".into())
                .is_err()
        );
        assert_eq!(approve().disclose(Some(&context)).unwrap(), "Summary only");
        assert!(approve().disclose(None).is_err());
        let mut larger = context.clone();
        larger.audience.insert(Recipient::Person(Uuid::new_v4()));
        for other in [
            larger,
            ReleaseContext {
                thread: "B".into(),
                ..context.clone()
            },
            ReleaseContext {
                policy_generation: 2,
                ..context.clone()
            },
            ReleaseContext {
                scope_hash: [2; 32],
                ..context.clone()
            },
        ] {
            assert!(approve().disclose(Some(&other)).is_err());
        }
    }
}
