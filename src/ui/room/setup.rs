//! All edits stay in the composer until the owner sends the message.
use super::*;
use crate::presets::Config;
use gladsheim_core::meeting::{Role, Setup, Source};
use gladsheim_core::participants::SEATS;
use gladsheim_core::secrets::Scan;

pub(super) fn ranged(text: &str) -> (String, Option<String>) {
    match text.split_once("..") {
        Some((base, rev)) => (rev.trim().to_owned(), Some(base.trim().to_owned())),
        None => (text.to_owned(), None),
    }
}

fn preview_revision(repo: &Path, input: &str, scan: &mut Scan) -> Result<String> {
    let (revision, base) = ranged(input);
    let sha = gladsheim_core::resolve_commit(repo, &revision)?;
    scan.committed = true;
    if let Some(base) = base {
        let fork = scan.review(repo, &base, &sha)?;
        return Ok(format!("{sha}\nBase · {fork}"));
    }
    Ok(sha)
}

#[test]
fn context_resolves_both_ends_of_a_range() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let repo = dir.path();
    let git = |args: &[&str]| -> Result<()> {
        ensure!(
            std::process::Command::new("git")
                .current_dir(repo)
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgSign=false"
                ])
                .args(args)
                .status()?
                .success(),
            "git failed"
        );
        Ok(())
    };
    git(&["init", "-q"])?;
    git(&["commit", "--allow-empty", "-qm", "base"])?;
    let base = gladsheim_core::resolve_commit(repo, "HEAD")?;
    git(&["commit", "--allow-empty", "-qm", "empty"])?;
    assert!(
        preview_revision(repo, "HEAD^..HEAD", &mut Scan::default())
            .unwrap_err()
            .to_string()
            .contains("Nothing changed")
    );
    let token = ["gl", "pat-", &"pL9a".repeat(5)].concat();
    std::fs::write(repo.join("file"), format!("changed\n{token}"))?;
    git(&["add", "file"])?;
    git(&["commit", "-qm", "change"])?;
    let head = gladsheim_core::resolve_commit(repo, "HEAD")?;
    let mut scan = Scan::default();
    let preview = preview_revision(repo, "HEAD~2 .. HEAD", &mut scan)?;
    assert!(scan.notice().contains("file:2 GitLab"));
    assert!(!scan.notice().contains(&token));
    assert!(preview.contains(&base) && preview.contains(&head));
    Ok(())
}

#[derive(Clone, PartialEq)]
pub(super) struct Check {
    pub target: usize,
    pub original: bool,
    pub names: Vec<String>,
    pub profiles: Vec<String>,
}

pub(super) struct Editor<'a> {
    pub view: &'a Value,
    pub mentions: bool,
    pub inline_enter: bool,
    pub notebook: bool,
    pub home: &'a Path,
    pub config: &'a mut Config,
    pub target: Option<repositories::Target>,
    pub plan: Setup,
    pub count: usize,
    pub flexible_group: bool,
    pub jobs: &'a [Value],
    pub editable: bool,
    pub recipient: Option<&'a str>,
    pub step: Option<&'a decide::Mode>,
    pub quote: Option<&'a str>,
    pub check: Option<Check>,
    pub native: bool,
    pub purpose: &'a str,
    pub git_chat: bool,
    pub test: bool,
    pub together: bool,
    pub keep_draft: bool,
    pub revision: Option<&'a str>,
    /// The profile of the session a resume continues.
    pub session: Option<String>,
}

fn print(screen: Screen) -> Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(screen.finish().as_bytes())?;
    out.flush()?;
    Ok(())
}
fn key() -> Result<Option<KeyCode>> {
    Ok(match event::read()? {
        Event::Key(k) if k.kind == KeyEventKind::Press => Some(k.code),
        _ => None,
    })
}
fn panel(title: &str) -> Result<(Screen, usize, usize, usize)> {
    let (w, h) = terminal::size()?;
    let width = usize::from(w.saturating_sub(8)).clamp(1, 98);
    let x = usize::from(w).saturating_sub(width + 4) / 2;
    let height = usize::from(h);
    let mut screen = Screen::new(w, h, env::var_os("NO_COLOR").is_none(), false);
    screen.panel(x, 0, width + 4, height, title);
    Ok((screen, x + 2, width, height))
}
pub(super) fn pick_guide(config: &Config) -> Result<Option<Setup>> {
    let guides: Vec<_> = config
        .templates
        .iter()
        .filter(|t| !t.guide.is_empty())
        .collect();
    let choices = guides
        .iter()
        .map(|t| (t.name.clone(), t.guide.join("  ·  ")))
        .collect();
    choose(
        "Moderator   ·   choose questions, keep current roles",
        choices,
    )?
    .map(|i| config.resolve(&guides[i].name))
    .transpose()
}

pub(super) fn choose(title: &str, items: Vec<(String, String)>) -> Result<Option<usize>> {
    choose_at(title, items, 0)
}
pub(super) fn choose_at(
    title: &str,
    items: Vec<(String, String)>,
    start_at: usize,
) -> Result<Option<usize>> {
    ensure!(!items.is_empty(), "Nothing to choose");
    let mut cursor = start_at.min(items.len() - 1);
    loop {
        let (mut screen, x, w, h) = panel(title)?;
        let size = h.saturating_sub(10).max(1).min(items.len());
        let start = cursor / size * size;
        for (i, (name, _)) in items.iter().enumerate().skip(start).take(size) {
            screen.put(
                x,
                2 + i - start,
                w,
                &format!("{} {name}", if i == cursor { ">" } else { " " }),
                if i == cursor { ACTIVE } else { "" },
            );
        }
        for (i, line) in wrap(&items[cursor].1, w).iter().take(4).enumerate() {
            screen.put(x, 3 + size + i, w, line, GOLD);
        }
        screen.put(
            x,
            h.saturating_sub(2),
            w,
            "Up/Down choose    Enter use    Esc back",
            ACCENT,
        );
        print(screen)?;
        match key()? {
            Some(KeyCode::Up | KeyCode::BackTab) => {
                cursor = (cursor + items.len() - 1) % items.len()
            }
            Some(KeyCode::Down | KeyCode::Tab) => cursor = (cursor + 1) % items.len(),
            Some(KeyCode::Esc) => return Ok(None),
            Some(KeyCode::Enter) => return Ok(Some(cursor)),
            _ => (),
        }
    }
}

