//! Import explicit text from a user-selected JSONL record. No session discovery.
use super::*;

#[derive(clap::Args)]
pub struct Selection {
    #[arg(value_parser=["claude","codex","atuin"])]
    provider: String,
    /// Local JSONL file or Atuin session identifier.
    source: String,
    /// One-based physical JSONL record, or Atuin message.
    record: usize,
    #[arg(long, default_value_t = 1)]
    block: usize,
    /// One-based inclusive lines within the text block.
    #[arg(long)]
    lines: String,
    #[arg(long)]
    approve: Option<String>,
    /// Original line numbers or ranges to remove, e.g. 3,6-8.
    #[arg(long, default_value = "")]
    omit: String,
}
fn text<'a>(provider: &str, item: &'a Value, block: usize) -> Result<&'a str> {
    let msg = match provider {
        "claude" if item["type"] == "user" || item["type"] == "assistant" => &item["message"],
        "codex" if item["type"] == "response_item" && item["payload"]["type"] == "message" => {
            &item["payload"]
        }
        _ => bail!("choose a message record"),
    };
    ensure!(
        matches!(msg["role"].as_str(), Some("user" | "assistant")),
        "only user and assistant messages"
    );
    if provider == "claude"
        && block == 1
        && let Some(s) = msg["content"].as_str()
    {
        return Ok(s);
    }
    let part = &msg["content"][block - 1];
    ensure!(
        if provider == "claude" {
            part["type"] == "text"
        } else {
            part["type"] == "input_text" || part["type"] == "output_text"
        },
        "only ordinary text blocks"
    );
    part["text"].as_str().context("missing text")
}
impl Selection {
    pub fn read(&self) -> Result<(String, String)> {
        ensure!(
            env::var_os("GLADSHEIM_JOB").is_none(),
            "requires owner context"
        );
        ensure!(
            self.record > 0 && self.block > 0,
            "record and block start at one"
        );
        let (question, origin) = if self.provider == "atuin" {
            native::excerpt(&self.source, self.record, self.block, &self.lines)?
        } else {
            let path = Path::new(&self.source);
            let meta = path.symlink_metadata()?;
            ensure!(
                meta.is_file() && meta.len() <= 64 * 1024 * 1024,
                "choose a regular JSONL file up to 64 MiB"
            );
            let line = BufReader::new(fs::File::open(path)?)
                .lines()
                .nth(self.record - 1)
                .context("record missing")??;
            let item: Value = serde_json::from_str(&line)?;
            let s = text(&self.provider, &item, self.block)?;
            let (a, b) = self.lines.split_once('-').context("use first-last")?;
            let (a, b) = (a.parse::<usize>()?, b.parse::<usize>()?);
            ensure!(a > 0 && a <= b && b <= s.lines().count(), "bad range");
            (
                s.lines()
                    .skip(a - 1)
                    .take(b - a + 1)
                    .collect::<Vec<_>>()
                    .join("\n"),
                (if self.provider == "codex" {
                    "Codex"
                } else {
                    "Claude Code"
                })
                .to_owned(),
            )
        };
        let question = omit(&question, &self.lines, &self.omit)?;
        ensure!(
            !question
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
            "select plain text without control characters"
        );
        ensure!(
            !question.trim().is_empty() && question.len() <= 65536,
            "select 1 to 65536 bytes"
        );
        Ok((question, origin))
    }
    pub fn run(self, home: &Path) -> Result<Value> {
        let (question, origin) = self.read()?;
        let sha = rounds::digest(&json!([
            self.provider,
            self.source,
            self.record,
            self.block,
            self.lines,
            self.omit,
            origin,
            question
        ]))?;
        let Some(token) = self.approve else {
            return Ok(
                json!({"preview":question,"approve":sha,"destination":"manual topic","recipients":["A","B"],"prior_context":origin}),
            );
        };
        ensure!(token == sha, "changed excerpt. Preview again");
        call(
            home,
            Action::Topic {
                brief: question.clone(),
                question,
                root: env::var_os("GLADSHEIM_WORK")
                    .map(PathBuf::from)
                    .map(fs::canonicalize)
                    .transpose()?,
                budget: 4,
                seconds: 3600,
                setup: Some(Box::new(gladsheim_core::meeting::Setup {
                    prior_context: Some(origin),
                    ..Default::default()
                })),
            },
        )
    }
}

pub fn read(
    provider: &str,
    source: String,
    record: usize,
    block: usize,
    lines: String,
    omit: String,
) -> Result<(String, String)> {
    Selection {
        provider: provider.into(),
        source,
        record,
        block,
        lines,
        omit,
        approve: None,
    }
    .read()
}

fn omit(text: &str, lines: &str, omit: &str) -> Result<String> {
    if omit.trim().is_empty() {
        return Ok(text.into());
    }
    let (a, b) = lines.split_once('-').context("Expected first-last")?;
    let (a, b) = (a.parse::<usize>()?, b.parse::<usize>()?);
    let mut keep = vec![true; b - a + 1];
    for part in omit.split(',') {
        let item = part.trim();
        let (first, last) = item.split_once('-').unwrap_or((item, item));
        let (i, j) = (first.parse::<usize>()?, last.parse::<usize>()?);
        ensure!(
            i >= a && j <= b && i <= j,
            "omitted lines outside selected range"
        );
        keep[i - a..=j - a].fill(false);
    }
    Ok(text
        .split('\n')
        .zip(keep)
        .filter_map(|(line, yes)| yes.then_some(line))
        .collect::<Vec<_>>()
        .join("\n"))
}
