//! What Gladsheim provides. Never infer OS or provider permissions.
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Material<'a> {
    pub opening: Opening,
    pub purpose: &'a str,
    pub project_revision: Option<&'a str>,
    pub shared_sources: usize,
    pub instruction: &'static str,
    pub external_access: &'static str,
}
impl<'a> Material<'a> {
    pub fn new(purpose: &'a str, revision: &'a str, count: usize, opening: Opening) -> Self {
        Self {
            opening,
            purpose,
            project_revision: (purpose == "review").then_some(revision),
            shared_sources: count,
            instruction: "read_only",
            external_access: "unknown",
        }
    }
    pub fn summary(&self) -> String {
        let source = match self.project_revision {
            Some(rev) => format!("Git checkout including history · {rev}"),
            None => "No project checkout · opening text in BRIEF.md".into(),
        };
        format!(
            "{source}\n{} shared sources. Read-only instruction. Other client access is unknown.",
            self.shared_sources
        )
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Opening {
    Independent,
    Ordered,
}

impl Opening {
    pub fn planned(ordered: bool) -> Self {
        if ordered {
            Self::Ordered
        } else {
            Self::Independent
        }
    }

    // Determine the opening before any filtering or regrouping for a reader.
    pub(crate) fn recorded(db: &rusqlite::Connection, id: &str) -> rusqlite::Result<Self> {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM round_turns t WHERE t.first_job=j.job)
            FROM jobs j WHERE review=? ORDER BY j.rowid LIMIT 1",
            [id],
            |r| Ok(Self::planned(r.get(0)?)),
        )
    }
}