/// Type to narrow the list. Enter runs only a marked row. Up, Down or a click
/// mark one; a filter marks its single match only where `opens` says that it
/// leads to a view or menu. Stray typing can never reveal, pause or reorder.
pub(super) fn filter(title: &str, items: &[String], opens: &[bool]) -> Result<Option<usize>> {
    let mut text = String::new();
    let mut cursor = None::<usize>;
    loop {
        let needle = text.to_lowercase();
        let found: Vec<usize> = (0..items.len())
            .filter(|&i| items[i].to_lowercase().contains(&needle))
            .collect();
        let n = found.len();
        let (mut screen, x, w, h) = panel(title)?;
        let size = h.saturating_sub(8).max(1);
        let start = cursor.map_or(0, |c| c / size * size);
        let only = cursor.is_none() && n == 1 && !text.is_empty() && opens[found[0]];
        let marked = if only { Some(0) } else { cursor };
        screen.put(x, 2, w, &format!("› {text}_"), BLUE);
        for (row, &i) in found.iter().enumerate().skip(start).take(size) {
            // The marker shows without colour too.
            let (mark, style) = if marked == Some(row) {
                (">", ACTIVE)
            } else {
                (" ", "")
            };
            screen.put(
                x,
                4 + row - start,
                w,
                &format!("{mark} {}", items[i]),
                style,
            );
        }
        if n == 0 {
            screen.put(x, 4, w, "No action here matches.", GOLD);
        } else if n > start + size {
            screen.put(x, h.saturating_sub(3), w, "More below", GOLD);
        } else if only {
            screen.put(
                x,
                h.saturating_sub(3),
                w,
                "Only match: Enter opens it",
                GOLD,
            );
        }
        screen.put(
            x,
            h.saturating_sub(2),
            w,
            "Type to filter    Up/Down mark    Enter run marked    Esc back",
            ACCENT,
        );
        print(screen)?;
        match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::Esc => return Ok(None),
                KeyCode::Enter => {
                    if let Some(c) = marked {
                        return Ok(Some(found[c]));
                    }
                }
                KeyCode::Down | KeyCode::Tab if n > 0 => {
                    cursor = Some(cursor.map_or(0, |c| (c + 1) % n))
                }
                KeyCode::Up | KeyCode::BackTab if n > 0 => {
                    cursor = Some(cursor.map_or(n - 1, |c| (c + n - 1) % n))
                }
                KeyCode::Backspace => {
                    text.pop();
                    cursor = None;
                }
                KeyCode::Char(c)
                    if k.modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    // Ctrl+P closes what it opened.
                    if c == 'p' {
                        return Ok(None);
                    }
                }
                KeyCode::Char(c) if text.chars().count() < 40 && !c.is_control() => {
                    text.push(c);
                    cursor = None;
                }
                _ => (),
            },
            // The first click marks a row, a second click on it runs it.
            Event::Mouse(m)
                if m.kind == MouseEventKind::Down(MouseButton::Left)
                    && (x..x + w).contains(&usize::from(m.column)) =>
            {
                let row = usize::from(m.row).wrapping_sub(4);
                if row < size && start + row < n {
                    if cursor == Some(start + row) {
                        return Ok(Some(found[start + row]));
                    }
                    cursor = Some(start + row);
                }
            }
            _ => (),
        }
    }
}

/// One line of text, for a URL, name, path or commit.
pub(super) fn ask(title: &str, hint: &str) -> Result<Option<String>> {
    let mut text = String::new();
    let mut warning = None;
    loop {
        let (mut screen, x, w, h) = panel(title)?;
        screen.put(x, 2, w, &format!("{text}_"), BLUE);
        for (i, line) in wrap(warning.unwrap_or(hint), w).iter().take(4).enumerate() {
            screen.put(x, 4 + i, w, line, GOLD);
        }
        screen.put(
            x,
            h.saturating_sub(2),
            w,
            "Type    Enter use    Esc back",
            ACCENT,
        );
        print(screen)?;
        let code = match event::read()? {
            Event::Key(k) if k.kind == KeyEventKind::Press => k.code,
            Event::Paste(input) => {
                let pos = text.chars().count();
                warning = if text.len() + input.len() > 2048 {
                    Some("Text too long. Enter up to 2048 bytes.")
                } else {
                    gladsheim_core::draft::insert(&mut text, pos, &input, false).err()
                };
                continue;
            }
            _ => continue,
        };
        warning = None;
        match code {
            KeyCode::Esc => return Ok(None),
            KeyCode::Enter if !text.trim().is_empty() => return Ok(Some(text.trim().into())),
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(c) if text.len() + c.len_utf8() <= 2048 && !c.is_control() => {
                text.push(c)
            }
            _ => (),
        }
    }
}

/// Shown while Git works. Returns at once.
pub(super) fn waiting(title: &str, text: &str) -> Result<()> {
    let (mut screen, x, w, _) = panel(title)?;
    screen.put(x, 2, w, text, BLUE);
    screen.put(x, 4, w, "Waiting for Git. No model has started.", ACCENT);
    print(screen)
}

pub(super) fn preview(source: &Source, existing: bool) -> Result<bool> {
    scroll(
        "Source preview",
        source,
        if existing { View::Remove } else { View::Attach },
    )
}

pub(super) fn read(title: &str, label: &str, text: &str) -> Result<()> {
    scroll(
        title,
        &Source {
            label: label.into(),
            text: text.into(),
        },
        View::Read,
    )?;
    Ok(())
}

pub(super) fn mark_read(label: &str, text: &str) -> Result<bool> {
    scroll(
        "Catch up",
        &Source {
            label: label.into(),
            text: text.into(),
        },
        View::Bookmark,
    )
}

pub(super) fn suggest(label: String, text: String) -> Result<bool> {
    scroll(
        "Forseti   ·   proposed plan: order, roles, guiding question",
        &Source { label, text },
        View::Suggestion,
    )
}
pub(super) fn activity(profile: &str) -> Result<()> {
    let (mut screen, x, w, _) = panel("Forseti   ·   planning the opening")?;
    screen.put(x, 2, w, profile, BLUE);
    screen.put(x, 4, w, "One personal turn. Your draft stays here.", GOLD);
    screen.put(
        x,
        6,
        w,
        "Esc back to draft. The reply will remain in its own thread.",
        ACCENT,
    );
    print(screen)
}

