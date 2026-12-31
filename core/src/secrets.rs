//! Check only text selected for handover. Never keep matching bytes in a finding.
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Default, Serialize)]
pub struct Scan {
    pub count: usize,
    pub places: Vec<Place>,
    pub committed: bool,
    /// Lines of a test output dropped for their length. Included in `count`.
    #[serde(skip)]
    pub long: usize,
}

#[derive(Clone, Serialize)]
pub struct Place {
    pub file: String,
    pub line: usize,
    pub kind: &'static str,
}

pub fn scan(file: &str, text: &str) -> Scan {
    let mut scan = Scan::default();
    scan.inspect(file, text);
    scan
}

impl Scan {
    pub fn inspect(&mut self, file: &str, text: &str) {
        self.visit(file, text, 1, |_, _| {});
    }

    /// Mask only the display copy. The approval still covers the original.
    pub fn redact(&mut self, file: &str, text: &str) -> String {
        let mut out = String::new();
        let mut last = 0;
        self.visit(file, text, 1, |start, end| {
            out.push_str(&text[last..start]);
            out.push_str("[removed]");
            last = end;
        });
        out.push_str(&text[last..]);
        out
    }

    pub fn field(&mut self, file: &str, field: &mut Value) {
        if let Some(s) = field.as_str() {
            *field = Value::String(self.redact(file, s));
        }
    }

    /// Mask every text in a record, however deep.
    pub fn fields(&mut self, file: &str, value: &mut Value) {
        match value {
            Value::Array(list) => list.iter_mut().for_each(|v| self.fields(file, v)),
            Value::Object(map) => map.values_mut().for_each(|v| self.fields(file, v)),
            _ => self.field(file, value),
        }
    }

    fn visit(&mut self, file: &str, text: &str, first: usize, mut hit: impl FnMut(usize, usize)) {
        let mut pos = 0;
        let mut line = first;
        while pos < text.len() {
            let rest = &text[pos..];
            let b = rest.as_bytes()[0];
            if b == b'\n' {
                line += 1;
            }
            let boundary =
                pos == 0 || !word(text.as_bytes()[pos - 1]) || text[..pos].ends_with(r"\n");
            let found = if b == b'-' && rest.starts_with("-----BEGIN ") {
                private_key(rest).map(|end| ("private key", 0, end))
            } else if boundary && (b.is_ascii_alphabetic() || b == b'_') {
                credential(rest)
            } else {
                None
            };
            if let Some((kind, start, end)) = found {
                self.count += 1;
                if self.places.len() < 5 {
                    self.places.push(Place {
                        file: file.replace(char::is_control, "?"),
                        line,
                        kind,
                    });
                }
                hit(pos + start, pos + end);
                line += rest.as_bytes()[..end]
                    .iter()
                    .filter(|&&b| b == b'\n')
                    .count();
                pos += end;
            } else {
                pos += rest.chars().next().unwrap().len_utf8();
            }
        }
    }

    pub fn notice(&self) -> String {
        // Without a find one line is enough, or nobody reads the warning.
        if self.count == 0 {
            let part = if self.committed {
                " In history only the supplied diff is checked."
            } else {
                ""
            };
            return format!("No known form of a secret found.{part}");
        }
        let places = if self.count == 1 { "place" } else { "places" };
        let mut lines = vec![format!(
            "Warning · possible secrets in {} {places}",
            self.count
        )];
        for p in &self.places {
            lines.push(format!("{}:{} {}", p.file, p.line, p.kind));
        }
        if self.committed {
            lines.push("Only the supplied diff is checked in committed history.".into());
        }
        lines.push("Only known forms are detected, so silence proves nothing.".into());
        lines.join("\n")
    }

