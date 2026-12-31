use super::*;
mod browse;
mod layout;
mod notify;
mod reading;
mod room;
use crossterm::{
    cursor,
    event::{self, DisableMouseCapture, Event, KeyCode, MouseButton, MouseEventKind},
    execute, terminal,
};
use gladsheim_core::{first_unread, followup};
use layout::{ACCENT, ACTIVE, BLUE, GOLD, Screen};
use reading::{name, prose};
pub(crate) use room::ROOM_KEYS;

/// Stands for Ctrl+P, from the keyboard or from a click on the bar title.
const PALETTE: char = '\u{10}';
/// Side views, and whatever starts or manages something else. Inside a thread
/// the bar leaves these to their keys and to Ctrl+P.
const SIDE: &str = ",2N;=756.nGtgiozR";

fn palette_key(k: &event::KeyEvent) -> bool {
    k.modifiers.contains(event::KeyModifiers::CONTROL)
        && !k.modifiers.contains(event::KeyModifiers::ALT)
        && matches!(k.code, KeyCode::Char('p' | 'P' | PALETTE))
}

/// A Ctrl or Alt chord is never a command key: Ctrl+P must not pause.
/// AltGr arrives on Windows as Ctrl+Alt with a symbol and keeps working.
fn chord(k: &event::KeyEvent) -> bool {
    let both = event::KeyModifiers::CONTROL | event::KeyModifiers::ALT;
    let held = k.modifiers & both;
    matches!(k.code, KeyCode::Char(c) if !held.is_empty() && (held != both || c.is_ascii_alphabetic()))
}

#[test]
fn chords_are_not_commands() {
    use event::{KeyEvent, KeyModifiers as M};
    let key = |c, m| KeyEvent::new(KeyCode::Char(c), m);
    assert!(palette_key(&key('p', M::CONTROL)));
    assert!(!palette_key(&key('p', M::NONE)));
    assert!(!palette_key(&key('p', M::CONTROL | M::ALT)));
    for (c, m) in [
        ('p', M::CONTROL),
        ('d', M::CONTROL),
        ('r', M::ALT),
        ('p', M::CONTROL | M::ALT),
    ] {
        assert!(chord(&key(c, m)), "{c}");
    }
    for (c, m) in [('p', M::NONE), ('O', M::SHIFT), ('@', M::CONTROL | M::ALT)] {
        assert!(!chord(&key(c, m)), "{c}");
    }
    assert!(!chord(&KeyEvent::new(KeyCode::Enter, M::CONTROL)));
}

struct Guard {
    owns_screen: bool,
}
impl Drop for Guard {
    fn drop(&mut self) {
        restore(self.owns_screen);
    }
}

fn restore(owns_screen: bool) {
    let _ = terminal::disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        DisableMouseCapture,
        event::DisableBracketedPaste
    );
    if owns_screen {
        let _ = execute!(io::stdout(), cursor::Show, terminal::LeaveAlternateScreen);
    }
}

/// `kill` ends the view like any other exit: with a usable terminal.
#[cfg(unix)]
fn leave_on_termination(owns_screen: bool) -> Result<()> {
    let mut signals = signal_hook::iterator::Signals::new([signal_hook::consts::SIGTERM])?;
    std::thread::spawn(move || {
        if signals.forever().next().is_some() {
            restore(owns_screen);
            std::process::exit(143);
        }
    });
    Ok(())
}

/// Clicks and the wheel. Reporting every movement would flood the input.
struct Clicks;
impl crossterm::Command for Clicks {
    fn write_ansi(&self, f: &mut impl std::fmt::Write) -> std::fmt::Result {
        f.write_str("\x1b[?1000h\x1b[?1006h")
    }
    #[cfg(windows)]
    fn execute_winapi(&self) -> io::Result<()> {
        event::EnableMouseCapture.execute_winapi()
    }
    #[cfg(windows)]
    fn is_ansi_code_supported(&self) -> bool {
        false
    }
}

/// Typing at the end of a draft.
// ponytail: append and Backspace only; arrows scroll the history.
fn typed(draft: &mut String, event: &Event) -> bool {
    match event {
        Event::Paste(text) => draft.push_str(&text.replace("\r\n", "\n").replace('\r', "\n")),
        Event::Key(k) if k.kind == event::KeyEventKind::Press => match k.code {
            KeyCode::Char(c) if !c.is_control() && !chord(k) => draft.push(c),
            KeyCode::Backspace => {
                draft.pop();
            }
            _ => return false,
        },
        _ => return false,
    }
    true
}
#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Step {
    Reveal,
    Challenge,
    Decide,
    Summary,
}
impl Step {
    fn buttons(self) -> &'static [(char, &'static str)] {
        match self {
            Self::Reveal => &[('r', "Reveal both answers")],
            Self::Challenge => &[('a', "Ask A about zero"), ('b', "Ask B about zero")],
            Self::Decide => &[('f', "Fix comparison"), ('d', "Defer decision")],
            Self::Summary => &[('q', "Close demo")],
        }
    }
}

/// The terminal library reads a vanished terminal forever and keeps one core busy.
/// Closing a window ends the program by a signal, but not every wrapper passes it on.
#[cfg(unix)]
fn leave_with_terminal() {
    use rustix::event::{PollFd, PollFlags, poll};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            let input = io::stdin();
            // Asked once a second: macOS reports a hangup only along with some requested
            // event, and waiting input would then wake a blocking poll all the time.
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let mut fds = [PollFd::new(&input, PollFlags::PRI)];
                let _ = poll(&mut fds, Some(&rustix::event::Timespec::default()));
                if fds[0].revents().contains(PollFlags::HUP) {
                    std::process::exit(1);
                }
            }
        });
    });
}