pub(super) fn confirm_review(label: String, text: String) -> Result<bool> {
    scroll("Confirm review", &Source { label, text }, View::FollowUp)
}
/// A new revision queues its turns. The owner starts them from the room.
pub(super) fn confirm_revision(label: String, text: String, keys: &'static str) -> Result<bool> {
    scroll(
        "Confirm review",
        &Source { label, text },
        View::Confirm(keys),
    )
}
pub(super) fn confirm_check(label: String, text: String) -> Result<bool> {
    scroll(
        "Confirm request",
        &Source { label, text },
        View::ConfirmCheck,
    )
}
pub(super) fn passage(audience: &str, source: &Source) -> Result<bool> {
    let info = Source {
        label: "Previously discussed. Check recipients and the exact passage.".into(),
        text: format!(
            "{audience}\nOnly this excerpt and label are attached. No file path or session ID.\n\n{}\n{}",
            source.label, source.text
        ),
    };
    scroll("Private passage", &info, View::Passage)
}
pub(super) fn point_history(inbox: bool, label: &str, text: &str) -> Result<bool> {
    scroll(
        "Point history",
        &Source {
            label: label.into(),
            text: text.into(),
        },
        if inbox { View::Decision } else { View::Read },
    )
}
pub(super) fn work_result(label: &str, text: &str) -> Result<bool> {
    scroll(
        "Implementation",
        &Source {
            label: label.into(),
            text: text.into(),
        },
        View::Decision,
    )
}
pub(super) fn work(text: String, live: bool) -> Result<bool> {
    scroll(
        "Implementation and review",
        &Source {
            label: if live {
                "Assignment preview · live"
            } else {
                "Assignment preview · rehearsal only"
            }
            .into(),
            text,
        },
        if live { View::Work } else { View::Rehearsal },
    )
}
pub(super) fn follow_up(text: &str, starts: bool) -> Result<bool> {
    scroll(
        "Continue from decision",
        &Source {
            label: "Preview · nothing is opened or started yet".into(),
            text: text.to_owned(),
        },
        if starts {
            View::FollowUp
        } else {
            View::Confirm("Enter open the room, hand its turns over manually   Esc cancel")
        },
    )
}
pub(super) fn share_channel(target: &str, text: &str) -> Result<bool> {
    scroll(
        "Share with Mattermost",
        &Source {
            label: target.to_owned(),
            text: text.to_owned(),
        },
        View::Channel,
    )
}
pub(super) fn fetching(plan: &gladsheim_core::github::Preview) -> Result<()> {
    let (mut screen, x, w, _) = panel("GitHub   ·   downloading one commit")?;
    screen.put(x, 2, w, &plan.source, BLUE);
    screen.put(x, 4, w, &plan.revision, GOLD);
    screen.put(x, 6, w, "Waiting for Git. No model has started.", ACCENT);
    print(screen)
}

pub(super) fn download(plan: &gladsheim_core::github::Preview) -> Result<bool> {
    scroll(
        "Download one public commit?",
        &Source {
            label: format!("github.com/{}", plan.source),
            text: format!(
                "{}\n\nSave on {} at {}\n\nSize unknown. {} MiB reserved for the space check only. No download limit. The checkout stays on this computer. No earlier history or model calls.",
                plan.revision,
                plan.host,
                plan.path.display(),
                plan.reserve_mib
            ),
        },
        View::Download,
    )
}
enum View {
    Download,
    Channel,
    Work,
    Rehearsal,
    FollowUp,
    Confirm(&'static str),
    Decision,
    Passage,
    ConfirmCheck,
    Read,
    Snapshot,
    Suggestion,
    Attach,
    Remove,
    Bookmark,
}
fn scroll(title: &str, source: &Source, mode: View) -> Result<bool> {
    let mut top = 0usize;
    let checked;
    let (label, text) = if matches!(
        mode,
        View::Attach | View::Remove | View::Passage | View::Snapshot
    ) {
        let mut scan = Scan::default();
        let label = scan.redact("source name", &source.label);
        let body = scan.redact(&label, &source.text);
        checked = (label, format!("{}\n\n{body}", scan.notice()));
        (&checked.0, &checked.1)
    } else {
        (&source.label, &source.text)
    };
    loop {
        let (mut screen, x, w, h) = panel(title)?;
        screen.put(x, 1, w, label, GOLD);
        let size = h.saturating_sub(7).max(1);
        let rows = wrap(&text.replace('\r', "␍"), w);
        let end = rows.len().saturating_sub(size);
        top = top.min(end);
        for (i, row) in rows.iter().skip(top).take(size).enumerate() {
            screen.put(x, 3 + i, w, row, "");
        }
        screen.put(
            x,
            h.saturating_sub(3),
            w,
            &format!(
                "{} bytes   ·   Rows {}–{} of {}   ·   PgUp/PgDn scroll",
                source.text.len(),
                top + 1,
                (top + size).min(rows.len()),
                rows.len()
            ),
            MUTED,
        );
        screen.put(
            x,
            h.saturating_sub(2),
            w,
            match mode {
                View::Download => "Enter download   Esc cancel",
                View::Channel => "Enter publish and continue in this channel   Esc cancel",
                View::Rehearsal => "Enter rehearse only   Esc edit or exit",
                View::Work => "Enter approve listed handovers   Esc edit or exit",
                View::FollowUp => {
                    "Enter open the room and start its first round   Esc cancel, nothing starts"
                }
                View::Confirm(keys) => keys,
                View::ConfirmCheck => "Enter approve one turn   Esc back to edit",
                View::Passage => "Enter attach to draft   Esc adjust lines or omit text",
                View::Decision => "Enter options   Esc back to list",
                View::Read | View::Snapshot => "Enter / Esc back",
                View::Suggestion => "Enter apply roles to draft   Esc keep existing roles",
                View::Remove => {
                    "Delete removes future attachment only. Shared copies remain. Esc back"
                }
                View::Attach => "Enter attach to room for all participants   Esc discard",
                View::Bookmark => "Enter mark these replies read   Esc leave unread",
            },
            ACCENT,
        );
        print(screen)?;
        match key()? {
            Some(KeyCode::Enter) => {
                return Ok(matches!(
                    mode,
                    View::Decision
                        | View::Download
                        | View::Channel
                        | View::Work
                        | View::FollowUp
                        | View::Confirm(_)
                        | View::Rehearsal
                        | View::Attach
                        | View::Bookmark
                        | View::Suggestion
                        | View::ConfirmCheck
                        | View::Passage
                ));
            }
            Some(KeyCode::Delete) if matches!(mode, View::Remove) => return Ok(true),
            Some(KeyCode::Esc) => return Ok(false),
            Some(KeyCode::Up) => top = top.saturating_sub(1),
            Some(KeyCode::Down) => top += 1,
            Some(KeyCode::PageUp) => top = top.saturating_sub(size),
            Some(KeyCode::PageDown) => top += size,
            Some(KeyCode::Home) => top = 0,
            Some(KeyCode::End) => top = end,
            _ => (),
        }
    }
}
fn name(r: &Option<Role>) -> &str {
    r.as_ref().map_or("Open", |r| &r.name)
}
pub(super) fn summary(plan: &Setup, count: usize) -> String {
    let mut s = plan
        .roles()
        .into_iter()
        .zip(SEATS)
        .take(count)
        .map(|(r, key)| {
            format!(
                "{} {}",
                key.to_uppercase(),
                browse::short(name(r), if count > 3 { 7 } else { 18 })
            )
        })
        .collect::<Vec<_>>()
        .join("   ");
    if plan.history_start > 0 {
        s += &format!("   History from {}", plan.history_start + 1);
    }
    if !plan.guide.is_empty() {
        s += &format!("   Guide {}/{}", plan.step, plan.guide.len());
    }
    if let Some(criteria) = &plan.criteria {
        s += &format!("   Criteria: {criteria}");
    }
    if !plan.sources.is_empty() {
        s += &format!("   Shared {}", plan.sources.len());
    }
    s
}
impl Editor<'_> {
    /// A new chat can omit unused trailing seats. Never shift someone else's
    /// role forward or resize a preset, a branch or an existing conversation.
    pub(super) fn audience_size(&self, values: &[String]) -> usize {
        if !self.flexible_group {
            return self.count;
        }
        let roles = self.plan.roles();
        (3..=self.count)
            .rev()
            .find(|&n| roles[n - 1].is_some() || !values[n].trim().is_empty())
            .unwrap_or(2)
    }