    pub(crate) fn assignment(&mut self, plan: &mut Value) -> &Self {
        for key in ["task", "criteria", "scope"] {
            self.field(key, &mut plan[key]);
        }
        let mut hidden = Scan::default();
        hidden.field("instruction", &mut plan["instruction"]);
        // Without a reference the summary lists every choice. Later the task holds the selected one.
        let listed = plan["reference"].as_str().is_none_or(str::is_empty);
        let choices = if listed { &mut *self } else { &mut hidden };
        for choice in plan["choices"]
            .as_object_mut()
            .into_iter()
            .flat_map(|m| m.values_mut())
        {
            if choice.is_object() {
                choices.field("choice", &mut choice["task"]);
            } else {
                choices.field("choice", choice);
            }
        }
        self.commands(plan);
        self
    }

    /// The owner's test and setup arguments, shown in every state of an assignment.
    pub fn commands(&mut self, plan: &mut Value) {
        for command in ["/policy/setup", "/policy/test"] {
            for arg in plan
                .pointer_mut(command)
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                self.field("command", arg);
            }
        }
    }

    pub(crate) fn assignment_preview(&mut self, data: &mut Value) {
        self.assignment(&mut data["plan"]).preview(data);
        Scan::default().field("summary", &mut data["summary"]);
    }

    pub fn preview(&self, data: &mut Value) {
        data["secrets"] = serde_json::json!(self);
        data["secret_notice"] = Value::String(self.notice());
    }

    /// Git emits whole files in the supplied patch. Track both sides of each hunk.
    pub(crate) fn diff(&mut self, patch: &str, scanned: &std::collections::HashSet<&str>) {
        self.committed = true;
        let (mut file, mut old, mut new) = ("diff", 0, 0);
        for line in patch.lines() {
            if line.starts_with("diff --git ") {
                (file, old, new) = ("diff", 0, 0);
            } else if let Some(hunk) = line.strip_prefix("@@ -") {
                let mut numbers = hunk.split([' ', ',']);
                old = numbers.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                new = numbers
                    .find_map(|n| n.strip_prefix('+')?.parse().ok())
                    .unwrap_or(0);
            } else if old == 0 && new == 0 {
                if let Some(path) = line
                    .strip_prefix("--- a/")
                    .or_else(|| line.strip_prefix("+++ b/"))
                {
                    file = path.trim_end();
                }
            } else if let Some(body) = line.strip_prefix('-') {
                self.visit(file, body, old, |_, _| {});
                old += 1;
            } else if let Some(body) = line.strip_prefix(['+', ' ']) {
                if !scanned.contains(file) {
                    self.visit(file, body, new, |_, _| {});
                }
                new += 1;
                old += usize::from(line.starts_with(' '));
            }
        }
    }
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn private_key(s: &str) -> Option<usize> {
    let head = &s[..s.floor_char_boundary(64)];
    let label = head.strip_prefix("-----BEGIN ")?.split_once("-----")?.0;
    if !matches!(
        label,
        "PRIVATE KEY"
            | "RSA PRIVATE KEY"
            | "EC PRIVATE KEY"
            | "DSA PRIVATE KEY"
            | "OPENSSH PRIVATE KEY"
            | "ENCRYPTED PRIVATE KEY"
            | "PGP PRIVATE KEY BLOCK"
    ) {
        return None;
    }
    let close = format!("-----END {label}-----");
    if let Some(i) = s.find(&close) {
        return Some(i + close.len());
    }
    // Someone may only name the header, or the key was cut off. Take what can belong to
    // a key and leave the text behind it.
    let start = "-----BEGIN -----".len() + label.len();
    let mut lines = s[start..].split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    // Escaped, a whole key and the text behind it stand in one line.
    let data = key_data(first);
    // The header can also be one string literal of many, as in `"-----BEGIN KEY-----\n" +`.
    let behind = first[data..].replace("\\n", "").replace("\\r", "");
    if behind.contains(char::is_alphanumeric) {
        return Some(start + data);
    }
    let rest = lines
        .take_while(|line| key_line(line))
        .map(str::len)
        .sum::<usize>();
    // A row that was cut off can be short and have text behind it.
    let row = s[start..].trim_start_matches(|c: char| c.is_whitespace() || c == '\\');
    let cut = row.bytes().take_while(|b| key_byte(*b)).count();
    let cut = if cut < 12 {
        0
    } else {
        s.len() - start - row.len() + cut
    };
    Some(start + cut.max(first.len() + rest))
}