pub fn watch(home: &Path, demo: Option<Step>, owner: bool, review: Option<String>) -> Result<char> {
    ensure!(
        io::stdout().is_terminal() && io::stdin().is_terminal(),
        "attach requires a terminal"
    );
    #[cfg(unix)]
    leave_with_terminal();
    terminal::enable_raw_mode()?;
    let _guard = Guard {
        owns_screen: demo.is_none(),
    };
    #[cfg(unix)]
    leave_on_termination(demo.is_none())?;
    if demo.is_none() {
        execute!(io::stdout(), terminal::EnterAlternateScreen, cursor::Hide)?;
    }
    execute!(io::stdout(), Clicks, event::EnableBracketedPaste)?;
    let mut reading = demo.is_some() || review.is_some();
    let mut selection = review;
    let mut focus = None::<usize>;
    let mut action = 0usize;
    let mut offset = 0usize;
    let mut follow = false;
    // Last scroll position of the previous frame; none before the first one.
    let mut bottom = usize::MAX;
    // Conversations keep an input field under the history. Typing is the
    // normal state there; Esc switches to the command keys, m back.
    let typing_default = env::var("GLADSHEIM_ROOM_INPUT").as_deref() != Ok("commands");
    let mut typing = typing_default;
    let mut connected = false;
    let mut lost_room = false;
    let mut opening = owner && demo.is_none() && (typing_default || reading);
    let color = env::var_os("NO_COLOR").is_none();
    let mut notice = String::new();
    let config = if owner {
        presets::Config::load(home).unwrap_or_default()
    } else {
        Default::default()
    };
    let shortcuts = config.keys;
    let mut notifications = notify::Monitor::default();
    let mut drafts = room::Drafts::default();
    let mut active = None;
    let mut current = None;
    let mut previous = String::new();
    let mut raw = false;
    let mut waiting = None;
    let mut jump_latest = false;
    let mut jump_unread = false;
    let mut turns_before = None::<usize>;
    let mut search = browse::Search::default();
    let mut anchor: Option<(usize, usize)> = None;
    // The room whose input field took the keys in the last frame.
    let mut written = None::<String>;
    // Width, first line of each turn and number of lines in the last frame.
    let mut drawn = (0, Vec::<usize>::new(), 0);
    loop {
        let index = request(
            home,
            Action::Browse {
                around: selection.clone(),
                before: None,
            },
        )
        .and_then(|(rows, native, compatible)| {
            connected = true;
            let items = rows["items"].as_array().context("invalid review index")?;
            let index = items
                .iter()
                .position(|v| v["id"].as_str() == selection.as_deref())
                .unwrap_or(0);
            let view = match items.get(index).and_then(|v| v["id"].as_str()) {
                Some(id) => call(home, Action::Show { id: id.into() })?,
                None => Value::Null,
            };
            Ok((rows, native, compatible, index, view))
        });
        // An engine that restarts keeps the room; this window keeps what was typed.
        if index.is_err() && connected {
            let (w, h) = terminal::size()?;
            let mut out = io::stdout().lock();
            let note = " Engine unreachable. Trying again. gladsheim up starts it. Ctrl-C quits.";
            write!(
                out,
                "\x1b[{h};1H\x1b[2K{}",
                clip(note, usize::from(w).saturating_sub(1))
            )?;
            out.flush()?;
            previous = " ".into();
            if event::poll(Duration::from_secs(1))? {
                let read = event::read()?;
                if matches!(read, Event::Key(k) if k.code == KeyCode::Char('c')
                    && k.modifiers.contains(event::KeyModifiers::CONTROL))
                {
                    return Ok('q');
                }
                if let Some(id) = &written {
                    let draft = drafts.input(id);
                    // Some consoles deliver a pasted line break or tab as a key.
                    match read {
                        Event::Key(k)
                            if room::unframed()
                                && k.kind == event::KeyEventKind::Press
                                && k.modifiers.is_empty() =>
                        {
                            match k.code {
                                KeyCode::Enter => draft.push('\n'),
                                KeyCode::Tab => draft.push_str("    "),
                                _ => _ = typed(draft, &read),
                            }
                        }
                        _ => _ = typed(draft, &read),
                    }
                }
            }
            continue;
        }
        let (rows, native_enabled, compatible, index, view) = index
            .context("Cannot load review index. If you updated Gladsheim, restart the engine")?;
        let items = rows["items"].as_array().context("invalid review index")?;
        let total = rows["total"].as_u64().context("missing review count")?;
        if reading
            && demo.is_none()
            && selection.is_some()
            && view["id"].as_str() != selection.as_deref()
        {
            ensure!(current.is_some(), "review unavailable in this home");
            reading = false;
            lost_room = true;
            opening = false;
            focus = None;
            offset = 0;
            follow = false;
            search.returning = false;
        }
        if lost_room && !reading {
            notice = "Room no longer available. Select a room to continue.".into();
        }
        lost_room &= !reading && !items.is_empty();
        selection = items
            .get(index)
            .and_then(|v| v["id"].as_str())
            .map(String::from);
        if current != selection {
            current = selection.clone();
            active = None;
            waiting = None;
            typing = typing_default;
        }
        let (w, h) = terminal::size()?;
        let mut screen = Screen::new(w, h, color, demo.is_some() || owner);
        screen.native = native_enabled;
        let width = screen.width;
        let margin = screen.left as u16 + 2;
        let mut headers = Vec::new();
        let mut selected = None;
        let mut visible = Vec::new();
        screen.owner = owner;
        let mut page = screen.page;
        let mut lines = Vec::new();
        let mut turns = Vec::new();
        if selection.is_some() {
            // A conversation opens ready to write: at the first unread reply, else at the end.
            if std::mem::take(&mut opening)
                && view["phase"] == "open"
                && matches!(field(&view["purpose"]), "chat" | "brainstorm")
            {
                reading = true;
                jump_unread = true;
                follow = first_unread(&view).is_none();
            }
            if !reading && screen.left == 0 {
                let count = (page / 3).clamp(1, 6);
                let start = (index + 1).saturating_sub(count);
                for (i, item) in items.iter().enumerate().skip(start).take(count) {
                    visible.push(i);
                    if i == index {
                        selected = Some(lines.len());
                    }
                    lines.push(format!(
                        "{} {:10} {:2} left  {}",
                        if i == index { ">" } else { " " },
                        reading::phase(item),
                        item["remaining"],
                        item["title"].as_str().unwrap_or(field(&item["question"]))
                    ));
                }
                lines.push(String::new());
            }
            if owner
                && !reading
                && let Some(n) = view["unread"].as_u64()
            {
                let jobs = view["jobs"].as_array().context("missing answers")?;
                let open = view["unresolved"].as_array().map_or(0, Vec::len);
                let missing = jobs
                    .iter()
                    .filter(|j| j["repeated"] != true)
                    .filter(|j| match j["omission"].as_str() {
                        Some(omission) => omission != "passed",
                        None => j["state"] != "done",
                    })
                    .count();
                let resume = format!(
                    "{n} new replies   ·   {open} unresolved points   ·   {missing} missing or pending"
                );
                lines.extend(wrap(&resume, width));
                lines.extend(wrap(
                    if shortcuts.contains_key("F9") {
                        "Shift+L last read   , catch up   [ ] step through replies"
                    } else {
                        "F9 last read   , catch up   [ ] step through replies"
                    },
                    width,
                ));
                if let Some(j) = first_unread(&view).and_then(|i| jobs.get(i)) {
                    let first = field(&j["answer"])
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default();
                    lines.push(clip(
                        &format!(
                            "First new · {}   {first}",
                            gladsheim_core::channel::short_author(j)
                        ),
                        width,
                    ));
                }
            }
            if owner && let Some(message) = room::mattermost::status(home, &view) {
                lines.extend(wrap(&message, width));
            }
            if demo.is_some()
                || (!reading
                    && screen.left > 0
                    && !matches!(field(&view["purpose"]), "chat" | "brainstorm"))
            {
                headers.push(lines.len());
                lines.extend(wrap(field(&view["question"]), width));
                if demo.is_some() {
                    lines.push(String::new());
                    lines.extend(wrap("  quota.py   L2   │   return remaining >= 0", width));
                }
            }
            details(
                &view,
                &screen,
                &mut lines,
                &mut turns,
                &mut headers,
                reading && demo.is_none(),
                raw,
            );
        } else {
            lines.push(
                if owner {
                    "Choose how to start"
                } else {
                    "No reviews yet. Run gladsheim new from a Git repository."
                }
                .into(),
            );
        }
        if owner && view.is_null() {
            lines.extend(
                [
                    "",
                    "[o] Ask one       Ask a single participant.",
                    "[g] Chat          Ask both a question. They answer at the same time.",
                    "[i] Brainstorm    Build ideas together on any subject.",
                    "[t] Topic review  Get two independent views on a proposal.",
                    "[G] Git chat      Discuss a commit together (Shift+G).",
                    "[n] Git review    Compare independent reviews of a commit.",
                    "[z] Groups        Reuse a group or choose 1 to 8 seats.",
                    "[R] Repositories  Add, update, pin or remove a Git repository (Shift+R).",
                    "",
                    "Git chat and Git review share committed files only.",
                ]
                .into_iter()
                .map(String::from),
            );
            if native_enabled {
                lines.extend(wrap("First time? Press o, type your question, then F7 to check both logins and choose a model.",width));
            }
        }
        let pending = view["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|j| j["state"] == "reserved" && j["native"]["state"] == "started")
            .collect::<Vec<_>>();
        if config.notifications {
            for message in notifications.changes(
                items,
                rows["newest"].as_u64().unwrap_or_default(),
                selection.as_deref(),
                notifications.running(!pending.is_empty(), &view),
                notify::stuck(&view),
            ) {
                notify::desktop(message);
            }
        }
        let mut activity = String::new();
        if pending.is_empty() {
            waiting = None;
        } else {
            let elapsed = waiting
                .get_or_insert_with(std::time::Instant::now)
                .elapsed()
                .as_secs();
            let names = pending
                .iter()
                .map(|j| name(&view, field(&j["seat"])))
                .collect::<Vec<_>>()
                .join(", ");
            activity = format!(
                "Waiting for {names}   ·   {}:{:02} in this view   ·   Auto-refresh",
                elapsed / 60,
                elapsed % 60
            );
        }
        let entry = owner
            && reading
            && demo.is_none()
            && view["phase"] == "open"
            && matches!(field(&view["purpose"]), "chat" | "brainstorm");
        // Too low for the actions beside an input field: Tab opens the list instead.
        let low = entry && h < 15;
        let room_id = field(&view["id"]).to_owned();
        written = (entry && typing).then(|| room_id.clone());
        drafts.check_additions(&view, &mut notice);
        if owner
            && reading
            && demo.is_none()
            && matches!(field(&view["phase"]), "decided" | "stopped" | "superseded")
            && let Some(text) = drafts.stranded(&view)
        {
            room::unsent(&text)?;
            previous.clear();
            continue;
        }
        let mut input_rows = Vec::new();
        if entry {
            let text = drafts.message(&room_id);
            let cursor = if typing { "▏" } else { "" };
            input_rows = wrap(&format!("› {text}{cursor}"), width);
            // A low window keeps the text you write and drops the actions. Ctrl+P has them all.
            let height = usize::from(h);
            // ponytail: the last three rows of a long message; F2 opens the full form.
            let shown = if low {
                height.saturating_sub(8).clamp(1, 3)
            } else {
                3
            };
            input_rows.drain(..input_rows.len().saturating_sub(shown));
            // Its own frame between the history and the actions.
            let frame = input_rows.len() + 2;
            page = if low {
                height.saturating_sub(screen.top + 2 + frame)
            } else {
                page.saturating_sub(frame)
            }
            .max(1);
            screen.input = frame;
            screen.page = page;
            if !low {
                screen.top += layout::ACTIONS;
            }
        }
        let last = lines.len().saturating_sub(page);
        if drawn.0 != 0
            && drawn.0 != width
            && drawn.1.len() == turns.len()
            && let Some(i) = drawn.1.iter().rposition(|start| *start <= offset)
        {
            // The same passage stays in view when its lines break elsewhere.
            // ponytail: proportional within one answer. Short lines before long ones
            // shift it. Map source lines if that disturbs reading.
            // Whether you read at the end is judged by the old lines.
            follow |= entry && offset >= bottom;
            bottom = usize::MAX;
            let size = |starts: &[usize], lines: usize| {
                (starts.get(i + 1).copied().unwrap_or(lines) - starts[i]).max(1)
            };
            let relative =
                (offset - drawn.1[i]) * size(&turns, lines.len()) / size(&drawn.1, drawn.2);
            offset = turns[i] + relative;
        }
        drawn = (width, turns.clone(), lines.len());
        if let Some((i, relative)) = anchor.take()
            && let Some(start) = turns.get(i)
        {
            let next = turns.get(i + 1).copied().unwrap_or(lines.len());
            offset = (start + relative).min(next.saturating_sub(1));
        }
        if jump_unread {
            bottom = usize::MAX;
            jump_unread = false;
            // Search historically opens the latest answer when the user has
            // never bookmarked this room.
            let target = first_unread(&view).or_else(|| {
                if !search.returning || view["last_read"].is_string() {
                    return None;
                }
                view["jobs"]
                    .as_array()?
                    .iter()
                    .rposition(|j| j["answer"].is_string() && j["omission"].is_null())
            });
            if let Some(i) = target
                && let Some(line) = turns.get(i)
            {
                focus = Some(i);
                offset = line.saturating_sub(1);
            } else {
                // A conversation without unread replies opens at its end, a review at the top.
                follow |= entry;
            }
        }
        // The last action added a turn to this room: show it.
        if turns_before.take().is_some_and(|n| turns.len() > n) {
            jump_latest = true;
            follow = false;
        }
        if jump_latest {
            focus = view["jobs"].as_array().and_then(|js| {
                let last = js.last()?;
                if last["discussion"].is_object() {
                    js.iter().rposition(|j| j["discussion"]["first"] == true)
                } else {
                    js.len().checked_sub(1)
                }
            });
            offset = focus.map_or(0, |i| turns[i].saturating_sub(3));
            jump_latest = false;
        }
        // In a conversation, reading at the end keeps following new answers and
        // scrolling up holds the place. Judged against the end before the new
        // lines arrived. A review opens at the top.
        follow |= entry && offset >= bottom;
        offset = if follow { last } else { offset.min(last) };
        bottom = last;
        let title = if let Some(step) = demo {
            format!(
                "GLADSHEIM   OFFLINE DEMO    {}",
                match step {
                    Step::Reveal => "1/3    Blind review",
                    Step::Challenge => "2/3    Follow-up",
                    Step::Decide => "3/3    Your decision",
                    Step::Summary => "Complete    Decision recorded",
                }
            )
        } else if reading {
            format!(
                "GLADSHEIM   REVIEW    {}-{} of {}",
                offset + 1,
                (offset + page).min(lines.len()),
                lines.len()
            )
        } else {
            format!("GLADSHEIM   REVIEWS    {total} total")
        };
        let help = if let Some(step) = demo {
            if w < 78 {
                "Tab select   Enter confirm   q quit"
            } else if step.buttons().len() > 1 {
                "Tab / Shift-Tab select   Enter confirm   Click or press a shortcut   q quit"
            } else {
                "Enter confirm   Click or press a shortcut   q quit"
            }
        } else if entry && typing && room::unframed() {
            "Enter review, then F2 sends   @name asks one   PgUp/Dn scroll   Ctrl+P actions   Esc commands"
        } else if entry && typing {
            "Enter send   @name asks one   PgUp/Dn scroll   F2 full form   Ctrl+P actions   Esc commands"
        } else if reading {
            "Tab/Shift-Tab turns   PgUp/PgDn   Home/End   Esc back   q detach   / search"
        } else {
            "Up/Down select   Enter read   q detach   / search, delete"
        };
        let help = if owner {
            if entry && typing {
                help
            } else if reading {
                if view["phase"] == "open"
                    && room::commands(&view, native_enabled)
                        .iter()
                        .any(|(c, _)| *c == 'm')
                    && active.is_none()
                {
                    "Enter reply   [ ] answers   PgUp/Dn scroll   / search   v original   Tab actions   Esc back   q leave"
                } else {
                    "/ search   [ ] answers   PgUp/Dn scroll   v original   Tab actions   Enter select   Esc back   q leave"
                }
            } else {
                "/ search, delete   g new chat   7 Waiting for me   Up/Down thread   Enter read   Tab actions   q detach"
            }
        } else {
            help
        };
        let help = if owner && view.is_null() {
            "Press a shortcut or Tab then Enter   ? actions   q leave"
        } else if owner && w < 108 {
            narrow_help(entry && typing, room::unframed(), reading)
        } else {
            help
        };
        let title = if owner {
            let clock = if screen.left == 0 && matches!(field(&view["phase"]), "blind" | "open") {
                format!(
                    "   ·   {} turns   ·   {}",
                    view["remaining"],
                    reading::time_left(&view)
                )
            } else {
                String::new()
            };
            let updates = view["unread"]
                .as_u64()
                .filter(|n| *n > 0)
                .map(|n| format!("   ·   {n} new   [,] Catch up"))
                .unwrap_or_default();
            let engine = if native_enabled {
                "Native enabled"
            } else {
                "Manual engine"
            };
            // Inside a thread with an order switch the header names the order and
            // its key. While typing, O is a letter: Esc comes first.
            let head = if reading
                && room::commands(&view, native_enabled)
                    .iter()
                    .any(|(c, _)| *c == 'O')
            {
                let key = if entry && typing {
                    "Esc, Shift+O"
                } else {
                    "Shift+O"
                };
                let order = reading::order_label(&view);
                if w < 108 {
                    // ponytail: a narrow header drops the engine mode, [5] still shows it.
                    format!("GLADSHEIM · [{key}] Order: {order}")
                } else {
                    format!("GLADSHEIM   ROOM   ·   [{key}] Order: {order}   ·   {engine}")
                }
            } else {
                format!("GLADSHEIM   ROOM   ·   {engine}")
            };
            format!(
                "{head}   ·   {} thread{}{}{clock}{updates}   [?] Help   [z] Groups{}",
                total,
                if total == 1 { "" } else { "s" },
                if raw { "   ·   Original text" } else { "" },
                if view["id"].is_string() {
                    "   [5] Status & evidence"
                } else {
                    ""
                }
            )
        } else {
            title
        };
        let engine = super::ENGINE_BUILD
            .lock()
            .map(|b| b.clone())
            .unwrap_or_default();
        let columns = usize::from(w);
        let (title, stamp) = header(&title, super::BUILD, &engine, columns);
        screen.workspace(&title, items, index, &view, demo);
        let size = stamp.chars().count();
        screen.put(
            columns.saturating_sub(size + 2),
            0,
            size,
            &stamp,
            layout::MUTED,
        );
        for (i, line) in lines.iter().enumerate().skip(offset).take(page) {
            let focused = (if matches!(demo, Some(Step::Challenge)) {
                Some(action)
            } else {
                focus
            })
            .is_some_and(|n| turns.get(n) == Some(&i));
            let style = if focused || selected == Some(i) {
                ACTIVE
            } else if let Some(n) = turns.iter().position(|&t| t == i) {
                // One colour per seat. ponytail: six colours, then they repeat.
                const SEAT: [&str; 6] = [
                    BLUE,
                    ACCENT,
                    "\x1b[1;95m",
                    "\x1b[1;92m",
                    "\x1b[1;91m",
                    "\x1b[1;97m",
                ];
                let seat = field(&view["jobs"][n]["seat"]);
                SEAT[seat
                    .bytes()
                    .next()
                    .map_or(0, |b| usize::from(b.saturating_sub(b'a')))
                    % 6]
            } else if headers.contains(&i) {
                GOLD
            } else if !raw {
                reading::syntax(line)
            } else {
                ""
            };
            if focused {
                screen.line(i - offset, &format!("> {line}"), style);
            } else {
                screen.line(i - offset, line, style);
            }
        }
        if entry {
            let to = match view["participants"].as_array().map_or(2, Vec::len) {
                1 => "Message",
                2 => "Message to both",
                _ => "Message to all",
            };
            let to = match room::addressee(&view, drafts.message(&room_id)) {
                Some(to) => to,
                None if view["mattermost"].is_string() => {
                    "Shared · question and replies go to the original Mattermost thread".into()
                }
                None => to.into(),
            };
            let label = if typing {
                format!(
                    "{to}   ·   {}   ·   Esc commands",
                    send_keys(room::unframed())
                )
            } else {
                format!("{to}   ·   m or Enter to write")
            };
            screen.panel(
                screen.left,
                screen.top + page + 1,
                screen.width + 5,
                screen.input,
                &label,
            );
            for (i, row) in input_rows.iter().enumerate() {
                screen.line(page + 2 + i, row, if typing { "" } else { BLUE });
            }
        }
        let commands = if owner {
            let mut keys = room::commands(&view, native_enabled);
            if view["phase"] == "open"
                && !view["mattermost"].is_string()
                && home.join("mattermost.json").is_file()
            {
                keys.insert(1, ('M', "Share to Mattermost"));
            }
            let pending = drafts.pending(&view);
            for (key, label) in &mut keys {
                if *key == 'm' && (pending || drafts.returned(&room_id)) {
                    *label = "Review draft";
                }
                if *key == '+' && pending {
                    *label = "Edit draft";
                }
            }
            keys
        } else {
            Vec::new()
        };
        // Order leads the bar and the palette. `commands` keeps its own order and
        // stays the one list of what is allowed here.
        let order = format!("Order: {}", reading::order_label(&view));
        let mut listed: Vec<(char, &str)> = commands.clone();
        listed.sort_by_key(|(key, _)| *key != 'O');
        // The index keeps the short label: its status column names the order.
        let mut bar = listed.clone();
        if let Some(first) = listed.first_mut().filter(|(key, _)| *key == 'O') {
            first.1 = &order;
        }
        // Inside a thread the bar keeps to what moves that thread on. A closed
        // thread has nothing of the kind and offers how to start the next one.
        let inside: Vec<(char, &str)> = listed
            .iter()
            .copied()
            .filter(|(key, _)| !SIDE.contains(*key))
            .collect();
        if reading && !inside.is_empty() {
            bar = inside;
        }
        if low || !bar.iter().any(|(c, _)| Some(*c) == active) {
            active = None;
        }
        let mut hits = Vec::new();
        let buttons = if owner {
            let manual = (!native_enabled).then(|| by_hand(&view)).flatten();
            let message = if notice.is_empty() && !activity.is_empty() {
                &activity
            } else if !compatible && notice.is_empty() {
                "Engine mismatch. Finish work, run gladsheim shutdown, then reopen with this build."
            } else if let Some(manual) = manual.as_ref().filter(|_| notice.is_empty()) {
                manual
            } else {
                &notice
            };
            hits = screen.actions(&bar, message, help, active);
            Vec::new()
        } else {
            screen.footer(demo, help, action)
        };
        let frame = screen.finish();
        if frame != previous {
            let mut out = io::stdout().lock();
            out.write_all(frame.as_bytes())?;
            out.flush()?;
            previous = frame;
        }
        if event::poll(Duration::from_millis(800))? {
            let read = event::read()?;
            let mut quick = false;
            let can_write = commands.iter().any(|(c, _)| *c == 'm');
            // F2 opens the full form with the typed text, from either mode.
            let mut form = entry
                && matches!(&read, Event::Key(k) if k.kind == event::KeyEventKind::Press && k.code == KeyCode::F(2))
                && can_write;
            if !form && entry && typing {
                match &read {
                    // Asked first, so that a look at the room leaves no empty draft.
                    read if typed(&mut String::new(), read) => {
                        typed(drafts.input(&room_id), read);
                        continue;
                    }
                    Event::Key(k) if k.kind == event::KeyEventKind::Press => match k.code {
                        KeyCode::Char(_) if !palette_key(k) => continue,
                        KeyCode::Esc => {
                            typing = false;
                            written = None;
                            continue;
                        }
                        KeyCode::Enter => {
                            if drafts.message(&room_id).trim().is_empty() {
                                continue;
                            }
                            if !can_write {
                                let unclear = view["jobs"].as_array().is_some_and(|jobs| {
                                    jobs.iter().any(|j| j["state"] == "uncertain")
                                });
                                notice = match view["can"]["ask"].as_str() {
                                    Some("paused") if unclear => "An answer is missing. Esc, then k settles it and u resumes. Your text stays here.",
                                    Some("paused") => "Room paused. Esc, then u resumes it. Your text stays here.",
                                    Some("expired") => "Time expired. Esc, then l adds time. Your text stays here.",
                                    Some("budget") => "Too few turns left to ask everyone. Esc, then l adds turns. Your text stays here.",
                                    _ => "Answers are still pending. Your text stays here.",
                                }
                                .into();
                                // A pasted line break arrives as Enter and belongs to the text.
                                if room::unframed() {
                                    drafts.input(&room_id).push('\n');
                                }
                                continue;
                            }
                            // Consoles that deliver a paste as keystrokes would send after
                            // its first line: there Enter opens the form, which sends with F2.
                            drafts.inline_enter = true;
                            quick = true;
                        }
                        KeyCode::Tab if room::unframed() => {
                            drafts.input(&room_id).push_str("    ");
                            continue;
                        }
                        KeyCode::Tab | KeyCode::BackTab => typing = false,
                        _ => {}
                    },
                    _ => {}
                }
            }
            let code = match read {
                _ if quick || form => KeyCode::Char('m'),
                Event::Key(k) if k.kind == event::KeyEventKind::Press && palette_key(&k) => {
                    KeyCode::Char(PALETTE)
                }
                Event::Key(k) if k.kind == event::KeyEventKind::Press && chord(&k) => continue,
                Event::Key(k) if k.kind == event::KeyEventKind::Press => k.code,
                Event::Mouse(m)
                    if m.kind == MouseEventKind::Down(MouseButton::Left)
                        && let Some((_, _, _, key)) =
                            hits.iter().find(|(row, start, end, _)| {
                                usize::from(m.row) == *row
                                    && (*start..*end).contains(&usize::from(m.column))
                            }) =>
                {
                    KeyCode::Char(*key)
                }
                Event::Mouse(m) => match m.kind {
                    MouseEventKind::Down(MouseButton::Left)
                        if demo.is_none() && m.row == 3 && usize::from(m.column) < screen.left =>
                    {
                        KeyCode::Char('/')
                    }
                    MouseEventKind::ScrollUp => KeyCode::Up,
                    MouseEventKind::ScrollDown => KeyCode::Down,
                    MouseEventKind::Down(MouseButton::Left)
                        if m.column > 0
                            && usize::from(m.column) < screen.left.saturating_sub(2) =>
                    {
                        if demo.is_none()
                            && let Some((_, target)) =
                                screen.rooms.iter().find(|(y, _)| *y == usize::from(m.row))
                        {
                            search.returning = false;
                            selection = Some(field(&items[*target]["id"]).to_owned());
                            reading = true;
                            jump_unread = owner;
                            offset = 0;
                            follow = false;
                            focus = None;
                        }
                        continue;
                    }
                    MouseEventKind::Down(MouseButton::Left)
                        if m.column >= margin && m.column - margin < width as u16 =>
                    {
                        if let Some((_, _, key)) = buttons.iter().find(|(row, len, _)| {
                            *row == m.row && usize::from(m.column - margin) < *len
                        }) {
                            return Ok(*key);
                        }
                        if usize::from(m.row) < screen.top
                            || usize::from(m.row) - screen.top >= page
                        {
                            continue;
                        }
                        let pos = offset + usize::from(m.row) - screen.top;
                        if !reading && let Some(&target) = visible.get(pos) {
                            selection = Some(field(&items[target]["id"]).to_owned());
                            reading = true;
                            jump_unread = owner;
                            follow = false;
                            continue;
                        }
                        if let Some(n) = turns.iter().position(|&i| i == pos) {
                            match demo {
                                Some(Step::Challenge) if n < buttons.len() => action = n,
                                None => focus = Some(n),
                                _ => {}
                            }
                        }
                        continue;
                    }
                    _ => continue,
                },
                _ => continue,
            };
            if lost_room
                && !matches!(
                    code,
                    KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::Enter
                        | KeyCode::Esc
                        | KeyCode::Char('/' | 'q')
                )
            {
                continue;
            }
            notice.clear();
            let code = match code {
                KeyCode::F(n @ 7..=12) if owner => shortcuts
                    .get(&format!("F{n}"))
                    .copied()
                    .map_or(code, KeyCode::Char),
                _ => code,
            };
            if owner && matches!(code, KeyCode::Char('?') | KeyCode::F(1)) {
                let mut text = String::from(
                    "Navigation\n/   Find threads, F5 includes published text\n[ ]   Jump between answers\nShift+L   Last read answer\nv   Original text\nTab / Shift-Tab   Select actions\nCtrl+P   All actions by name: type to filter, Up/Down mark, Enter run\n         Taken by your terminal? Click the title of Your actions.\nEsc   Back     q   Leave\n\nAvailable here\n",
                );
                let linked = w >= 80 && view["mattermost"].is_string();
                for (key, label) in &commands {
                    let aliases = shortcuts
                        .iter()
                        .filter(|(_, k)| *k == key)
                        .map(|(f, _)| format!(" / {f}"))
                        .collect::<String>();
                    text += &room::help_line(&key.to_string(), &aliases, label, linked);
                }
                text += "\nComposing\n";
                text += &room::message_keys(native_enabled);
                text += "\nTab   Edit settings\nF4   Roles and sources when available\n";
                text += room::help_line("F6", "", "Inspect context", linked).trim_end();
                previous.clear();
                room::help(&text)?;
                continue;
            }
            let back_to_hits =
                reading && search.returning && code == KeyCode::Esc && active.is_none();
            if demo.is_none() && (code == KeyCode::Char('/') || back_to_hits) {
                if reading && let Some(id) = &selection {
                    search.positions.insert(id.clone(), (offset, focus));
                }
                if !back_to_hits {
                    search = browse::Search::default();
                }
                previous.clear();
                active = None;
                match browse::open(&mut search, home, selection.as_deref(), color, owner) {
                    Ok(Some(id)) => {
                        selection = Some(id);
                        reading = true;
                        let saved = selection.as_ref().and_then(|id| search.positions.get(id));
                        bottom = usize::MAX;
                        jump_unread = saved.is_none();
                        (offset, focus) = saved.copied().unwrap_or_default();
                        follow = false;
                    }
                    Ok(None) => search.returning = false,
                    Err(error) => {
                        search.returning = false;
                        notice = error.to_string()
                    }
                }
                continue;
            }
            let code = if owner {
                match (code, active) {
                    (KeyCode::Tab | KeyCode::BackTab, _) if low => KeyCode::Char(PALETTE),
                    (KeyCode::Tab | KeyCode::BackTab, _) => {
                        let len = bar.len();
                        let prev = bar.iter().position(|(c, _)| Some(*c) == active);
                        let next = if code == KeyCode::Tab {
                            prev.map_or(0, |i| (i + 1) % len)
                        } else {
                            prev.map_or(len - 1, |i| (i + len - 1) % len)
                        };
                        active = Some(bar[next].0);
                        continue;
                    }
                    (KeyCode::Enter, Some(c)) => KeyCode::Char(c),
                    (KeyCode::Enter, None) if entry || reading && can_write => {
                        if entry && can_write && drafts.returned(&room_id) {
                            if !drafts.pending(&view) {
                                typing = true;
                                continue;
                            }
                            form = true;
                        }
                        KeyCode::Char('m')
                    }
                    (KeyCode::Esc, Some(_)) => {
                        active = None;
                        continue;
                    }
                    _ => {
                        active = None;
                        code
                    }
                }
            } else {
                code
            };
            // Every action allowed here, by name. A choice takes the path of its key.
            let code = if owner && code == KeyCode::Char(PALETTE) {
                previous.clear();
                match room::palette(native_enabled, &listed, &shortcuts)? {
                    // As F2: the form opens with the typed text. Nothing is sent from here.
                    Some('m') if entry && !drafts.returned(&room_id) => {
                        form = true;
                        KeyCode::Char('m')
                    }
                    Some(key) => KeyCode::Char(key),
                    None => continue,
                }
            } else {
                code
            };
            // Ask one participant: pick from the roster, then go on typing.
            if entry && code == KeyCode::Char('@') && commands.iter().any(|(c, _)| *c == '@') {
                previous.clear();
                active = None;
                match room::ask(&view, drafts.message(&room_id)) {
                    Ok(Some(message)) => {
                        *drafts.input(&room_id) = message;
                        typing = true;
                    }
                    Ok(None) => (),
                    Err(e) => notice = format!("Error  {e:#}"),
                }
                continue;
            }
            // Additions that came back have their own form. Enter and F2 stay with the message field.
            let code = if !quick
                && !form
                && code == KeyCode::Char('m')
                && drafts.returned(&room_id)
                && can_write
            {
                KeyCode::Char(room::RETURNED)
            } else {
                code
            };
            // A pending draft is reviewed in the form, as its label says. Until the form
            // can send, the text goes on in the field.
            if entry
                && !quick
                && !form
                && code == KeyCode::Char('m')
                && (!drafts.pending(&view) || !can_write)
            {
                typing = true;
                written = Some(room_id.clone());
                active = None;
                continue;
            }
            if owner
                && let KeyCode::Char(key) = code
                // Keep the old 3 shortcut and user-defined aliases working.
                && (matches!(key, '3' | room::RETURNED) || commands.iter().any(|(c, _)| *c == key))
            {
                active = None;
                previous.clear();
                let selected_answer = focus.filter(|&i| {
                    turns
                        .get(i)
                        .is_some_and(|&row| row >= offset && row < offset + page)
                });
                match room::perform(
                    home,
                    &view,
                    key,
                    native_enabled,
                    &mut drafts,
                    selected_answer,
                ) {
                    Ok(Some((id, message))) => {
                        let same = selection.as_ref() == Some(&id);
                        turns_before = (same && !quick && key != '!').then_some(turns.len());
                        jump_latest = key == '!' || (key == 's' && view["phase"] == "open");
                        if !same {
                            search.returning = false;
                        }
                        // Pausing or renaming keeps the page. Revealed answers start at the
                        // top, and a point's new status is shown there.
                        if !(same && reading) || view["phase"] == "blind" || key == 'j' {
                            offset = 0;
                            follow = false;
                            focus = None;
                        }
                        selection = Some(id);
                        notice = message;
                        reading = true;
                        follow = follow && key != 's' || quick || key == '!';
                        if quick {
                            // Started with the command keys: back to them after each message.
                            typing = typing_default;
                            focus = None;
                        }
                    }
                    Ok(None) => (),
                    Err(e) => notice = format!("Error  {e:#}"),
                }
                drafts.inline_enter = false;
                continue;
            }
            if let Some(step) = demo {
                let choices = step.buttons();
                let count = choices.len();
                match code {
                    KeyCode::Enter => return Ok(choices[action].0),
                    KeyCode::Char(key) if choices.iter().any(|&(c, _)| c == key) => return Ok(key),
                    KeyCode::Tab | KeyCode::Right | KeyCode::BackTab | KeyCode::Left => {
                        action = if matches!(code, KeyCode::Tab | KeyCode::Right) {
                            (action + 1) % count
                        } else {
                            (action + count - 1) % count
                        };
                        if matches!(step, Step::Challenge)
                            && let Some(&row) = turns.get(action)
                        {
                            offset = row.min(last);
                            follow = false;
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            if reading {
                follow = code == KeyCode::End;
            }
            match code {
                KeyCode::Char('v') if owner => {
                    anchor = turns
                        .iter()
                        .rposition(|start| *start <= offset)
                        .map(|i| (i, offset - turns[i]));
                    if let Some(i) = focus
                        && turns
                            .get(i)
                            .is_some_and(|start| *start >= offset && *start < offset + page)
                    {
                        anchor = Some((i, 0));
                    }
                    raw = !raw;
                    reading = true;
                }
                KeyCode::F(9) | KeyCode::Char('L') if owner => {
                    if let Some(i) = view["jobs"].as_array().and_then(|js| {
                        js.iter()
                            .position(|j| j["job"] == view["last_read"] && j["answer"].is_string())
                    }) {
                        reading = true;
                        active = None;
                        follow = false;
                        focus = Some(i);
                        // The index has other rows above the answers.
                        anchor = Some((i, 0));
                        bottom = usize::MAX;
                        notice = "Last read   ·   ] next answer   , catch up".into();
                    } else {
                        notice = "No reading position saved in this thread.".into();
                    }
                }
                KeyCode::Char(ch @ ('[' | ']')) if owner && !turns.is_empty() => {
                    reading = true;
                    let n = if ch == ']' {
                        focus.map_or(usize::from(turns.len() > 1), |i| (i + 1) % turns.len())
                    } else {
                        focus.map_or(0, |i| (i + turns.len() - 1) % turns.len())
                    };
                    focus = Some(n);
                    anchor = Some((n, 0));
                    bottom = usize::MAX;
                }
                KeyCode::Esc if demo.is_some() => return Ok('q'),
                KeyCode::Esc if reading => {
                    typing = typing_default;
                    reading = false;
                    focus = None;
                    offset = 0;
                }
                KeyCode::Char('q') | KeyCode::Esc if owner => {
                    previous.clear();
                    match room::leave(home, &view) {
                        Ok(true) => {
                            // Only advance through the last answer in the rendered snapshot.
                            // The index view and interrupted reads leave the bookmark alone.
                            if reading
                                && offset == last
                                && let Some(j) = last_answer(&view)
                            {
                                let _ = call(
                                    home,
                                    Action::CatchUp {
                                        id: field(&view["id"]).to_owned(),
                                        through: Some(field(&j["job"]).to_owned()),
                                    },
                                );
                            }
                            return Ok('q');
                        }
                        Ok(false) => (),
                        Err(e) => notice = format!("Error  {e:#}"),
                    }
                }
                KeyCode::Char('q') | KeyCode::Esc => return Ok('q'),
                KeyCode::Enter if selection.is_some() => {
                    jump_unread = owner && !reading;
                    reading = true;
                }
                KeyCode::Tab | KeyCode::BackTab if reading && !turns.is_empty() => {
                    let len = turns.len();
                    let n = if code == KeyCode::Tab {
                        focus.map_or(0, |i| (i + 1) % len)
                    } else {
                        focus.map_or(len - 1, |i| (i + len - 1) % len)
                    };
                    focus = Some(n);
                    offset = turns[n].min(last);
                }
                KeyCode::Up if reading => offset = offset.saturating_sub(1),
                KeyCode::Down if reading => offset += 1,
                KeyCode::PageUp if reading => offset = offset.saturating_sub(page),
                KeyCode::PageDown if reading => offset += page,
                KeyCode::Home if reading => offset = 0,
                KeyCode::End if reading => offset = last,
                KeyCode::Up | KeyCode::Down if !items.is_empty() => {
                    let i = if code == KeyCode::Up {
                        index.saturating_sub(1)
                    } else {
                        (index + 1).min(items.len() - 1)
                    };
                    selection = Some(field(&items[i]["id"]).to_owned());
                }
                _ => {}
            }
        }
    }
}

fn send_keys(unframed: bool) -> &'static str {
    if unframed {
        "Enter review, then F2 sends"
    } else {
        "Enter send"
    }
}

/// The footer below 108 columns. While typing, letters belong to the message.
fn narrow_help(typing: bool, unframed: bool, reading: bool) -> &'static str {
    if typing && unframed {
        "Enter review, then F2 sends  PgUp/Dn read  Ctrl+P actions  Esc commands"
    } else if typing {
        "Enter send  @name asks one  PgUp/Dn read  F2 full form  Esc commands"
    } else if reading {
        "[ ] answers  PgUp/Dn read  / search  Tab actions  Esc back  q leave"
    } else {
        "Up/Down thread  Enter open  / search, delete  g new chat  Tab actions  q leave"
    }
}

/// The title and the build stamp for one row. Which build is this window, and is
/// the engine another one? A narrow header names only the commits and cuts the title.
/// Its first part stays whole unless the engine differs.
fn header(title: &str, own: &str, engine: &str, columns: usize) -> (String, String) {
    let stamp = |own: &str, engine: &str| match engine {
        e if e == own => own.to_owned(),
        "" => format!("{own}   engine older"),
        e => format!("{own}   engine {e}"),
    };
    let commit = |build: &str| build.rsplit(' ').next().unwrap_or(build).to_owned();
    let full = stamp(own, engine);
    let stamp = if title.chars().count() + full.chars().count() + 6 < columns {
        full
    } else {
        stamp(&commit(own), &commit(engine))
    };
    let left = columns.saturating_sub(stamp.chars().count() + 5);
    let first = title.split("   ·   ").next().unwrap_or_default();
    if own == engine && first.chars().count() > left {
        return (title.into(), String::new());
    }
    (clip(title, left), stamp)
}

/// Without models the owner carries the text. The command must fit 74 columns.
fn by_hand(view: &Value) -> Option<String> {
    let open = matches!(field(&view["phase"]), "blind" | "open")
        && view["paused"] != true
        && view["remaining"].as_i64().is_some_and(|n| n > 0);
    let job = view["jobs"]
        .as_array()?
        .iter()
        .find(|j| open && j["state"] == "ready" && gladsheim_core::delivery::startable(view, j));
    match job {
        Some(job) => Some(format!(
            "By hand: gladsheim prompt {} {} · With --id-only it names the JOB for gladsheim reply JOB - · Models: room --enable-native",
            field(&view["id"]),
            field(&job["seat"])
        )),
        None => (view["phase"] == "blind").then(|| {
            "CLI handoffs only. Start a fresh engine with room --enable-native for models.".into()
        }),
    }
}
fn last_answer(view: &Value) -> Option<&Value> {
    view["jobs"]
        .as_array()?
        .iter()
        .filter(|j| j["state"] == "done" && j["answer"].is_string() && j["omission"].is_null())
        .max_by_key(|j| j["answer_seq"].as_i64())
}

fn field(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn wrap(s: &str, width: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthChar;
    let mut rows = Vec::new();
    for line in s.split('\n') {
        let mut row = String::new();
        let mut used = 0;
        for c in line
            .replace('\t', "    ")
            .chars()
            .filter(|c| !c.is_control())
        {
            let n = c.width().unwrap_or(0);
            if used + n > width && !row.is_empty() {
                let split = row.rfind(' ').map_or(0, |i| i + 1);
                if split > 0 && !row[..split].trim().is_empty() && c != ' ' {
                    let rest = row.split_off(split);
                    rows.push(row);
                    row = rest;
                    used = row.chars().filter_map(UnicodeWidthChar::width).sum();
                }
                if used + n > width {
                    rows.push(std::mem::take(&mut row));
                    used = 0;
                }
            }
            if n <= width {
                row.push(c);
                used += n;
            }
        }
        rows.push(row);
    }
    rows
}

fn clip(s: &str, width: usize) -> String {
    wrap(s.lines().next().unwrap_or(""), width)
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn details(
    v: &Value,
    screen: &Screen,
    rows: &mut Vec<String>,
    turns: &mut Vec<usize>,
    headers: &mut Vec<usize>,
    reading: bool,
    raw: bool,
) {
    let width = screen.width;
    if v["continuation"]["step"].is_number() || v["continuation_reason"].is_string() {
        rows.extend(wrap(&provider_limits::scheduled(v), width));
    }
    if let Some(table) = v["criterion_table"].as_str() {
        rows.extend(wrap(table, width));
    }
    // Leave room for the last answer, seat headers and the input field.
    let live_rows = if reading && (raw || !screen.owner) {
        usize::MAX
    } else {
        let writers = v["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|j| j["progress"]["partial"].is_string())
            .count()
            .max(1);
        (screen.page.saturating_sub(9).min(6) / writers).max(1)
    };
    let mut text = String::new();
    let open_step = gladsheim_core::forseti::choices::read(v, None)
        .ok()
        .filter(|step| step["open"] == true);
    if v["project_test"]["running"] == true {
        rows.extend(wrap("Project test running", width));
    } else if let Some(summary) = v["project_test"]["summary"].as_str() {
        rows.extend(wrap(
            &format!(
                "{}\n{}",
                gladsheim_core::work::test_line(summary),
                field(&v["project_test"]["output"])
            ),
            width,
        ));
    }
    if reading && !matches!(field(&v["purpose"]), "chat" | "brainstorm") {
        headers.push(rows.len());
        rows.extend(wrap(field(&v["question"]), width));
        // A review of one claim sends its own request.
        let opening = &v["jobs"][0];
        if opening["discussion"].is_null()
            && let Some(asked) = opening["question"].as_str()
            && asked != field(&v["question"])
        {
            rows.extend(wrap(&format!("\nSent to the reviewers\n{asked}\n"), width));
        }
        rows.extend(wrap(
            &format!(
                "{}   ·   {} turns left{}",
                reading::phase(v),
                v["remaining"],
                if v["purpose"] == "review" {
                    format!("   ·   Commit {}", clip(field(&v["revision"]), 12))
                } else {
                    String::new()
                }
            ),
            width,
        ));
    }
    if v["implementation"].is_object() {
        let a = &v["implementation"];
        let status = if a["pause"] == true && a["state"] == "running" {
            "pausing after this turn"
        } else {
            field(&a["state"])
        };
        let msg = format!(
            "Implementation · {status} · {}   [8] Details and controls\n{}",
            field(&a["next"]),
            field(&a["message"])
        );
        rows.extend(wrap(&msg, width));
        if let Some(summary) = a["summary"].as_str() {
            rows.extend(wrap(&format!("Writer summary · {summary}"), width));
        }
        if let Some(reason) = a["acceptance_reason"].as_str() {
            rows.extend(wrap(&format!("Acceptance reason · {reason}"), width));
        }
        if let Some(reason) = a["reason"].as_str() {
            rows.extend(wrap(
                &format!("{reason} · {}", field(&a["next_step"])),
                width,
            ));
        }
        if a["progress"].is_object() {
            rows.extend(wrap(&step(&a["progress"], width, live_rows), width));
        }
    }
    for p in v["points"].as_array().into_iter().flatten() {
        rows.extend(wrap(
            &format!(
                "P{} · {} · {}",
                p["number"],
                field(&p["status"]),
                match p["missing_source"].as_str() {
                    Some(source) => format!("Not checkable · missing {source}"),
                    None => clip(field(&p["excerpt"]), 64),
                }
            ),
            width,
        ));
        if let Some(note) = p["place_note"].as_str() {
            rows.extend(wrap(note, width));
        }
        if let Some(day) = p["decisions"]
            .as_array()
            .and_then(|d| d.last())
            .and_then(|d| d["revisit"].as_str())
        {
            rows.push(format!("Revisit {day}"));
        }
    }
    let record = |rows: &mut Vec<String>, headers: &mut Vec<usize>| {
        if let Some(decision) = v["decision"].as_str() {
            rows.push(String::new());
            headers.push(rows.len());
            rows.push("Decision".into());
            rows.extend(wrap(decision, width));
            if let Some(day) = v["record"]["revisit"].as_str() {
                rows.push(format!("Revisit {day}"));
            }
            if let Some(evidence) = v["evidence"].as_str() {
                rows.extend(wrap(&format!("Evidence · {evidence}"), width));
            }
            if let Some(objection) = v["record"]["objection"].as_str() {
                rows.extend(wrap(&format!("Remaining objection · {objection}"), width));
            }
        }
    };
    if !reading {
        record(rows, headers);
    }
    if let Some(origin) = v["setup"]["prior_context"].as_str() {
        rows.extend(wrap(
            &format!("Prior context · {origin}. Earlier copies remain."),
            width,
        ));
    }
    if let Some(pair) = v.get("same_model_pair") {
        rows.extend(wrap(
            if pair["separate_sessions"] == true {
                "A and B requested the same model in separate sessions."
            } else {
                "A and B requested the same model. Separate sessions unverified."
            },
            width,
        ));
    }
    for (index, job) in v["jobs"].as_array().into_iter().flatten().enumerate() {
        rows.extend(wrap(&text, width));
        text.clear();
        let seat = field(&job["seat"]);
        if let Some(criteria) = job["setup"]["criteria"].as_str() {
            rows.extend(wrap(&format!("Acceptance criteria   {criteria}"), width));
        }
        if let Some(sources) = job["setup"]["sources"].as_array() {
            if !sources.is_empty() {
                rows.extend(wrap(
                    &format!(
                        "Shared sources   ·   {}",
                        sources
                            .iter()
                            .map(|s| field(&s["label"]))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    width,
                ));
            } else if index > 0
                && v["jobs"].as_array().unwrap()[..index]
                    .iter()
                    .rev()
                    .find_map(|j| j["setup"]["sources"].as_array())
                    .is_some_and(|s| !s.is_empty())
            {
                rows.push(
                    "Sources removed from future prompts. Already shared copies remain.".into(),
                );
            }
        }
        if job["discussion"]["first"] == true {
            headers.push(rows.len());
            rows.extend(wrap(
                &format!(
                    "You to {}   ·   {}",
                    match v["participants"].as_array().map(Vec::len) {
                        Some(1) => "A",
                        Some(3..) => "all",
                        _ => "both",
                    },
                    field(&job["discussion"]["summary"])
                ),
                width,
            ));
            // The first Git question is already the title of the thread.
            if !reading
                || index != 0
                || job["question"] != v["question"]
                || matches!(field(&v["purpose"]), "chat" | "brainstorm")
            {
                rows.extend(wrap(field(&job["question"]), width));
            }
            rows.push(String::new());
        } else if (index >= v["participants"].as_array().map_or(2, Vec::len)
            || job["room_reply"].is_boolean())
            && job["repeat"] != true
            && job["discussion"].is_null()
        {
            headers.push(rows.len());
            let scope =
                if job["point_questions"].is_array() || job["point"]["material"] == "argument" {
                    "argument only · in room"
                } else if job["point"]["material"] == "original" {
                    "original Git checkout · in room"
                } else if job["room_reply"] == true {
                    "in room"
                } else {
                    "outside room history"
                };
            let report = gladsheim_core::mention::is_report(job);
            // The seat can have another client by now.
            let from = match job["asked_by"].as_str() {
                Some(_) if report => reading::author(v, job),
                Some(asker) => v["jobs"].as_array().unwrap()[..index]
                    .iter()
                    .rfind(|j| j["seat"] == asker && j["answer"].is_string())
                    .map_or_else(|| name(v, asker), |j| reading::author(v, j)),
                None => "You".into(),
            };
            let recipient = if job["voice"].is_object() || job["native"].is_object() {
                reading::author(v, job)
            } else {
                name(v, seat)
            };
            if report {
                rows.push(format!("{from} reports   ·   {scope}"));
            } else {
                rows.push(format!("{from} to {recipient}   ·   {scope}"));
                rows.extend(wrap(&followup(v, job), width));
            }
            rows.push(String::new());
        }
        turns.push(rows.len());
        let state = match field(&job["state"]) {
            "done" if job["voice"].is_object() && job["omission"].is_string() => {
                if gladsheim_core::voice::withdrawn(job) {
                    "Withdrawn"
                } else {
                    "No answer"
                }
            }
            "reserved" if job["native"]["state"] == "started" => "Working",
            "reserved" => "Waiting for delivery",
            "done" if job["omission"] == "passed" => "Passed",
            "done" if job["omission"] == "missing" && job["repeated"] == true => {
                "Missing · asked again below"
            }
            "done" if job["omission"] == "missing" => "Missing · incomplete review",
            "done" if job["answer"].is_string() => "Answered",
            "done" if v["phase"] == "stopped" => "Closed",
            "done" => "Ready",
            "ready"
                if v["participants"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|p| p["seat"] == job["seat"] && p["session"] == true)
                }) =>
            {
                "Waiting for its session"
            }
            "ready" => "Awaiting start",
            "waiting" => "Waiting for first reply",
            "uncertain" if provider_limits::refused(job) => "Provider limit",
            "uncertain" => "Check delivery",
            other => other,
        };
        let label = field(&v["reviewers"][seat]);
        let mut who = if label.eq_ignore_ascii_case(seat) {
            String::new()
        } else {
            format!("{label}   ")
        };
        if job["voice"].is_object() {
            who = format!("{} · fresh client   ", reading::author(v, job));
        }
        if let Some(role) = job["role"].as_str() {
            who += &format!("{role}   ");
        }
        if let Some(run) = job.get("native") {
            who += &format!(
                "{} · {} · {}   ",
                field(&run["provider"]),
                field(&run["model"]),
                field(&run["effort"])
            );
        }
        if job["native"]["family_mismatch"] == true {
            who += &format!("{}   ", field(&job["native"]["model_note"]));
        }
        // A named participant is shown by name; the seat letter stays the fallback.
        let letter = if label.eq_ignore_ascii_case(seat) {
            format!("{}   ", seat.to_uppercase())
        } else {
            String::new()
        };
        // The answer itself ends with its coverage. Only a missing one needs a word.
        let gap = if job["coverage"] == json!({}) {
            format!("   {}", field(&job["coverage_text"]))
        } else {
            String::new()
        };
        // Extra rows would push the newest answer out of a small terminal.
        let mut load = String::new();
        if job["native"]["context"]["percent"].is_u64() {
            load = format!("   {}", field(&job["native"]["context_text"]));
        }
        if job["native"]["compacted"] == true {
            load += "   Session compacted";
        }
        text.push_str(&format!("{letter}{who}{state}{gap}{load}\n"));
        for a in job["additions"].as_array().into_iter().flatten() {
            text.push_str(&format!("Owner addition · {}\n", field(&a["state"])));
            if let Some(body) = a["text"].as_str() {
                text.push_str(body);
                text.push('\n');
            }
        }
        if let Some(worker) = job["stop_worker"].as_str() {
            text.push_str(match worker {
                "finished" => "Local worker ended. Provider cancellation unconfirmed.\n",
                "active" => "Stopping local worker. Provider cancellation unconfirmed.\n",
                _ => "Local stop unconfirmed. Inspect delivery before continuing.\n",
            });
        }
        text.push_str(&provider_limits::lines(&job["limits"]));
        if v["continuation"]["job"] == job["job"] && v["continuation"].is_object() {
            text.push_str(&provider_limits::scheduled(v));
        } else if let Some(message) = clients::outcome(job) {
            text.push_str(&message);
            text.push('\n');
        } else if provider_limits::refused(job) && job["state"] == "uncertain" {
            text.push_str("No automatic retry. Check delivery before continuing.\n");
        } else if job["failure"] == "too_large" {
            text.push_str("Client output too large. No assessment received.\n");
        } else if job["failure"] == "empty" {
            text.push_str("Empty reply. No assessment received.\n");
        } else if job["failure"] == "sandbox" {
            text.push_str(if job["vm"] == true {
                crate::native::sandbox::ERROR
            } else {
                crate::native::codex::PROBE_ERROR
            });
            text.push('\n');
        } else if job["failure"] == "timeout" {
            text.push_str("Time limit reached. No assessment received.\n");
        } else if job["state"] == "uncertain"
            && job["stop_worker"].is_null()
            && job["login_required"] != true
        {
            text.push_str("No verified reply. Check the client before retrying.\n");
        }
        if job["login_required"] == true && clients::outcome(job).is_none() {
            text.push_str(&format!(
                "Sign-in failed. {} on the engine host. Check delivery before retrying.\n",
                if job["vm"] == true {
                    crate::native::sandbox::LOGIN
                } else {
                    clients::login(field(&job["native"]["provider"]))
                }
            ));
        }
        if job["answer"].is_string() && job["native"]["usage_reported"] == false {
            text.push_str("Usage unknown\n");
        }
        if let Some(status) = job["delivery_status"].as_str() {
            text.push_str(match status {
                "sent" => "Mattermost · sent to original thread\n",
                "queued" => "Mattermost · queued for original thread\n",
                "uncertain" => "Mattermost · missing receipt. Check thread before retrying.\n",
                _ => "Mattermost · held. Check original post and audience.\n",
            });
        }
        if job["native"]["state"] == "manual_recovery" {
            text.push_str("Manually recovered answer\n");
        }
        if job["progress"].is_object() {
            text.push_str(&format!("{}\n", step(&job["progress"], width, live_rows)));
        }
        if let Some(answer) = job["answer"].as_str() {
            if raw {
                text.push_str(answer)
            } else if let Some(step) = gladsheim_core::forseti::choices::rendered(v, job) {
                text.push_str(&step);
                if job["step_stopped"] == true {
                    text.push_str("\nThis step was stopped.");
                } else if open_step
                    .as_ref()
                    .is_some_and(|open| open["job"] == job["job"])
                {
                    text.push_str("\n! answers or stops this step.");
                }
            } else {
                text.push_str(&prose(answer));
            }
            text.push('\n');
            for seat in job["unasked"].as_array().into_iter().flatten() {
                text.push_str(&format!(
                    "\nNo turn for the question to {}: the limit per message or the turn budget is reached. Your next message opens new turns. l adds to the budget.\n",
                    name(v, field(seat))
                ));
            }
        } else if v["phase"] == "stopped" {
            text.push_str("Thread stopped. No further answers can be revealed.\n");
        } else if job["omission"].is_string() {
            text.push_str("No contribution from this turn.\n");
        } else if job["state"] == "done" {
            text.push_str("Answer hidden until reveal\n");
        } else if job["state"] == "uncertain" {
            text.push_str(&format!(
                "Check delivery with gladsheim recover {}\n",
                field(&job["job"])
            ));
        }
    }
    if reading && v["decision"].is_string() {
        rows.extend(wrap(&text, width));
        text.clear();
        record(rows, headers);
    }
    for (title, value) in [
        ("Owner", &v["record"]["owner"]),
        ("Scope", &v["record"]["scope"]),
        ("Follow-up", &v["record"]["follow_up"]),
        ("Acceptance", &v["record"]["acceptance"]),
    ] {
        if let Some(body) = value.as_str() {
            rows.extend(wrap(&text, width));
            text.clear();
            headers.push(rows.len());
            rows.push(title.into());
            text.push_str(&format!("{body}\n"));
        }
    }
    rows.extend(wrap(&text, width));
}

/// The running client's current step. Before the reveal only how many there were.
fn step(seen: &Value, width: usize, live_rows: usize) -> String {
    let quiet = seen["quiet"].as_u64().unwrap_or(0);
    let mut line = format!("Step {}", seen["steps"]);
    if let Some(last) = seen["last"].as_str() {
        line += &format!("   ·   {last}");
    }
    // Long thinking is normal. Say how long nothing was heard instead of guessing.
    if quiet >= 20 {
        line += &format!("   ·   {}:{:02} ago", quiet / 60, quiet % 60);
    }
    if seen["last"].is_string()
        && let Some(partial) = seen["partial"].as_str()
    {
        line += "   ·   Unfinished\n";
        let rows = wrap(partial.trim_end_matches('\n'), width);
        let start = rows.len().saturating_sub(live_rows);
        line += &rows[start..].join("\n");
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unfinished_answers_use_the_last_six_wrapped_rows() {
        let mut seen =
            json!({"steps":2,"last":"Writing","partial":"old\n123456789012345678901234567890"});
        let normal = step(&seen, 5, 6);
        assert!(normal.contains("Unfinished"));
        assert!(!normal.contains("old"));
        assert_eq!(normal.lines().count(), 7);
        assert!(step(&seen, 5, usize::MAX).contains("old"));
        seen["last"] = Value::Null;
        assert_eq!(step(&seen, 5, usize::MAX), "Step 2");
    }

    #[test]
    fn leaving_a_room_marks_the_latest_visible_answer_read() {
        let view = json!({"jobs":[
            {"job":"a","state":"done","answer":"later","answer_seq":2},
            {"job":"b","state":"done","answer":"first","answer_seq":1},
            {"job":"c","state":"done","omission":"passed","answer_seq":3}
        ]});
        assert_eq!(last_answer(&view).unwrap()["job"], "a");
    }

    #[test]
    fn a_long_title_leaves_room_for_the_build() {
        let title = "GLADSHEIM   ROOM   ·   ".repeat(6);
        for columns in [60, 80, 120] {
            let (short, stamp) = header(&title, "0.1.0 abc1234", "0.1.0 def5678", columns);
            assert_eq!(stamp, "abc1234   engine def5678");
            assert!(short.chars().count() + stamp.chars().count() + 5 <= columns);
            assert!(short.starts_with("GLADSHEIM"));
        }
        // The order and its key stay whole next to the usual build.
        let order = "GLADSHEIM · [Shift+O] Order: Round robin, B first   ·   1 thread";
        let same = header(order, "0.1.0 abc1234", "0.1.0 abc1234", 58);
        assert_eq!(same, (order.into(), String::new()));
        assert_eq!(
            header(order, "0.1.0 abc1234", "0.1.0 def5678", 58).1,
            "abc1234   engine def5678"
        );
        let (short, stamp) = header("GLADSHEIM", "0.1.0 abc1234", "0.1.0 abc1234", 80);
        assert_eq!(
            (short.as_str(), stamp.as_str()),
            ("GLADSHEIM", "0.1.0 abc1234")
        );
    }

    #[test]
    fn a_review_of_one_claim_shows_what_the_reviewers_get() {
        let shown = |asked: &str| {
            let view = json!({"phase":"blind","purpose":"review","question":"Is it safe?",
                "participants":[{"seat":"a"},{"seat":"b"}],
                "jobs":[{"seat":"a","state":"ready","question":asked},
                    {"seat":"b","state":"ready","question":asked}]});
            let screen = Screen::new(100, 30, false, false);
            let (mut rows, mut turns, mut headers) = (vec![], vec![], vec![]);
            details(
                &view,
                &screen,
                &mut rows,
                &mut turns,
                &mut headers,
                true,
                false,
            );
            rows.join("\n")
        };
        assert!(shown("Verify this quoted claim").contains("Verify this quoted claim"));
        assert!(!shown("Is it safe?").contains("Sent to the reviewers"));
    }

    fn transcript(jobs: Value) -> String {
        let view = json!({"phase":"open","purpose":"chat","question":"Q","remaining":4,
            "participants":[{"seat":"a","label":"A"},{"seat":"b","label":"B"}],"jobs":jobs});
        let screen = Screen::new(100, 60, false, false);
        let (mut rows, mut turns, mut headers) = (vec![], vec![], vec![]);
        details(
            &view,
            &screen,
            &mut rows,
            &mut turns,
            &mut headers,
            true,
            false,
        );
        rows.join("\n")
    }

    #[test]
    fn a_question_keeps_the_client_that_asked_it() {
        let turn = |seat: &str, provider: &str| {
            json!({"job":format!("{seat}-{provider}"),"seat":seat,"state":"done","question":"Q",
                "answer":"x","shared":true,"room_reply":true,
                "native":{"provider":provider,"state":"done"}})
        };
        let mut asked = turn("b", "codex");
        asked["asked_by"] = json!("a");
        asked["question"] = json!("Which queue?");
        let text = transcript(json!([turn("a", "claude"), asked, turn("a", "codex")]));
        assert!(text.contains("Claude (A) to Codex (B)"), "{text}");
    }

    #[test]
    fn only_the_owner_withdraws_a_request() {
        let voice = |state: &str| {
            transcript(
                json!([{"job":"v","seat":"a","state":"done","omission":"missing",
                "question":"Q","voice":{"kind":"moderator"},"native":{"provider":"claude","state":state}}]),
            )
        };
        assert!(voice("started").contains("Withdrawn"));
        let failed = voice("done");
        assert!(failed.contains("No answer") && !failed.contains("Withdrawn"));
    }

    #[test]
    fn only_the_open_decision_step_offers_an_answer() {
        let step = |job: &str| {
            json!({"job":job,"seat":"a","state":"done","shared":true,"room_reply":true,
                "forseti":"step","question":"Step\n{}","answer":"FACT: Why?\nBLOCKS: Release."})
        };
        let offer = "! answers or stops this step.";
        assert_eq!(
            transcript(json!([step("1"), step("2")]))
                .matches(offer)
                .count(),
            1
        );
        let mut stopped = step("1");
        stopped["step_stopped"] = json!(true);
        let text = transcript(json!([stopped]));
        assert!(!text.contains(offer) && text.contains("This step was stopped."));
    }

    #[test]
    fn the_input_frame_names_the_keys_that_send() {
        assert_eq!(send_keys(true), "Enter review, then F2 sends");
        assert!(narrow_help(true, true, true).contains("F2"));
    }

    #[test]
    fn narrow_footer_matches_the_keys_that_work() {
        assert!(narrow_help(false, false, true).contains("q leave"));
        for unframed in [false, true] {
            let typing = narrow_help(true, unframed, true);
            assert!(typing.contains("Esc commands"), "{typing}");
            assert!(!typing.contains("q leave") && !typing.contains("/ search"));
            assert!(typing.len() <= 78);
        }
        assert!(narrow_help(true, true, true).contains("F2 sends"));
    }

    #[test]
    fn terminal_text_stays_inside_rows() {
        assert_eq!(wrap("abc界d\n\x1b[2J", 4), ["abc", "界d", "[2J"]);
        assert_eq!(clip("a界b", 3), "a界");
        assert_eq!(wrap("last turn.", 9), ["last ", "turn."]);
        assert_eq!(wrap("if x:\n\ta\tb", 20), ["if x:", "    a    b"]);
    }
}