    pub fn edit(&mut self, values: &[String]) -> Result<()> {
        let original = self.plan.clone();
        let original_test = self.test;
        let mut notice = String::new();
        loop {
            let (mut screen, x, w, h) = panel("Room setup   ·   applies from this message")?;
            screen.put(
                x,
                2,
                w,
                if self.purpose == "review" && self.revision.is_none() && !self.git_chat {
                    if self.test {
                        "[t] Template   [s] Swap A/B   [m] Moderator   [x] Project test on"
                    } else {
                        "[t] Template   [s] Swap A/B   [m] Moderator   [x] Project test off"
                    }
                } else if self.count == 1 {
                    "[t] Template   [m] Moderator"
                } else {
                    "[t] Template   [s] Swap A/B   [m] Moderator"
                },
                ACCENT,
            );
            for (i, (seat, role)) in SEATS
                .into_iter()
                .zip(self.plan.roles())
                .take(self.count)
                .enumerate()
            {
                if self.count > 3 {
                    let col = w / 2;
                    let label = format!("[{}] {}", seat.to_uppercase(), name(role));
                    screen.put(
                        x + (i / 4) * col,
                        4 + i % 4,
                        col,
                        &browse::short(&label, col.saturating_sub(1)),
                        if i < 4 { BLUE } else { ACCENT },
                    );
                    if i == 0 {
                        screen.put(
                            x,
                            8,
                            w,
                            "Shift + letter changes a role. Lowercase keys add sources.",
                            MUTED,
                        );
                    }
                    continue;
                }
                let y = 4 + i * if self.count >= 3 { 2 } else { 3 };
                screen.put(
                    x,
                    y,
                    w,
                    &format!("[{}] {}", seat, name(role)),
                    if i == 0 { BLUE } else { ACCENT },
                );
                let brief = role.as_ref().map_or(
                    "Choose a reusable role, or leave this participant unrestricted.",
                    |r| &r.brief,
                );
                screen.put(
                    x + 4,
                    y + 1,
                    w.saturating_sub(4),
                    &browse::short(brief, w.saturating_sub(4)),
                    MUTED,
                );
            }
            screen.put(
                x,
                11,
                w,
                &format!(
                    "[k] Acceptance criteria   {}",
                    self.plan.criteria.as_deref().unwrap_or("-")
                ),
                ACCENT,
            );
            let guide = self
                .plan
                .guide
                .get(self.plan.step)
                .map(String::as_str)
                .unwrap_or(if self.plan.guide.is_empty() {
                    "Free discussion. Choose a guide with m."
                } else {
                    "Guide complete. You decide what to do next."
                });
            screen.put(
                x,
                10,
                w,
                &browse::short(&format!("Next   {guide}"), w),
                GOLD,
            );
            screen.put(
                x,
                12,
                w,
                "Shared sources   ·   included in future prompts for this room",
                GOLD,
            );
            screen.put(
                x,
                13,
                w,
                "[u] GitHub issue / PR  [i] Private session  [f] File / note  [g] Git file  [r] Thread  [e] Excerpt  [d] Decision",
                ACCENT,
            );
            let cols = if h < 27 { 2 } else { 1 };
            for (i, source) in self.plan.sources.iter().enumerate() {
                let col = w / cols;
                screen.put(
                    x + i % cols * col,
                    15 + i / cols,
                    col,
                    &format!(
                        "[{}] {}",
                        i + 1,
                        browse::short(&source.label, col.saturating_sub(5))
                    ),
                    "",
                );
            }
            if !notice.is_empty() {
                screen.put(x, h.saturating_sub(3), w, &notice, GOLD);
            }
            screen.put(
                x,
                h.saturating_sub(2),
                w,
                "Enter back to message   1–8 inspect/remove    Esc undo changes",
                ACCENT,
            );
            print(screen)?;
            let Some(k) = key()? else { continue };
            match k {
                KeyCode::Enter | KeyCode::F(4) => return Ok(()),
                KeyCode::Esc => {
                    self.test = original_test;
                    self.plan = original;
                    return Ok(());
                }
                KeyCode::Char('x')
                    if self.purpose == "review" && self.revision.is_none() && !self.git_chat =>
                {
                    self.test = !self.test
                }
                KeyCode::Char(c) => {
                    notice = match self.select(c, values) {
                        Ok(()) => String::new(),
                        Err(e) if matches!(c, 'f' | 'g' | 'd' | 'e' | 'r') => {
                            format!("Skipped. Enter to continue. {e:#}")
                        }
                        Err(e) => format!("{e:#}"),
                    }
                }
                _ => (),
            }
        }
    }
    /// Who gets the message at a seat, as the owner approves it.
    fn receiver(&self, index: usize, values: &[String]) -> String {
        let profile = if self.native {
            values.get(index + 1).map_or("", String::as_str)
        } else {
            "manual handoff"
        };
        if self.held_profile(index + 1) {
            session_or(profile)
        } else if profile.is_empty() {
            "profile not selected".into()
        } else {
            profile.into()
        }
    }
    fn select(&mut self, c: char, values: &[String]) -> Result<()> {
        let receivers: Vec<_> = (0..self.count).map(|i| self.receiver(i, values)).collect();
        let s = &mut self.plan;
        match c {
            's' | 'b' if self.count == 1 => return Ok(()),
            'c' if self.count < 3 => return Ok(()),
            'k' => {
                if let Some(values) = form(
                    "Acceptance criteria",
                    "Use Ctrl-N for a new line. Up to 20 lines get separate verdicts.",
                    &[("Criteria", s.criteria.clone().unwrap_or_default())],
                )? {
                    let criteria = values[0].trim();
                    s.criteria = (!criteria.is_empty()).then(|| criteria.to_owned());
                }
            }
            't' | 'm' => {
                let guide = c == 'm';
                let mut items = vec![(
                    "Free discussion".into(),
                    if guide {
                        "Turn off suggested prompts and keep all roles."
                    } else {
                        "Clear roles, criteria and guide. Keep sources and models."
                    }
                    .into(),
                )];
                for t in &self.config.templates {
                    let info = if guide {
                        t.guide.join("  ·  ")
                    } else {
                        let roles = SEATS
                            .into_iter()
                            .zip(t.names())
                            .take(self.count)
                            .map(|(seat, n)| {
                                format!("{} {}", seat.to_uppercase(), n.unwrap_or("Open"))
                            })
                            .collect::<Vec<_>>()
                            .join("   ");
                        format!("{roles}    ·    {} moderator questions", t.guide.len())
                    };
                    items.push((t.name.clone(), info));
                }
                if let Some(i) = choose(
                    if guide {
                        "Moderator   ·   choose questions, keep roles"
                    } else {
                        "Choose a template"
                    },
                    items,
                )? {
                    let t = if i == 0 {
                        Setup::default()
                    } else {
                        self.config.resolve(&self.config.templates[i - 1].name)?
                    };
                    if !guide {
                        s.criteria.clone_from(&t.criteria);
                        for (slot, role) in
                            s.roles_mut().into_iter().zip(t.roles()).take(self.count)
                        {
                            slot.clone_from(role);
                        }
                    }
                    s.guide = t.guide;
                    s.routes = t.routes;
                    s.step = 0;
                    s.previous_step = None;
                }
            }
            's' => std::mem::swap(&mut s.a, &mut s.b),
            'a'..='c' | 'A'..='H' => {
                let index = (c.to_ascii_lowercase() as u8 - b'a') as usize;
                if index >= self.count {
                    return Ok(());
                }
                let mut items = vec![("Open".into(), "No assigned role".into())];
                items.extend(
                    self.config
                        .roles
                        .iter()
                        .map(|r| (r.name.clone(), r.brief.clone())),
                );
                if let Some(i) = choose("Assign a role", items)? {
                    let role = i.checked_sub(1).map(|i| self.config.roles[i].clone());
                    *s.roles_mut()[index] = role;
                }
            }
            'i' => {
                let mut audience = String::from("Recipients after sending");
                for (i, receiver) in receivers.iter().enumerate() {
                    audience += &format!(
                        "\n{}   {}   {receiver}",
                        SEATS[i].to_uppercase(),
                        name(s.roles()[i])
                    );
                }
                audience.push('\n');
                if let Some(source) = sources::session(&audience)? {
                    ensure!(!s.sources.contains(&source), "Already attached");
                    let mut candidate = s.clone();
                    candidate.sources.push(source);
                    candidate.validate()?;
                    *s = candidate;
                }
            }
            'u' => {
                if let Some(urls) = form(
                    "Public GitHub issue or pull request",
                    "Fetch a quoted snapshot without signing in.",
                    &[("GitHub URL", String::new())],
                )? {
                    let mut candidate = s.clone();
                    gladsheim_core::sources::attach_issues(&mut candidate, &urls)?;
                    if preview(candidate.sources.last().unwrap(), false)? {
                        *s = candidate;
                    }
                }
            }
            'd' | 'r' | 'e' | 'g' | 'f' => {
                let Some(source) = (if c == 'd' {
                    sources::decision(self.home)?
                } else if c == 'e' {
                    sources::selected_reply(self.home)?
                } else if c == 'r' {
                    sources::thread(self.home)?
                } else {
                    sources::file(self.home, c == 'g')?
                }) else {
                    return Ok(());
                };
                ensure!(!s.sources.contains(&source), "Already attached");
                let mut candidate = s.clone();
                candidate.sources.push(source.clone());
                candidate.validate()?;
                if preview(&source, false)? {
                    *s = candidate;
                }
            }
            '1'..='8' => {
                let i = c as usize - '1' as usize;
                if let Some(source) = s.sources.get(i)
                    && preview(source, true)?
                {
                    s.sources.remove(i);
                }
            }
            _ => (),
        }
        Ok(())
    }
}
/// Who answers for a seat a session holds. The session can end before the send.
pub(super) fn session_or(profile: &str) -> String {
    let profile = if profile.is_empty() {
        "no profile"
    } else {
        profile
    };
    format!("Running session · if it ends first: {profile}")
}