fn key_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')
}

/// Where the key data of a line ends, whatever stands before it. 0 if there is none.
fn key_data(line: &str) -> usize {
    let bytes = line.as_bytes();
    let (mut end, mut run) = (0, 0);
    for (i, b) in bytes.iter().enumerate() {
        run = if key_byte(*b) { run + 1 } else { 0 };
        if run >= 40 {
            end = i + 1;
        }
    }
    if end > 0 {
        // The last row of a key is shorter.
        end += bytes[end..]
            .iter()
            .take_while(|b| key_byte(**b) || **b == b'\\')
            .count();
    }
    end
}

/// Whether a line can stand inside a key block.
fn key_line(line: &str) -> bool {
    let text = line.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '>' | '|' | '-' | '"' | '\'' | ',' | ';' | '+' | '(' | ')'
            )
    });
    let key = |s: &str| s.bytes().all(|b| key_byte(b) || b == b'\\');
    // Logs and listings put a number or a time before each line.
    let row = text.trim_start_matches(|c: char| {
        c.is_ascii_digit() || c.is_whitespace() || matches!(c, '|' | ':')
    });
    let last = text.split_whitespace().next_back().unwrap_or_default();
    key_data(line) > 0
        || key(row)
        || key(last) && (last.len() >= 16 || last.ends_with('='))
        || ["Proc-Type:", "DEK-Info:", "Version:", "Comment:"]
            .iter()
            .any(|field| text.contains(field))
}

fn placeholder(s: &str) -> bool {
    let lower = s[..s.floor_char_boundary(64)].to_ascii_lowercase();
    lower.starts_with(['$', '<', '{', '['])
        || lower.starts_with("/^")
        || [
            "example",
            "changeme",
            "your_",
            "your-",
            "process.env.",
            "env.",
            "os.environ",
            "std::env",
            "getenv",
            "system.getenv",
        ]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
        || s.bytes()
            .all(|b| matches!(b, b'x' | b'X' | b'*' | b'-' | b'_'))
        || lower.contains("xxxxxxxx")
        || matches!(
            lower.as_str(),
            "pass" | "password" | "secret" | "token" | "redacted"
        )
}