/// A decision step ends in one line of JSON. Its escapes can hide a secret, so
/// each text is masked before it is written out again.
fn masked_step(scan: &mut Scan, label: &str, step: &str) -> String {
    fn mask(scan: &mut Scan, label: &str, value: &mut Value) {
        match value {
            Value::Array(all) => all.iter_mut().for_each(|v| mask(scan, label, v)),
            Value::Object(all) => all.values_mut().for_each(|v| mask(scan, label, v)),
            _ => {
                // An excerpt cut at 240 characters can end inside a secret.
                let cut = value
                    .as_str()
                    .is_some_and(|s| s.ends_with('…') && s.chars().count() == 241);
                scan.field(label, value);
                if let Some(s) = value.as_str().filter(|_| cut) {
                    let end = s.rfind(char::is_whitespace).unwrap_or(0);
                    *value = format!("{} …", &s[..end]).into();
                }
            }
        }
    }
    let Some((brief, data)) = step.rsplit_once('\n') else {
        return scan.redact(label, step);
    };
    let Ok(mut data) = serde_json::from_str::<Value>(data) else {
        return scan.redact(label, step);
    };
    let brief = scan.redact(label, brief);
    mask(scan, label, &mut data);
    format!("{brief}\n{data}")
}
#[test]
fn a_step_is_masked_before_it_is_escaped() {
    let token = format!("ghp_{}", "Z9".repeat(18));
    let data = json!({"trail":[{"answer":format!("a\t{token}")}],
        "known":[{"ref":"P1","quote":format!("b\r{token}")}],"ask":format!("c\n{token}")});
    let mut scan = Scan::default();
    let shown = masked_step(&mut scan, "history", &format!("Brief\n{data}"));
    assert!(!shown.contains("Z9"), "{shown}");
    assert_eq!((shown.matches("[removed]").count(), scan.count), (3, 3));
    let quote = format!("{} {}…", "word ".repeat(44).trim(), &token[..20]);
    let data = json!({"known":[{"quote":quote}]});
    assert!(!masked_step(&mut scan, "history", &format!("Brief\n{data}")).contains("Z9"));
    // A message that only looks like a step is masked as a whole.
    for text in [format!("Brief {token}\nno data"), token.clone()] {
        assert!(!masked_step(&mut scan, "history", &text).contains("Z9"));
    }
}

impl Editor<'_> {
    pub(super) fn held_profile(&self, field: usize) -> bool {
        if self.revision.is_none() {
            return false;
        }
        if let Some(check) = &self.check {
            return self.held(check.target);
        }
        if let Some(seat) = self.recipient {
            return self.view["participants"].as_array().is_some_and(|people| {
                people
                    .iter()
                    .any(|p| p["seat"] == seat && p["session"] == true)
            });
        }
        self.held(field - 1)
    }

    pub(super) fn held(&self, index: usize) -> bool {
        self.view["participants"][index]["session"] == true
    }

    /// Display only the already shared turns. A partial selection is a
    /// context window, not a way of retracting previous disclosures.
    pub(super) fn context(&mut self, values: &[String]) -> Result<()> {
        if let Some(c) = &self.check {
            let role = self.plan.roles()[c.target]
                .as_ref()
                .map(|r| r.brief.as_str())
                .unwrap_or("Open");
            let scope = if c.original {
                format!(
                    "Original Git checkout at {}",
                    self.revision.unwrap_or_default()
                )
            } else {
                "Argument only · excerpt in BRIEF.md".into()
            };
            let delivery = if self.held(c.target) {
                format!(
                    "A running session holds this seat and may remember earlier messages. Use i in the answer picker for a fresh client.\n{}",
                    session_or(if self.native {
                        &values[1]
                    } else {
                        "manual handoff"
                    })
                )
            } else if self.native {
                format!(
                    "{} · Fresh session. No history or other attachments.",
                    values[1]
                )
            } else {
                "Manual handoff. No history or other attachments.".into()
            };
            let mut scan = Scan {
                committed: c.original,
                ..Default::default()
            };
            let role = scan.redact("role", role);
            let question = scan.redact("question", &values[0]);
            let quote = scan.redact("quote", self.quote.unwrap_or_default());
            let text = format!(
                "{}\n{}\n{role}\n{scope}\n{delivery}\nReply visible in this room.\n\nQuestion\n{}\n\nSelected quote\n{}",
                scan.notice(),
                c.names[c.target],
                question,
                quote
            );
            return read("Check preview", "Check preview", &text);
        }
        let audience = self.audience_size(values);
        let (addressed, message) = if self.mentions {
            let to = address::recipient(self.view, &values[0], None)?;
            (to.seat, to.text)
        } else {
            (None, values[0].clone())
        };
        let recipient = addressed
            .as_ref()
            .map(|(_, seat)| seat.as_str())
            .or(self.recipient);
        // A decision step sends more than the typed answer.
        let step = match (self.step, recipient) {
            (Some(mode), Some(seat)) => decide::request(self.view, seat, mode, &message)?,
            _ => None,
        };
        let message = step.clone().unwrap_or(message);
        let mut initial = Scan::default();
        // A step's data holds the typed text and is checked where it is shown.
        if step.is_none() {
            initial.inspect("question", &message);
        }
        if self.purpose == "review" && self.revision.is_some() {
            crate::second::scan_review(self.home, self.view, &mut initial)?;
        }
        let notebook = if self.notebook {
            let id = field(&self.view["id"]).to_owned();
            let rights = crate::knowledge::exchange::request(
                self.home,
                crate::knowledge::Operation::Rights { id: id.clone() },
            )?;
            if rights["grants"].as_array().is_some_and(|g| !g.is_empty()) {
                let saved: Setup =
                    serde_json::from_value(call(self.home, Action::RoomSetup { id })?)?;
                Some((rights, Config::load_for(self.home, None)?.knowledge, saved))
            } else {
                None
            }
        } else {
            None
        };
        let eligible: Vec<_> = self
            .jobs
            .iter()
            .enumerate()
            .filter(|(i, j)| {
                j["answer"].is_string()
                    && (j["discussion"].is_object()
                        || j["room_reply"] == true
                        || ((*i < audience || j["repeat"] == true)
                            && self.jobs[0]["discussion"].is_null()))
            })
            .collect();
        let proposal = if self.revision.is_some() {
            crate::second::proposal(self.home, self.view)
                .unwrap_or_else(|_| Some("Not checked. Its working copy cannot be read.".into()))
                .filter(|text| text != field(&self.view["question"]))
        } else {
            None
        };
        let original = self.plan.clone();
        let original_test = self.test;
        let mut from = self.plan.history_start;
        let mut top = 0usize;
        loop {
            let (mut screen, x, w, h) = panel("Context   ·   what leaves this room")?;
            let mut rows = Vec::new();
            let mut scan = initial.clone();
            for (i, key) in gladsheim_core::participants::SEATS
                .iter()
                .take(audience)
                .enumerate()
            {
                if recipient.is_some_and(|r| r != *key) {
                    continue;
                }
                let held = self.revision.is_some() && self.held(i);
                let profile = if self.native {
                    values[if self.recipient.is_some() { 1 } else { i + 1 }].as_str()
                } else {
                    "manual handoff"
                };
                let role = self.plan.roles()[i];
                rows.push(format!(
                    "{}   {}   ·   {}",
                    key.to_uppercase(),
                    if held {
                        session_or(profile)
                    } else {
                        profile.into()
                    },
                    role.as_ref()
                        .map_or("No assigned role", |r| r.name.as_str())
                ));
                if let Some(role) = role {
                    rows.extend(wrap(&scan.redact("role", &role.brief), w));
                }
                // Changing the room setup invalidates the notebook grants.
                // So does releasing a seat that a session holds.
                if let Some((rights, access, saved)) = &notebook
                    && !held
                    && saved == &self.plan
                    && saved.history_start == from
                {
                    for grant in rights["grants"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|g| {
                            g["seat"] == *key
                                && g["profile"] == profile
                                && g["permission"] != "disabled"
                        })
                    {
                        let note = field(&grant["note"]);
                        let (body, _) = access.original(&access.path(Path::new(note), false)?)?;
                        scan.inspect(note, &body);
                        let permission = field(&grant["permission"]);
                        rows.extend(wrap(&format!("Notebook   {note}   ·   {permission}"), w));
                    }
                }
            }
            let mut selected = String::new();
            if self.purpose == "review" && self.revision.is_none() {
                // In a Git opening the final four fields are repo, ref, turns, hours.
                let repo = Path::new(&values[values.len() - 4]);
                selected = preview_revision(repo, &values[values.len() - 3], &mut scan)
                    .unwrap_or_else(|_| "unresolved · check repository and revision".into());
            }
            let material = gladsheim_core::material::Material::new(
                self.purpose,
                self.revision.unwrap_or(&selected),
                self.plan.sources.len(),
                gladsheim_core::material::Opening::planned(
                    self.git_chat || matches!(self.purpose, "chat" | "brainstorm"),
                ),
            );
            rows.push(format!(
                "Message   {} bytes   ·   {}",
                message.len(),
                if self.git_chat {
                    "Git chat"
                } else {
                    self.purpose
                }
            ));
            if let Some(step) = &step {
                let step = masked_step(&mut scan, "decision context", step);
                let data = step.rsplit_once('\n').map_or("", |(_, data)| data);
                rows.extend(wrap(&format!("Decision context   {data}"), w));
            }
            if self.revision.is_some() && matches!(self.purpose, "review" | "topic") {
                if let Some(base) = self.view["base"].as_str() {
                    rows.push(format!("Base · {base}"));
                }
                let opening = scan.redact("opening question", field(&self.view["question"]));
                rows.extend(wrap(&format!("Opening question   {opening}"), w));
                if let Some(text) = &proposal {
                    let text = scan.redact("proposal", text);
                    rows.extend(wrap(&format!("Proposal   {text}"), w));
                }
            }
            if let Some(criteria) = &self.plan.criteria {
                let criteria = scan.redact("criteria", criteria);
                rows.extend(wrap(&format!("Acceptance criteria   {criteria}"), w));
            }
            for line in material.summary().lines() {
                rows.extend(wrap(line, w));
            }
            if self.purpose == "review" && self.revision.is_none() {
                rows.extend(wrap("Committed files only. Local changes are excluded. A branch can move before sending.",w));
            }
            if !self.git_chat
                && self.revision.is_none()
                && matches!(self.purpose, "review" | "topic")
            {
                rows.extend(wrap("Everyone receives the same sources. Gladsheim hides drafts until reveal. Other tools and shared accounts may expose them.",w));
            }
            if self.editable {
                rows.push("F4  Choose sources to share with these participants".into());
            }
            if self.purpose != "review" {
                rows.extend(wrap(
                    "For a full checkout, use G for Git chat or n for independent reviews.",
                    w,
                ));
            }
            if let Some(q) = self.quote {
                rows.push(format!("Selected quote   {} bytes", q.len()));
                rows.extend(wrap(&scan.redact("quote", q), w));
            }
            if let Some(origin) = &self.plan.prior_context {
                rows.extend(wrap(
                    &format!("Prior context · {origin}. Earlier copies remain."),
                    w,
                ));
            }
            for (i, s) in self.plan.sources.iter().enumerate() {
                let label = scan.redact("source name", &s.label);
                rows.extend(wrap(
                    &format!("[{}] {label}   ·   {} bytes", i + 1, s.text.len()),
                    w,
                ));
                if s.label.starts_with("Prior context · ") {
                    rows.extend(wrap(&scan.redact(&label, &s.text), w));
                } else {
                    scan.inspect(&label, &s.text);
                }
            }
            if self.session.is_some() && values.get(2).is_some_and(|v| v == "resume") {
                rows.push("Resume includes previous provider session state.".into());
            }
            let mut bytes = 0;
            let mut included = 0;
            let mut history = vec![];
            let mut before = None;
            for &(i, j) in &eligible {
                if i < from {
                    continue;
                }
                // As the engine shares it: a step without the findings it listed.
                let ask = field(&j["question"]).into();
                let ask = &gladsheim_core::forseti::choices::past(ask, &mut before);
                let answer = field(&j["answer"]);
                bytes += ask.len() + answer.len();
                included += 1;
                history.push(format!(
                    "Turn {}   ·   {}",
                    i + 1,
                    field(&j["seat"]).to_uppercase()
                ));
                // Keep the complete quote visible even when the original turn
                // is outside this history window. Only remove the wire framing.
                if let Some(point) = j.get("point") {
                    history.extend(wrap(&scan.redact("history", field(&point["question"])), w));
                    history.push(format!(
                        "P{} · quoted from {}",
                        point["number"],
                        field(&point["author"]).to_uppercase()
                    ));
                    history.extend(wrap(&scan.redact("quote", field(&point["excerpt"])), w));
                    if let Some(other) = point.get("against") {
                        history.push(format!(
                            "Opposing statement from {} · paragraph {}",
                            field(&other["author"]).to_uppercase(),
                            other["paragraph"]
                        ));
                        history.extend(wrap(
                            &scan.redact("opposing quote", field(&other["excerpt"])),
                            w,
                        ));
                    }
                } else if j["forseti"] == "step" {
                    history.extend(wrap(&masked_step(&mut scan, "history", ask), w));
                } else {
                    history.extend(wrap(&scan.redact("history", ask), w));
                }
                for a in j["additions"].as_array().into_iter().flatten() {
                    if a["state"] == "taken in" {
                        let text = field(&a["text"]);
                        bytes += text.len();
                        let text = scan.redact("history", text);
                        history.extend(wrap(&format!("Owner addition\n{text}"), w));
                    }
                }
                history.extend(wrap(&scan.redact("history", answer), w));
            }
            rows.push(format!(
                "History   {included}/{} answers   ·   {bytes} bytes of questions and answers",
                eligible.len()
            ));
            if recipient.is_none() && audience > 1 {
                rows.push(
                    if !self.git_chat
                        && self.jobs.is_empty()
                        && matches!(self.purpose, "topic" | "review")
                    {
                        "Independent first answers stay hidden until reveal."
                    } else if self.together {
                        super::compose::TOGETHER
                    } else {
                        "Later speakers also see earlier replies in this round."
                    }
                    .into(),
                );
            }
            rows.extend(history);
            rows.splice(0..0, wrap(&scan.notice(), w));
            let page = h.saturating_sub(6).max(1);
            let last = rows.len().saturating_sub(page);
            top = top.min(last);
            for (i, row) in rows.iter().skip(top).take(page).enumerate() {
                screen.put(x, 2 + i, w, row, if i == 0 { GOLD } else { "" });
            }
            let editable = self.editable && !self.jobs.is_empty();
            if self.editable {
                let hint = if editable {
                    "Left/Right history  Enter keep edits  Esc undo edits"
                } else {
                    "F4 change sources  Enter keep edits  Esc undo edits"
                };
                screen.put(x, h.saturating_sub(3), w, hint, GOLD);
            }
            screen.put(
                x,
                h.saturating_sub(2),
                w,
                if self.plan.sources.is_empty() {
                    "Up/Down or PgUp/PgDn read   Esc back without changes"
                } else {
                    "1-8 read snapshot  PgUp/PgDn scroll  Esc back"
                },
                ACCENT,
            );
            print(screen)?;
            match key()? {
                Some(KeyCode::Esc) => {
                    self.test = original_test;
                    self.plan = original;
                    return Ok(());
                }
                Some(KeyCode::Enter) => {
                    if editable {
                        self.plan.history_start = from;
                    }
                    return Ok(());
                }
                Some(KeyCode::Char(n @ '1'..='8')) => {
                    if let Some(source) = self.plan.sources.get(n as usize - '1' as usize) {
                        scroll("Shared snapshot   ·   read only", source, View::Snapshot)?;
                    }
                }
                Some(KeyCode::F(4)) if self.editable => {
                    self.edit(values)?;
                    top = 0;
                }
                Some(KeyCode::Right) if editable => {
                    if let Some((i, _)) = eligible.iter().find(|(i, _)| *i >= from) {
                        from = i + 1;
                    }
                    top = 0;
                }
                Some(KeyCode::Left) if editable => {
                    from = eligible
                        .iter()
                        .rev()
                        .find(|(i, _)| *i < from)
                        .map_or(0, |(i, _)| *i);
                    top = 0;
                }
                Some(KeyCode::Down) => top += 1,
                Some(KeyCode::Up) => top = top.saturating_sub(1),
                Some(KeyCode::PageDown) => top += page,
                Some(KeyCode::PageUp) => top = top.saturating_sub(page),
                _ => {}
            }
        }
    }
}