fn random(s: &str) -> bool {
    if !(12..=512).contains(&s.len())
        || placeholder(s)
        || (matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || !s.is_ascii()
        || s.contains(['(', ')', '$', '{', '}', ' '])
    {
        return false;
    }
    let letters = s.bytes().any(|b| b.is_ascii_alphabetic());
    let digits = s.bytes().any(|b| b.is_ascii_digit());
    let mixed =
        s.bytes().any(|b| b.is_ascii_lowercase()) && s.bytes().any(|b| b.is_ascii_uppercase());
    letters && (digits || (mixed && s.len() >= 20))
}

/// An unquoted value in code is mostly a name such as `config.botToken` or `self.keys[key1`.
fn expression(s: &str) -> bool {
    !s.bytes().any(|b| b.is_ascii_digit())
        || s.contains('[')
        // Only a lowercase name such as `response2_token`. `Hunter2Secret` can be a password.
        || (s.contains('_')
            && s.bytes().all(|b| word(b) && !b.is_ascii_uppercase())
            && credential_name(s))
        || (s.contains('.')
            && s.split('.').all(|part| {
                part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && part.bytes().all(word)
            }))
}

fn token(s: &str) -> Option<(&'static str, usize)> {
    let (kind, prefix, min) = match s.as_bytes().first()? {
        b'g' if s.starts_with("github_pat_") => ("GitHub", 11, 40),
        b'g' if ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
            .iter()
            .any(|p| s.starts_with(p)) =>
        {
            ("GitHub", 4, 30)
        }
        b'g' if s.starts_with("glpat-") => ("GitLab", 6, 20),
        b'x' if ["xoxb-", "xoxp-", "xoxa-", "xoxs-", "xoxr-"]
            .iter()
            .any(|p| s.starts_with(p)) =>
        {
            ("Slack", 5, 20)
        }
        b's' if s.starts_with("sk-ant-") => ("Anthropic", 7, 24),
        b's' if s.starts_with("sk-proj-") => ("OpenAI", 8, 24),
        b's' if s.starts_with("sk-") => ("OpenAI", 3, 32),
        b's' | b'r'
            if ["sk_live_", "rk_live_", "sk_test_", "rk_test_"]
                .iter()
                .any(|p| s.starts_with(p)) =>
        {
            ("Stripe", 8, 20)
        }
        b'A' if s.starts_with("AKIA") || s.starts_with("ASIA") => ("AWS", 4, 16),
        b'A' if s.starts_with("AIza") => ("Google", 4, 35),
        b'm' if s.starts_with("mmpat-") || s.starts_with("mmpat_") => ("Mattermost", 6, 20),
        b'e' if s.starts_with("eyJ") => {
            let mut end = 0;
            for (i, min) in [8, 6, 12].into_iter().enumerate() {
                if i > 0 {
                    s[end..].strip_prefix('.')?;
                    end += 1;
                }
                let n = s[end..]
                    .bytes()
                    .take(16385)
                    .take_while(|&b| word(b) || b == b'-')
                    .count();
                if !(min..=16384).contains(&n) {
                    return None;
                }
                end += n;
            }
            return Some(("JWT", end));
        }
        _ => return None,
    };
    let n = s[prefix..]
        .bytes()
        .take(1025)
        .take_while(|&b| word(b) || b == b'-')
        .count();
    let body = &s[prefix..prefix + n];
    if n < min
        || n > 1024
        || placeholder(body)
        || (kind == "AWS"
            && (n != 16
                || !body
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())))
        || (kind == "Google" && n != 35)
    {
        return None;
    }
    Some((kind, prefix + n))
}

fn credential_name(name: &str) -> bool {
    let key = name.rsplit(['-', '_']).next().unwrap();
    if key.eq_ignore_ascii_case("key") {
        let name = name.to_ascii_lowercase();
        return ["api_key", "api-key", "access_key", "secret_key"]
            .iter()
            .any(|k| name.ends_with(k));
    }
    key.ends_with("Token")
        || key.ends_with("Secret")
        || [
            "password", "passwd", "pass", "pwd", "secret", "token", "apikey",
        ]
        .iter()
        .any(|k| key.eq_ignore_ascii_case(k))
}

fn credential(s: &str) -> Option<(&'static str, usize, usize)> {
    if let Some((kind, end)) = token(s) {
        return Some((kind, 0, end));
    }
    let n = s
        .bytes()
        .take(65)
        .take_while(|&b| word(b) || b == b'-')
        .count();
    if n > 64 {
        return None;
    }
    if let Some(url) = s[n..].strip_prefix("://") {
        let authority = url.split(['/', '?', '#', ' ', '\t', '\r', '\n']).next()?;
        let (user, host) = authority.rsplit_once('@')?;
        let (login, password) = user.split_once(':')?;
        // A provider token can stand in for the user name, as in `token:x-oauth-basic`.
        if let Some((kind, _)) = token(login) {
            return Some((kind, n + 3, n + 3 + user.len()));
        }
        // `postgres:postgres@localhost` is a sample, not a secret.
        if !host.is_empty() && !password.is_empty() && login != password && !placeholder(password) {
            let end = n + 3 + user.len();
            return Some(("URL password", end - password.len(), end));
        }
    }
    let name = &s[..n];
    if !credential_name(name) {
        return None;
    }
    let name = name.to_ascii_lowercase();
    let trim = |c| matches!(c, ' ' | '\t');
    let after = s[n..]
        .strip_prefix(r#"\""#)
        .unwrap_or(&s[n..])
        .trim_start_matches(['\'', '"'])
        .trim_start_matches(trim);
    let literal = after.strip_prefix(['=', ':'])?.trim_start_matches(trim);
    let literal = literal
        .strip_prefix(r#"\""#)
        .map_or(literal, |_| &literal[1..]);
    let quote = literal.chars().next().filter(|c| matches!(c, '\'' | '"'));
    let value = &literal[usize::from(quote.is_some())..];
    let start = s.len() - value.len();
    let raw = value[..value.floor_char_boundary(513)]
        .split(|c| match quote {
            Some(q) => c == q || matches!(c, '\n' | '\r'),
            None => matches!(
                c,
                '\'' | '"' | ' ' | '\t' | '\n' | '\r' | ',' | ';' | ')' | ']' | '}' | '\\'
            ),
        })
        .next()?
        .trim_end_matches('\\');
    if let Some((kind, len)) = token(value) {
        return Some((kind, start, start + len));
    }
    if !random(raw) || (quote.is_none() && expression(raw)) {
        return None;
    }
    let kind = if matches!(
        name.as_str(),
        "mm_token" | "mattermost_token" | "mattermost_access_token"
    ) && raw.len() == 26
    {
        "Mattermost"
    } else {
        "literal credential"
    };
    Some((kind, start, start + raw.len()))
}

/// The text behind a key that was cut off. Other lines can stand between its rows.
fn without_key(text: &str) -> String {
    let mut inside = true;
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        // A logger can put its own words before and behind the row.
        let row = line.split_whitespace().any(|word| {
            let word = word.trim_matches(|c| matches!(c, '"' | '\'' | ',' | ';'));
            let mixed = word.bytes().any(|b| b.is_ascii_uppercase())
                && word.bytes().any(|b| b.is_ascii_lowercase());
            (word.len() >= 16 && mixed || word.len() >= 4 && word.ends_with('='))
                && word.bytes().all(|b| key_byte(b) || b == b'\\')
        });
        inside = row || inside && key_line(line);
        if !inside {
            out += line;
        }
    }
    out
}

/// Check complete lines before keeping the tail. A cut must never reveal a token suffix.
pub(crate) fn test_tail(log: impl std::io::Read) -> std::io::Result<(String, Scan)> {
    use std::io::{BufRead, BufReader, Read};
    let mut reader = BufReader::new(log);
    let mut scan = Scan::default();
    let mut tail = String::new();
    let mut buf = Vec::new();
    // Lines behind a key's first one. They all belong to it once its last one follows.
    let mut key: Option<String> = None;
    loop {
        buf.clear();
        let n = (&mut reader).take(65536).read_until(b'\n', &mut buf)?;
        let long = n == 65536 && !buf.ends_with(b"\n");
        if long {
            reader.skip_until(b'\n')?;
        }
        let line = String::from_utf8_lossy(&buf);
        let begins = line
            .match_indices("-----BEGIN ")
            .any(|(i, _)| private_key(&line[i..]).is_some() && !line[i..].contains("-----END "));
        if let Some(mut held) = key.take() {
            let end = line.split_once("-----END ").map(|(_, label)| label);
            if end.is_some_and(|label| label.contains("PRIVATE KEY")) {
                continue;
            }
            if n > 0 && !begins {
                if held.len() > 65536 {
                    tail.push_str(&scan.redact("test", &without_key(&held)));
                    held.clear();
                    if tail.len() > 16000 {
                        tail.drain(..tail.ceil_char_boundary(tail.len() - 8000));
                    }
                }
                if long {
                    scan.count += 1;
                }
                held.push_str(if long { "[removed]\n" } else { &line });
                key = Some(held);
                continue;
            }
            tail.push_str(&scan.redact("test", &without_key(&held)));
        }
        if n == 0 {
            break;
        }
        if long {
            tail.push_str("[removed]\n");
            scan.count += 1;
            scan.long += usize::from(!begins && self::scan("test", &line).count == 0);
        } else {
            tail.push_str(&scan.redact("test", &line));
            if begins {
                tail.push('\n');
            }
        }
        key = begins.then(String::new);
        if tail.len() > 16000 {
            tail.drain(..tail.ceil_char_boundary(tail.len() - 8000));
        }
    }
    tail.drain(..tail.ceil_char_boundary(tail.len().saturating_sub(8000)));
    Ok((tail, scan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaped_newline_before_token() {
        let text = format!(r"line\nghp_{}", "Ab7k".repeat(9));
        assert_eq!(Scan::default().redact("input", &text), r"line\n[removed]");
    }

    #[test]
    fn credential_names() {
        for name in ["accessToken", "clientSecret", "DB_PASS", "_authToken"] {
            let text = format!("{name}={}", "Ab7k".repeat(5));
            assert_eq!(
                Scan::default().redact("input", &text),
                format!("{name}=[removed]")
            );
        }
    }

    #[test]
    fn passwords_that_end_like_a_name_are_removed() {
        for value in ["Hunter2BigSecret", "My5uperLongToken"] {
            assert_eq!(
                Scan::default().redact("input", &format!("password={value}")),
                "password=[removed]"
            );
        }
    }

    #[test]
    fn computed_credentials_are_quiet() {
        for code in [
            "response2_token = compute()",
            "token = response2_token = compute()",
            "token = response2_token",
        ] {
            assert_eq!(scan("input", code).count, 0, "{code}");
        }
    }

    #[test]
    fn known_forms_and_near_misses() {
        let sample = "Ab7k".repeat(12);
        for (prefix, length, kind) in [
            ("ghp_", 36, "GitHub"),
            ("github_pat_", 42, "GitHub"),
            ("glpat-", 20, "GitLab"),
            ("xoxb-", 36, "Slack"),
            ("sk-", 48, "OpenAI"),
            ("sk-proj-", 40, "OpenAI"),
            ("sk-ant-api03-", 40, "Anthropic"),
            ("AKIA", 16, "AWS"),
            ("AIza", 35, "Google"),
            ("sk_live_", 24, "Stripe"),
            ("mmpat_", 26, "Mattermost"),
            ("MATTERMOST_TOKEN=", 26, "Mattermost"),
            ("api_key: ", 20, "literal credential"),
            ("TOKEN=", 20, "literal credential"),
            ("password = \"", 16, "literal credential"),
        ] {
            let body = if kind == "AWS" {
                sample[..length].to_uppercase()
            } else {
                sample[..length].into()
            };
            let text = format!("ö\n{prefix}{body}\"");
            let mut found = Scan::default();
            let clean = found.redact("file", &text);
            assert_eq!(found.count, 1, "{kind}");
            assert_eq!(found.places[0].kind, kind);
            assert_eq!(found.places[0].line, 2);
            assert!(clean.contains("[removed]") && !clean.contains(&body));
            assert!(!serde_json::to_string(&found).unwrap().contains(&body[..6]));
            assert_eq!(scan("file", &format!("{prefix}Ab7")).count, 0, "{kind}");
        }
        let block = |label| format!("-----BEGIN {label}-----\n{sample}\n-----END {label}-----");
        for (value, miss, kind) in [
            (block("RSA PRIVATE KEY"), block("PUBLIC KEY"), "private key"),
            (
                format!("eyJ{}.eyJ{sample}.{sample}", &sample[..10]),
                format!("eyJ{sample}.{sample}"),
                "JWT",
            ),
            (
                format!("https://user:{sample}@example.invalid/path"),
                format!("https://{sample}@example.invalid/path"),
                "URL password",
            ),
        ] {
            let mut found = Scan::default();
            assert!(!found.redact("input", &value).contains(&sample));
            assert_eq!(found.places[0].kind, kind);
            assert_eq!(scan("input", &miss).count, 0);
        }
    }

    #[test]
    fn a_key_without_an_end_leaves_the_text_behind_it() {
        let begin = "-----BEGIN PRIVATE KEY-----";
        let row = "Ab7k".repeat(16);
        let clean = |text: &str| Scan::default().redact("input", text);
        assert_eq!(
            clean(&format!(
                "It looks for `{begin}` in line 3.\n\nMore text.\n"
            )),
            "It looks for `[removed]` in line 3.\n\nMore text.\n"
        );
        for key in [
            format!("{begin}\n{row}\n{row}\nAb7k==\n"),
            format!("{begin}\nProc-Type: 4,ENCRYPTED\n\n{row}\n"),
            format!("{begin}\n12 | {row}\n13 | {row}\n"),
            format!("{begin}\n12 | {row}\n13 | Ab7kAb7kAb7kAb7kAb7kAb7k\n"),
            format!("{begin}\n12:00:01 log {row}\n12:00:01 log Ab7kAb7k==\n"),
            format!("{begin}\\n{row}\\n{row}\\nAb7k==\\n"),
            format!("{begin}\nMIIEvQIBADAN"),
            format!("{begin}\\n{row}\\n\" +\n  \"{row}\\n\" +\n  \"Ab7kAb7k==\\n\";\n"),
            format!("{begin}\\n\" +\n  \"{row}\\n\" +\n  \"Ab7kAb7k==\\n\";\n"),
        ] {
            let text = clean(&format!("a {key}\", then two more words.\nLast"));
            assert!(!text.contains("Ab7k") && !text.contains("MIIE"), "{text}");
            assert!(text.ends_with("Last"), "{text}");
        }
        let log = format!("{begin}\n{row}\n{row}\nerror: 3 tests failed\n");
        let (tail, scan) = test_tail(log.as_bytes()).unwrap();
        assert_eq!(scan.count, 1);
        assert!(
            !tail.contains("Ab7k") && tail.ends_with("error: 3 tests failed\n"),
            "{tail}"
        );
        let log = format!(
            "{begin}\n1 | {row}\n2 | Ab7kAb7kAb7kAb7kAb7kAb7k\n3 | -----END PRIVATE KEY-----\nok\n"
        );
        let (tail, _) = test_tail(log.as_bytes()).unwrap();
        assert!(!tail.contains("Ab7k") && tail.ends_with("ok\n"), "{tail}");
        // Whatever a log puts before each line, the last line of a key covers all of it.
        let at = "12:00:01 app[7]:";
        let head = format!("{at} {begin}\n{at} Proc-Type: 4,ENCRYPTED\n{at}\n{at} {row}\n");
        let log = format!("{head}{at} Ab7k\n{at} -----END PRIVATE KEY-----\n{at} ok\n");
        let (tail, _) = test_tail(log.as_bytes()).unwrap();
        assert!(
            !tail.contains("Ab7k") && tail.ends_with(&format!("{at} ok\n")),
            "{tail}"
        );
        // Without it the rows go and the text between them stays.
        let log = format!(
            "{head}{at} 2 tests failed\n{at} {row}\n{at} other\n{at} {row} [stderr]\n{at} Ab7kAb7k=\n"
        );
        let (tail, _) = test_tail(log.as_bytes()).unwrap();
        assert!(
            !tail.contains("Ab7k") && tail.contains("2 tests failed\n"),
            "{tail}"
        );
        // Other output between the lines of a key does not end it, however long.
        let log = format!(
            "{head}{}{at} {row}\n{at} -----END PRIVATE KEY-----\n{at} ok\n",
            format!("{at} still running\n").repeat(6000)
        );
        let (tail, _) = test_tail(log.as_bytes()).unwrap();
        assert!(
            !tail.contains("Ab7k") && tail.ends_with(&format!("{at} ok\n")),
            "{tail}"
        );
    }

    #[test]
    fn a_token_as_the_url_user_is_masked() {
        let token = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8sT1vW4xY7zA0bC3dE6");
        let text = Scan::default().redact(
            "log",
            &format!("https://{token}:x-oauth-basic@github.com/org/repo.git"),
        );
        assert!(!text.contains(&token));
        assert!(text.ends_with("@github.com/org/repo.git"));
    }

    #[test]
    fn placeholders_lookups_and_commits_are_quiet() {
        for value in [
            "changeme",
            "<token>",
            "${TOKEN}",
            "xxx",
            "example",
            "example123456789",
            "os.getenv('TOKEN')",
            "process.env.SERVICE_TOKEN_01",
            "$ENV{ACCESS_TOKEN}",
            "slackConfig.botTokenOfThisPlatform",
            "self.tokens[index1]",
            "authorization[7:]",
            "/^swpg_[A-Za-z0-9_-]{16,256}$/",
            "postgres://demo:demo@localhost/db",
            "http://user:pass@host",
            "x\\nSERVICE_VERSION=0.9.1",
            "sk-ant-api03-xxxxxxxxxxxxxxxxxxxxxxxxxxxx",
            &"ab12".repeat(10),
            &"ab12".repeat(16),
        ] {
            assert_eq!(scan("input", &format!("TOKEN={value}")).count, 0);
        }
    }

    #[test]
    fn only_five_locations_but_every_value_is_removed() {
        let token = ["gl", "pat-", &"dX9r".repeat(5)].concat();
        let data = format!("ü{token}\n").repeat(11);
        let mut scan = Scan::default();
        assert_eq!(scan.redact("input", &data), "ü[removed]\n".repeat(11));
        assert_eq!((scan.count, scan.places.len()), (11, 5));
        assert_eq!(scan.places[4].line, 5);
        let bytes = format!("{token}\n{}", "ö".repeat(3990));
        let (tail, scan) = test_tail(bytes.as_bytes()).unwrap();
        assert!(tail.len() <= 8000 && !tail.contains("dX9r"));
        assert_eq!(scan.count, 1);
        let key = "PRIVATE KEY";
        let bytes = format!(
            "-----BEGIN {key}-----\n{}\n-----END {key}-----\nlast\n",
            "x".repeat(30000)
        );
        let (tail, scan) = test_tail(bytes.as_bytes()).unwrap();
        assert_eq!(scan.count, 1);
        assert!(tail.ends_with("last\n") && !tail.contains("xxx"));
        let bytes = format!("a{}{token}\nlast\n", "ü".repeat(33000));
        let (tail, scan) = test_tail(bytes.as_bytes()).unwrap();
        assert_eq!(scan.count, 1);
        assert_eq!(tail, "[removed]\nlast\n");
        assert_eq!(scan.long, 1);
        let bytes = format!("{token}{}\nlast\n", "ü".repeat(33000));
        let (tail, scan) = test_tail(bytes.as_bytes()).unwrap();
        assert_eq!((scan.count, scan.long), (1, 0));
        assert_eq!(tail, "[removed]\nlast\n");
    }

    #[test]
    fn a_draft_counts_the_choices_it_lists() {
        let token = format!("ghp_{}", "Ab7k".repeat(9));
        for (reference, task, count) in [("", "", 1), ("p1", token.as_str(), 1)] {
            let mut data = serde_json::json!({"summary":"","plan":{"reference":reference,"task":task,
                "choices":{"p1":{"task":token},"p2":{"task":"plain"}}}});
            Scan::default().assignment_preview(&mut data);
            assert_eq!(data["secrets"]["count"], count, "{reference}");
            assert!(!data.to_string().contains(&token));
        }
    }
}