pub(super) fn choose_points(view: &Value, check: bool) -> Result<Option<Vec<usize>>> {
    let points = view["points"].as_array().context("missing points")?;
    ensure!(!points.is_empty(), "no points");
    let mut cursor = 0;
    let mut selected = vec![!check; points.len()];
    loop {
        let (mut screen, x, w, h) = panel(if check {
            "Ask one participant   ·   choose open points"
        } else {
            "Draft ADR   ·   choose points"
        })?;
        let size = h.saturating_sub(8).max(1);
        let start = cursor / size * size;
        for (i, p) in points.iter().enumerate().skip(start).take(size) {
            screen.put(
                x,
                2 + i - start,
                w,
                &format!(
                    "{} [{}] P{} · {} · {}",
                    if i == cursor { '>' } else { ' ' },
                    if selected[i] { 'x' } else { ' ' },
                    p["number"],
                    field(&p["status"]),
                    field(&p["excerpt"])
                ),
                if i == cursor { ACTIVE } else { "" },
            );
        }
        let count = selected.iter().filter(|s| **s).count();
        if check {
            screen.put(
                x,
                h.saturating_sub(5),
                w,
                &format!("{count}/5 selected. One turn. Point status stays unchanged."),
                GOLD,
            );
        } else {
            screen.put(x,h.saturating_sub(5),w,&format!("{count}/{} selected. Includes room question, recorded decision and selected evidence.",points.len()),GOLD);
        }
        screen.put(
            x,
            h.saturating_sub(3),
            w,
            if check {
                "Up/Down move   Space toggle   Enter choose participant   Esc cancel"
            } else {
                "Up/Down move   Space toggle   a all/none   Enter choose file   Esc cancel"
            },
            ACCENT,
        );
        print(screen)?;
        match key()? {
            Some(KeyCode::Up) => cursor = (cursor + points.len() - 1) % points.len(),
            Some(KeyCode::Down) => cursor = (cursor + 1) % points.len(),
            Some(KeyCode::Char(' '))
                if !check
                    || selected[cursor]
                    || count < 5 && points[cursor]["status"] == "open" =>
            {
                selected[cursor] = !selected[cursor]
            }
            Some(KeyCode::Char('a')) if !check => selected.fill(count == 0),
            Some(KeyCode::Esc) => return Ok(None),
            Some(KeyCode::Enter) if count > 0 => {
                return Ok(Some(
                    points
                        .iter()
                        .zip(selected)
                        .filter(|(_, s)| *s)
                        .map(|(p, _)| p["number"].as_u64().unwrap() as usize)
                        .collect(),
                ));
            }
            _ => (),
        }
    }
}
