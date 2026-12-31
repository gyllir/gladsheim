//! Terminal editing, field validation and profile selection. No job dispatch.
use super::*;
use gladsheim_core::draft::{self, LineInput};
pub(in crate::ui) fn form(
    title: &str,
    hint: &str,
    fields: &[(&str, String)],
) -> Result<Option<Vec<String>>> {
    edit_fields(title, hint, fields, Submit::Save(0))
}

pub(super) enum Submit<'a, 'b> {
    Save(usize),
    Addition(&'a mut bool, &'a Value),
    Start(&'a str),
    Fresh(&'static str, &'a mut bool),
    Message(&'static str, Option<&'a mut setup::Editor<'b>>),
}

pub(super) fn edit_fields(
    title: &str,
    hint: &str,
    fields: &[(&str, String)],
    submit: Submit<'_, '_>,
) -> Result<Option<Vec<String>>> {
    let mut selected = 0;
    let mut add = None;
    let mut adding = None;
    let mut keep = None;
    let (send_help, start, mut editor) = match submit {
        Submit::Addition(now, view) => {
            add = Some(now);
            adding = Some(view);
            (
                "Enter keep draft   F5 send now   Tab seat   Ctrl-N newline   Esc cancel".into(),
                None,
                None,
            )
        }
        Submit::Save(field) => {
            selected = field;
            (String::new(), None, None)
        }
        Submit::Start(label) => (String::new(), Some(label), None),
        Submit::Fresh(label, draft) => {
            keep = Some(draft);
            (
                format!("{label}   Ctrl-N newline   Esc keep   Ctrl-D discard"),
                None,
                None,
            )
        }
        Submit::Message(label, editor) => {
            if editor.as_ref().is_some_and(|e| e.check.is_some()) {
                (
                    format!("{label}   F4 source   F8 recipient   F6 preview   Tab profile   Esc"),
                    None,
                    editor,
                )
            } else if editor.is_none() {
                (format!("{label}   Ctrl-N newline   Esc cancel"), None, None)
            } else {
                let extra = if editor
                    .as_ref()
                    .is_some_and(|e| e.native && e.jobs.is_empty())
                {
                    "   F4 roles & sources   F5 Forseti"
                } else if editor.as_ref().is_some_and(|e| e.editable) {
                    "   F4 roles & sources"
                } else {
                    ""
                };
                (
                    format!(
                        "{label}{extra}   F6 context{}   Tab options   Ctrl-N newline   Esc",
                        if fields
                            .iter()
                            .any(|(label, _)| label.starts_with("Profile "))
                        {
                            "   F7 clients"
                        } else {
                            ""
                        }
                    ),
                    None,
                    editor,
                )
            }
        }
    };
    let repo_field = fields
        .iter()
        .position(|(label, _)| *label == "Local Git repository")
        .filter(|_| editor.is_some());
    let send_help = if repo_field.is_some() {
        send_help.replacen("   ", "   F8 repos   ", 1)
    } else {
        send_help
    };
    let sending = !send_help.is_empty();
    let mode = editor_input::lines();
    let unframed = mode == LineInput::Unframed;
    let mut lines = draft::Lines::default();
    let mut inline_enter = unframed && editor.as_ref().is_some_and(|e| e.inline_enter);
    let mut pending = None;
    let mut rejected = false;
    let pair = fields
        .iter()
        .enumerate()
        .filter(|(_, f)| f.0.starts_with("Profile "))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let mut values: Vec<_> = fields.iter().map(|(_, value)| value.clone()).collect();
    let count = fields.len() + usize::from(start.is_some());
    let mut warning = None;
    // The repository and what is wrong with it. It stays until the path changes.
    let mut refused: Option<(String, String)> = None;
    let mut pos = values[selected].chars().count();
    let color = env::var_os("NO_COLOR").is_none();
    loop {
        let mut invalid_target = false;
        if let Some(e) = editor.as_mut()
            && let Some(target) = e.target.as_mut()
            && let Err(error) = target.sync(
                e.home,
                e.config,
                &mut e.plan,
                &mut values,
                repo_field == Some(selected),
            )
        {
            invalid_target = true;
            let path = repo_field.map(|i| values[i].clone()).unwrap_or_default();
            refused = Some((path, format!("{error} · F8 chooses another checkout")));
        } else if repo_field != Some(selected) {
            refused = None;
        }
        if selected < values.len() {
            pos = pos.min(values[selected].chars().count());
        }
        let (w, h) = terminal::size()?;
        let mut screen = Screen::new(w, h, color, false);
        let width = usize::from(w.saturating_sub(8)).clamp(1, 96);
        let x = usize::from(w).saturating_sub(width + 4) / 2;
        let height = usize::from(h);
        let composing = sending && selected == 0;
        let criteria = fields.get(selected).is_some_and(|(key, _)| {
            matches!(*key, "Criteria" | "What must pass?" | "Commit message")
        });
        let base = if composing { count + 9 } else { count * 3 + 8 };
        let extra = if composing {
            height.saturating_sub(base).min(5)
        } else {
            0
        };
        let panel_height = base + extra;
        let y = height.saturating_sub(panel_height) / 2;
        let first = selected.saturating_sub((height.saturating_sub(8) / 3).max(1) - 1);
        let seats = editor.as_ref().map_or(2, |e| e.audience_size(&values));
        let skipped = seats + 1..=editor.as_ref().map_or(seats, |e| e.count);
        let audience_help = editor.as_ref().filter(|e| e.flexible_group).map(|_| {
            let names = gladsheim_core::participants::SEATS[..seats]
                .join(" + ")
                .to_uppercase();
            let keys = send_help.split_once("   ").map_or("", |(_, keys)| keys);
            format!("Enter send to {names}   {keys}")
        });
        let send_help = audience_help.as_ref().unwrap_or(&send_help);
        // The first label names whoever the text reaches as it stands now.
        let addressed = editor
            .as_ref()
            .filter(|e| e.mentions)
            .and_then(|e| addressee(e.view, &values[0]));
        let to_one = addressed.as_ref().map(|_| {
            let keys = send_help.split_once("   ").map_or("", |(_, keys)| keys);
            format!("Enter send   {keys}")
        });
        let send_help = to_one.as_ref().unwrap_or(send_help);
        let addressed = adding
            .map(|view| {
                let seat = Some(values[1].trim()).filter(|s| !s.is_empty());
                let to = address::shown(view, &values[0], seat);
                format!(
                    "Addition for {}",
                    to.as_deref().unwrap_or("all running clients")
                )
            })
            .or(addressed);
        let alternate;
        let send_help = if unframed && composing {
            alternate = send_help
                .replacen("Enter ", "F2 ", 1)
                .replace("Ctrl-N newline", "Enter newline");
            &alternate
        } else {
            send_help
        };
        let check = editor.as_ref().and_then(|e| e.check.as_ref());
        let held = |i| editor.as_ref().is_some_and(|e| e.held_profile(i));
        let target = check.map(|c| format!("Cross-check   ·   {}", c.names[c.target]));
        screen.panel(
            x,
            y,
            width + 4,
            usize::from(h).saturating_sub(y).min(panel_height),
            target.as_deref().unwrap_or(title),
        );
        let summary = editor.as_ref().map(|e| setup::summary(&e.plan, seats));
        let scope;
        let hint = if skipped.contains(&selected) {
            "Optional. Use F2 / F3 to add this participant or leave blank."
        } else if let Some(c) = check {
            scope = if held(1) {
                let material = if c.original {
                    "Original Git checkout"
                } else {
                    "Argument only"
                };
                format!(
                    "{material} · running session may remember earlier messages. Use i for a fresh client."
                )
            } else if c.original {
                format!(
                    "Original Git checkout · {}",
                    editor.as_ref().unwrap().revision.unwrap_or_default()
                )
            } else {
                "Argument only · selected text, fresh session. Reply visible in the room.".into()
            };
            &scope
        } else if editor.as_ref().is_some_and(|e| {
            !e.git_chat && e.revision.is_none() && matches!(e.purpose, "topic" | "review")
        }) {
            if width < 72 {
                "Sources shared, drafts hidden here, OS unchecked."
            } else if editor.as_ref().is_some_and(|e| e.count != 2) {
                "Shared sources, independent drafts. OS isolation is unverified."
            } else {
                "Both see sources, drafts stay hidden here, OS isolation is unverified."
            }
        } else if editor.as_ref().is_some_and(|e| !e.plan.sources.is_empty()) {
            "Snapshots go to all participants and stay attached for future turns."
        } else if let Some(e) = editor.as_ref().filter(|_| to_one.is_some()) {
            if address::recipient(e.view, &values[0], None).is_ok_and(|to| to.seat.is_some()) {
                "Only this participant replies. Everyone sees the exchange on their next turn."
            } else {
                "Write @ with one name or seat letter, then the message."
            }
        } else if !skipped.is_empty() {
            "Empty seats at the end stay out of this chat. Tab to add someone."
        } else {
            hint
        };
        let copy;
        let hint = match pair.as_slice() {
            [a, b] if [*a, *b].contains(&selected) => {
                let [from, to] = [*a, *b].map(|i| &fields[i].0["Profile ".len()..][..1]);
                copy = if selected == *a {
                    format!("F8 copy {from} to {to}   F2 Claude   F3 Codex   Ctrl-U clear")
                } else {
                    format!("F8 reuse {from} for {to}   F2 Claude   F3 Codex   Ctrl-U clear")
                };
                &copy
            }
            _ => hint,
        };
        screen.put(
            x + 2,
            y + 2,
            width,
            if rejected {
                "Text incomplete. Ctrl-U clear or Backspace to correct."
            } else {
                refused
                    .as_ref()
                    .filter(|(path, _)| repo_field.is_some_and(|i| values[i] == *path))
                    .map(|(_, why)| why.as_str())
                    .or(warning)
                    .unwrap_or(hint)
            },
            GOLD,
        );
        if composing && let Some(mut s) = summary {
            if let [a, b] = pair.as_slice()
                && !values[*a].is_empty()
                && values[*a] == values[*b]
            {
                s += "   Same model, separate sessions";
            }
            let context = if check.is_some() {
                let text = editor
                    .as_ref()
                    .unwrap()
                    .quote
                    .unwrap_or_default()
                    .replace(['\n', '\r'], " ");
                format!("Quote   {}", browse::short(&text, width.saturating_sub(8)))
            } else {
                format!("F4   {s}")
            };
            screen.put(x + 2, y + 3, width, &context, ACCENT);
        }
        let mut visible = Vec::new();
        let checker = check.map(|c| {
            format!(
                "Profile {}",
                gladsheim_core::participants::SEATS[c.target].to_uppercase()
            )
        });
        for (i, (label, _)) in fields.iter().enumerate().skip(first) {
            let live_label = editor
                .as_ref()
                .and_then(|e| e.target.as_ref())
                .and_then(|t| t.label(i));
            let label = &live_label.unwrap_or(label);
            let label = match &addressed {
                Some(to) if i == 0 => &to.as_str(),
                _ => match &checker {
                    Some(name) if label.starts_with("Profile ") => &name.as_str(),
                    _ => label,
                },
            };
            if composing && i > 0 {
                let row = y + 6 + extra + i;
                if row + 2 >= height {
                    break;
                }
                visible.push((row, i));
                let (short, value) = match *label {
                    "Hours" => ("Hours", values[i].clone()),
                    "Local Git repository" => ("Repository", values[i].clone()),
                    other if other.starts_with("Profile ") && held(i) => {
                        ("Delivery", setup::session_or(&values[i]))
                    }
                    other if check.is_some() && other.starts_with("Profile ") => {
                        ("Profile", values[i].clone())
                    }
                    other if skipped.contains(&i) => (other, "Optional · not included".into()),
                    other if other.starts_with("Profile ") && values[i].is_empty() => {
                        (other, "Choose a model with Tab, then F2 or F3".into())
                    }
                    other if other.starts_with("Session ") => ("Session", values[i].clone()),
                    other if other.starts_with("First speaker") => ("Order", values[i].clone()),
                    other if other.starts_with("Turn budget") => ("Turns", values[i].clone()),
                    other => (other, values[i].clone()),
                };
                screen.put(
                    x + 2,
                    row,
                    width,
                    &format!(
                        "{short:12} {}",
                        browse::short(
                            &value,
                            width.saturating_sub(1 + short.chars().count().max(12))
                        )
                    ),
                    if values[i].is_empty() { GOLD } else { MUTED },
                );
                continue;
            }
            let row = y + 4 + (i - first) * 3;
            if row + 3 >= height {
                break;
            }
            visible.push((row, i));
            let active = i == selected;
            screen.put(x + 2, row, width, label, if active { ACCENT } else { "" });
            let mut shown = values[i].clone();
            if matches!(*label, "Criteria" | "What must pass?" | "Commit message") {
                shown = shown.replace('\n', "↵");
            }
            if sending && i == 0 && active {
                let at = byte(&shown, pos);
                shown.insert(at, '▏');
                let rendered = wrap(&shown, width);
                let cursor = wrap(&shown[..at + '▏'.len_utf8()], width).len() - 1;
                let top = cursor.saturating_sub(extra);
                for (line, part) in rendered.iter().skip(top).take(1 + extra).enumerate() {
                    screen.put(
                        x + 2,
                        row + 1 + line,
                        width,
                        part,
                        if top + line == cursor { ACTIVE } else { "" },
                    );
                }
                continue;
            }
            if active {
                let at = byte(&shown, pos);
                shown.insert(at, '▏');
                let mut start = at;
                let mut cells = 1;
                for (idx, ch) in shown[..at].char_indices().rev() {
                    cells += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
                    if cells >= width {
                        break;
                    }
                    start = idx;
                }
                // Cut at the cell. A cut between words would hide the word at the cursor.
                let mut cells = 0;
                shown = shown[start..]
                    .chars()
                    .take_while(|ch| {
                        cells += unicode_width::UnicodeWidthChar::width(*ch).unwrap_or(0);
                        cells <= width
                    })
                    .collect();
            }
            screen.put(
                x + 2,
                row + 1,
                width,
                &shown,
                if active { ACTIVE } else { "" },
            );
        }
        let button_row = y + 4 + (fields.len() - first) * 3;
        let button_visible = button_row + 3 < usize::from(h);
        let on_button = selected == fields.len();
        if let Some(label) = start
            && button_visible
        {
            screen.put(
                x + 2,
                button_row,
                width,
                label,
                if on_button { ACTIVE } else { ACCENT },
            );
        }
        let compact;
        let hint = if editor.is_some() && selected == 0 {
            let action = send_help.split("   ").next().unwrap_or_default();
            let mut keys = vec![action, "Tab edit", "Esc keep", "F1 help"];
            for hint in send_help.split("   ").skip(1) {
                let key = match hint {
                    "F4 roles & sources" => "F4 roles",
                    "Tab options" | "Tab profile" | "Esc" => continue,
                    other => other,
                };
                if keys.iter().map(|k| k.len()).sum::<usize>() + keys.len() * 2 + key.len() <= width
                {
                    keys.insert(keys.len() - 3, key);
                }
            }
            compact = keys.join("  ");
            &compact
        } else if sending && selected == 0 {
            send_help
        } else if repo_field == Some(selected) {
            "F8 repos   Enter back   Tab revision   Ctrl-U clear   Esc keep"
        } else if sending && fields[selected].0.starts_with("Profile ") {
            if width >= 74 {
                "F2 Claude  F3 Codex  F9 model  F10 effort  Enter back  Tab next  F1 help"
            } else {
                "F2/F3 client  F9 model  F10 effort  Enter back  F1"
            }
        } else if keep.is_some() {
            "Enter back   Tab next   Ctrl-U clear   Esc keep   Ctrl-D discard"
        } else if editor.is_some() {
            "Enter back   Tab next   Ctrl-U clear   Esc keep   F1"
        } else if sending {
            "Enter back to message   Tab next   Ctrl-U clear   Esc cancel"
        } else if on_button {
            "Enter start   Shift-Tab back   Esc cancel"
        } else if start.is_some() {
            "F5 start   Enter / Tab next   Shift-Tab back   Esc cancel"
        } else if criteria {
            "Ctrl-N new criterion   Enter next or save   Esc cancel"
        } else if selected + 1 == count {
            "Enter submit   Shift-Tab back   Esc cancel"
        } else {
            "Enter / Tab next   Shift-Tab back   Esc cancel"
        };
        screen.put(
            x + 2,
            (y + panel_height - 2).min(usize::from(h.saturating_sub(2))),
            width,
            hint,
            ACCENT,
        );
        let mut out = io::stdout().lock();
        out.write_all(screen.finish().as_bytes())?;
        out.flush()?;
        drop(out);
        let event = editor_input::read(&mut pending, unframed && composing)?;
        // Enter opened this form. Keep it as a line break if more text follows.
        if let Event::Paste(mut text) = event {
            if std::mem::take(&mut inline_enter) {
                text.insert(0, '\r');
            }
            if on_button || rejected {
                continue;
            }
            let edited = if unframed && composing {
                lines.edit(&mut values[selected], pos, &text)
            } else {
                draft::insert(&mut values[selected], pos, &text, composing || criteria)
            };
            match edited {
                Ok(next) => {
                    pos = next;
                    warning = None;
                }
                Err(why) => {
                    warning = Some(why);
                    rejected = unframed && composing;
                }
            }
            continue;
        }
        if matches!(event,Event::Key(k) if k.kind==KeyEventKind::Release) {
            continue;
        }
        if matches!(event, Event::Key(_)) {
            inline_enter = false;
        }
        lines = draft::Lines::default();
        if rejected {
            match event {
                Event::Key(k)
                    if k.code == KeyCode::Char('u')
                        && k.modifiers.contains(KeyModifiers::CONTROL)
                        || k.code == KeyCode::Backspace =>
                {
                    rejected = false
                }
                Event::Key(k)
                    if k.code == KeyCode::Char('d')
                        && k.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    return Ok(None);
                }
                _ => continue,
            }
        }
        let send_now = add.is_some()
            && matches!(&event, Event::Key(k) if k.kind == KeyEventKind::Press && k.code == KeyCode::F(5));
        let submit = match &event {
            _ if send_now => true,
            Event::Mouse(m) if m.kind == MouseEventKind::Down(MouseButton::Left) => start
                .is_some_and(|label| {
                    button_visible
                        && usize::from(m.row) == button_row
                        && (x + 2..x + 2 + width.min(label.len())).contains(&usize::from(m.column))
                }),
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                if sending {
                    composing
                        && mode.submits(
                            unframed && k.code == KeyCode::F(2),
                            k.code == KeyCode::Enter,
                        )
                } else {
                    (k.code == KeyCode::F(5) && start.is_some())
                        || (k.code == KeyCode::Enter && selected + 1 == count)
                }
            }
            _ => false,
        };
        if invalid_target
            && (submit || matches!(&event,Event::Key(k) if matches!(k.code,KeyCode::F(4..=7))))
        {
            selected = repo_field.unwrap();
            pos = values[selected].chars().count();
            continue;
        }
        if submit {
            if sending && values[0].trim().is_empty() && !fields[0].0.contains("optional") {
                warning = Some("Enter a message first.");
                continue;
            }
            // An address starts one client. The other profiles stay unused.
            let only = editor
                .as_ref()
                .filter(|e| e.mentions)
                .and_then(|e| address::recipient(e.view, &values[0], None).ok()?.seat)
                .map(|(seat, _)| seat + 1);
            let unused = |i| held(i) || only.is_some_and(|n| n != i);
            let session = editor.as_ref().and_then(|e| e.session.as_deref());
            if (start.is_some() || sending)
                && let Some((i, reason)) =
                    invalid_launch_field(fields, &values, seats, &skipped, session, unused)
            {
                selected = i;
                pos = values[i].chars().count();
                warning = Some(reason);
                continue;
            }
            if let Some(e) = editor.as_ref()
                && e.target.is_some()
            {
                let n = values.len();
                if gladsheim_core::defaults::validate_launch(
                    &values[1..1 + pair.len()],
                    &values[n - 2],
                    &values[n - 1],
                    &e.plan,
                )
                .is_err()
                {
                    warning = Some("Check profiles, roles and limits before sending.");
                    continue;
                }
            }
            if let Some(now) = add {
                *now = send_now;
            }
            return Ok(Some(values));
        }
        if let Event::Mouse(m) = event
            && m.kind == MouseEventKind::Down(MouseButton::Left)
        {
            if let Some((_, i)) = visible.iter().find(|(row, i)| {
                usize::from(m.row) == *row
                    || (!composing && usize::from(m.row) == row + 1)
                    || (composing
                        && *i == 0
                        && usize::from(m.row) > *row
                        && usize::from(m.row) <= row + 1 + extra)
            }) {
                selected = *i;
                pos = values[selected].chars().count();
            }
            continue;
        }
        let Event::Key(key) = event else { continue };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        warning = None;
        if key.code == KeyCode::F(8)
            && let Some(i) = repo_field
            && !pair.contains(&selected)
            && let Some(e) = editor.as_ref()
        {
            match repositories::choose(e.home, false) {
                Ok(Some((repo, revision))) => {
                    values[i] = repo;
                    values[i + 1] = revision;
                    selected = if values[i].is_empty() { i } else { 0 };
                    pos = values[selected].chars().count();
                }
                Ok(None) => (),
                Err(error) => tell(
                    "Cannot use this repository",
                    &format!("{error:#}\nChoose another one or enter a local path."),
                )?,
            }
            continue;
        }
        if let Some(e) = editor.as_mut()
            && let Some(c) = e.check.as_mut()
        {
            if key.code == KeyCode::F(4)
                || key.code == KeyCode::Char('o') && key.modifiers.contains(KeyModifiers::CONTROL)
            {
                if e.purpose == "review" {
                    c.original = !c.original;
                } else {
                    warning = Some("No original code here. Use a Git review for a checkout.");
                }
                continue;
            }
            if key.code == KeyCode::F(8) {
                let choices = c
                    .names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| {
                        (
                            n.clone(),
                            if e.view["participants"][i]["session"] == true {
                                "A running session holds this seat and may remember earlier messages.".into()
                            } else {
                                format!("Only this participant will answer. {}", c.profiles[i])
                            },
                        )
                    })
                    .collect();
                if let Some(i) = setup::choose("Choose recipient", choices)? {
                    if e.native {
                        c.profiles[c.target] = values[1].clone();
                        values[1].clone_from(&c.profiles[i]);
                    }
                    c.target = i;
                    selected = 0;
                    pos = values[0].chars().count();
                }
                continue;
            }
        }
        if key.code == KeyCode::F(8)
            && let [a, b] = pair.as_slice()
            && (selected == *a || selected == *b)
        {
            if parse_profile(&values[*a]).is_err() {
                selected = *a;
                warning = Some("Choose a valid profile here first. Use F2 or F3.");
            } else {
                values[*b] = values[*a].clone();
                selected = if sending { 0 } else { *b };
                warning = Some(
                    "Same model for both. Two separate sessions. Check the recipients before sending.",
                );
            }
            pos = values[selected].chars().count();
            continue;
        }
        if key.code == KeyCode::F(7)
            && (selected == 0
                || fields
                    .get(selected)
                    .is_some_and(|f| f.0.starts_with("Profile ")))
        {
            let at = if selected == 0 {
                fields
                    .iter()
                    .enumerate()
                    .find(|(i, f)| f.0.starts_with("Profile ") && values[*i].is_empty())
                    .or_else(|| {
                        fields
                            .iter()
                            .enumerate()
                            .find(|(_, f)| f.0.starts_with("Profile "))
                    })
                    .map(|(i, _)| i)
            } else {
                Some(selected)
            };
            if let Some(i) = at
                && let Some(profile) = pick_profile("both", &values[i])?
            {
                values[i] = profile;
                if sending {
                    selected = 0;
                }
                pos = values[selected].chars().count();
            }
            continue;
        }
        if sending
            && fields[selected].0.starts_with("Profile ")
            && matches!(key.code, KeyCode::F(9) | KeyCode::F(10))
        {
            let Ok((provider, model, effort)) = parse_profile(&values[selected]) else {
                warning = Some("Choose a profile first with F2 or F3.");
                continue;
            };
            let next = if key.code == KeyCode::F(9) {
                form(
                    "Change model",
                    &format!("Keep {provider} and {effort} effort. Ctrl-U clears."),
                    &[("Model", model.into())],
                )?
                .map(|v| format!("{provider}:{}:{effort}", v[0]))
            } else {
                let levels = ["low", "medium", "high"];
                setup::choose(
                    "Change effort",
                    levels
                        .iter()
                        .map(|level| (level.to_string(), format!("Keep {provider} and {model}")))
                        .collect(),
                )?
                .map(|i| format!("{provider}:{model}:{}", levels[i]))
            };
            if let Some(profile) = next {
                if parse_profile(&profile).is_ok() {
                    values[selected] = profile;
                    pos = values[selected].chars().count();
                } else {
                    warning = Some("Invalid model. Kept the previous profile.");
                }
            }
            continue;
        }
        if key.code == KeyCode::F(5)
            && let Some(e) = editor.as_mut()
            && e.native
            && e.jobs.is_empty()
        {
            if values[0].trim().is_empty() {
                warning = Some("Enter your question before asking Forseti.");
                continue;
            }
            let profile = pair.first().map_or("", |i| values[*i].as_str());
            let ordered = fields.iter().any(|f| f.0.starts_with("First speaker"));
            match advice::ask(e, &values[0], profile, seats, ordered) {
                Ok(Some((message, order))) => {
                    // The plan's first message and order land in the draft for editing.
                    values[0] = message;
                    if selected == 0 {
                        pos = values[0].chars().count();
                    }
                    for (i, field) in fields.iter().enumerate() {
                        if field.0.starts_with("First speaker") && field.0.contains(order) {
                            values[i] = order.into();
                        }
                    }
                }
                Ok(None) => (),
                Err(err) => setup::read(
                    "Forseti",
                    "Draft unchanged. Check recent threads before retrying.",
                    &format!("{err:#}"),
                )?,
            }
            continue;
        }
        if key.code == KeyCode::F(6)
            && let Some(e) = editor.as_mut()
        {
            if repo_field == Some(selected)
                && let Some(target) = e.target.as_mut()
                && let Err(error) = target.sync(e.home, e.config, &mut e.plan, &mut values, false)
            {
                tell("Cannot preview context", &error.to_string())?;
                continue;
            }
            if let Some(i) = fields
                .iter()
                .position(|(label, _)| label.starts_with("First speaker"))
            {
                e.together = values[i] == "together";
            }
            if let Err(error) = e.context(&values) {
                tell("Cannot preview context", &error.to_string())?;
            }
            continue;
        }
        if (key.code == KeyCode::F(4)
            || key.code == KeyCode::Char('o') && key.modifiers.contains(KeyModifiers::CONTROL))
            && let Some(e) = editor.as_mut()
            && e.editable
        {
            e.edit(&values)?;
            continue;
        }
        match key.code {
            KeyCode::F(1) if editor.is_some() => {
                help(&format!(
                    "Writing a message\n{}\nTab / Shift-Tab   Change field\nCtrl-N   New line in message\nCtrl-U   Clear field\nEsc   Keep draft for this action until you leave the room\nCtrl-D   Discard draft\nIn a profile   F2 / F3 choose client     F9 model     F10 effort",
                    send_help.trim_end_matches("   Esc")
                ))?;
            }
            KeyCode::Char('d')
                if (editor.is_some() || keep.is_some())
                    && key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                return Ok(None);
            }
            KeyCode::Esc => {
                if let Some(draft) = keep {
                    *draft = true;
                    return Ok(Some(values));
                }
                if let Some(e) = editor {
                    e.keep_draft = true;
                    return Ok(Some(values));
                }
                return Ok(None);
            }
            KeyCode::Enter if key.kind != KeyEventKind::Press => continue,
            KeyCode::Enter if sending => {
                selected = if fields[selected].0.starts_with("Profile ") {
                    fields
                        .iter()
                        .enumerate()
                        .find(|(i, (label, _))| {
                            *i != selected
                                && !skipped.contains(i)
                                && label.starts_with("Profile ")
                                && !editor.as_ref().is_some_and(|e| e.held_profile(*i))
                                && values[*i].is_empty()
                        })
                        .map_or(0, |(i, _)| i)
                } else {
                    0
                };
                pos = values[selected].chars().count();
                continue;
            }
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab => {
                selected = (selected
                    + if key.code == KeyCode::BackTab {
                        count - 1
                    } else {
                        1
                    })
                    % count;
                pos = values.get(selected).map_or(0, |v| v.chars().count());
                continue;
            }
            _ if on_button => continue,
            _ => (),
        }
        let value = &mut values[selected];
        let at = byte(value, pos);
        match key.code {
            KeyCode::F(n @ (2 | 3)) if fields[selected].0.starts_with("Profile ") => {
                match pick_profile(if n == 2 { "claude" } else { "codex" }, value) {
                    Ok(Some(profile)) => {
                        *value = profile;
                        pos = value.chars().count();
                    }
                    Ok(None) => (),
                    Err(_) => {
                        warning = Some(if n == 2 {
                            "Check claude auth login. F7 checks both clients."
                        } else {
                            "Check codex login. F7 checks both clients."
                        })
                    }
                }
            }
            KeyCode::Char('n')
                if (composing || criteria)
                    && key.modifiers.contains(KeyModifiers::CONTROL)
                    && value.len() < 8192 =>
            {
                value.insert(at, '\n');
                pos += 1;
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                value.clear();
                pos = 0;
            }
            KeyCode::Char(c) if !c.is_control() && value.len() + c.len_utf8() > 8192 => {
                warning = Some("Text too long. Fields accept up to 8192 bytes.");
            }
            KeyCode::Char(c)
                if !c.is_control() && !chord(&key) && value.len() + c.len_utf8() <= 8192 =>
            {
                value.insert(at, c);
                pos += 1;
            }
            KeyCode::Left => pos = pos.saturating_sub(1),
            KeyCode::Right => pos = (pos + 1).min(value.chars().count()),
            KeyCode::Home => pos = 0,
            KeyCode::End => pos = value.chars().count(),
            KeyCode::Backspace if pos > 0 => {
                pos -= 1;
                value.remove(byte(value, pos));
            }
            KeyCode::Delete if at < value.len() => {
                value.remove(at);
            }
            _ => (),
        }
    }
}

fn byte(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)
}

fn pick_profile(provider: &str, current: &str) -> Result<Option<String>> {
    let color = env::var_os("NO_COLOR").is_none();
    let (w, h) = terminal::size()?;
    let mut loading = Screen::new(w, h, color, false);
    loading.put(
        2,
        2,
        w.into(),
        &if provider == "both" {
            "Checking Claude and Codex logins and model lists…".into()
        } else {
            format!("Reading {provider} models from the local CLI…")
        },
        ACCENT,
    );
    io::stdout().write_all(loading.finish().as_bytes())?;
    io::stdout().flush()?;
    let mut profiles = Vec::new();
    let mut status = Vec::new();
    for client in if provider == "both" {
        Vec::from(clients::inspect())
    } else {
        vec![clients::probe(if provider == "claude" {
            "claude"
        } else {
            "codex"
        })]
    } {
        let key = if provider != "both" {
            ""
        } else if client.provider == "claude" {
            "F2 "
        } else {
            "F3 "
        };
        let info = if client.profiles.is_empty() {
            client.next.to_owned()
        } else {
            format!("{} profiles · access untested", client.profiles.len())
        };
        status.push(format!("{key}{} · {info}", client.provider));
        profiles.extend(client.profiles);
    }
    if profiles.is_empty() {
        setup::read(
            "No client available",
            "Sign in from another terminal. Esc returns to the draft.",
            &status.join("\n"),
        )?;
        return Ok(None);
    }
    let mut unavailable = None;
    let mut cursor = profiles
        .iter()
        .position(|(profile, _)| profile == current)
        .unwrap_or(0);
    loop {
        let (w, h) = terminal::size()?;
        let mut screen = Screen::new(w, h, color, false);
        let width = usize::from(w.saturating_sub(6));
        let top = 2 + status.len();
        let page = usize::from(h).saturating_sub(top + 2).max(1);
        let start = (cursor + 1usize).saturating_sub(page);
        screen.panel(0, 0, width + 4, h.into(), "Choose model and effort");
        screen.put(
            2,
            1,
            width,
            "Up/Down select   Enter use   Esc cancel   * effort unconfirmed",
            GOLD,
        );
        for (i, line) in status.iter().enumerate() {
            if unavailable == Some(i) {
                screen.put(2, 2 + i, width, &format!("> {line}"), ACTIVE);
            } else {
                screen.put(2, 2 + i, width, line, ACCENT);
            }
        }
        for (i, (value, unknown)) in profiles.iter().enumerate().skip(start).take(page) {
            let active = unavailable.is_none() && cursor == i;
            screen.put(
                2,
                top + i - start,
                width,
                &format!(
                    "{} {value}{}",
                    if active { ">" } else { " " },
                    if *unknown { " *" } else { "" }
                ),
                if active { ACTIVE } else { "" },
            );
        }
        let mut out = io::stdout().lock();
        out.write_all(screen.finish().as_bytes())?;
        out.flush()?;
        drop(out);
        if let Event::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
        {
            match k.code {
                KeyCode::Esc => return Ok(None),
                KeyCode::Enter if unavailable.is_none() => {
                    return Ok(Some(profiles[cursor].0.clone()));
                }
                KeyCode::F(n @ (2 | 3)) if provider == "both" => {
                    let target = if n == 2 { "claude" } else { "codex" };
                    if let Some(i) = gladsheim_core::defaults::provider_choice(
                        profiles.iter().map(|(spec, _)| spec.as_str()),
                        target,
                        current,
                    ) {
                        cursor = i;
                        unavailable = None;
                    } else {
                        unavailable = Some(usize::from(n - 2));
                    }
                }
                KeyCode::Down | KeyCode::Tab => {
                    unavailable = None;
                    cursor = (cursor + 1) % profiles.len()
                }
                KeyCode::Up | KeyCode::BackTab => {
                    unavailable = None;
                    cursor = (cursor + profiles.len() - 1) % profiles.len()
                }
                _ => (),
            }
        }
    }
}

fn invalid_launch_field(
    fields: &[(&str, String)],
    values: &[String],
    seats: usize,
    skipped: &std::ops::RangeInclusive<usize>,
    session: Option<&str>,
    held: impl Fn(usize) -> bool,
) -> Option<(usize, &'static str)> {
    for (i, (label, _)) in fields.iter().enumerate() {
        if skipped.contains(&i) {
            continue;
        }
        if label.starts_with("Profile ") {
            if held(i) {
                continue;
            }
            if i >= 3 && values[i].trim().is_empty() {
                return Some((i, "This seat is required. Use F2 / F3 to choose a model."));
            }
            if parse_profile(&values[i]).is_err() {
                return Some((
                    i,
                    "Invalid profile. Use F2 / F3 or provider:model:effort (low, medium, high).",
                ));
            }
        } else if label.starts_with("Turn budget")
            && !values[i]
                .parse::<u64>()
                .is_ok_and(|n| (seats as u64..=100).contains(&n))
        {
            return Some((
                i,
                match seats {
                    1 => "Choose 1 to 100 turns.",
                    3 => "Choose 3 to 100 turns.",
                    4.. => "Budget must cover everyone (100 turns max).",
                    _ => "Choose 2 to 100 turns.",
                },
            ));
        } else if *label == "Local Git repository" && values[i].trim().is_empty() {
            return Some((i, "Choose a repository with F8 or enter a local path."));
        } else if *label == "Hours"
            && !values[i]
                .parse::<u64>()
                .is_ok_and(|n| (1..=720).contains(&n))
        {
            return Some((i, "Choose 1 to 720 hours."));
        } else if label.starts_with("First speaker")
            && !matches!(values[i].as_str(), "together" | "rotate" | "d20" | "w20")
        {
            return Some((i, "Choose together, rotate or d20."));
        } else if label.starts_with("Read Git checkout")
            && !matches!(
                values[i].trim().to_ascii_lowercase().as_str(),
                "" | "yes" | "no"
            )
        {
            return Some((i, "Enter yes or no. Leave blank for no."));
        } else if label.starts_with("Session ") {
            match values[i].as_str() {
                // A reopened draft brings its own profile, the session keeps its first one.
                "resume" if values[i - 1] != session.unwrap_or(&fields[i - 1].1) => {
                    return Some((
                        i,
                        "Changed profile. Choose fresh or restore the original profile.",
                    ));
                }
                "resume" | "fresh" => (),
                _ => return Some((i, "Choose fresh or resume.")),
            }
        }
    }
    None
}

#[test]
fn resume_needs_the_profile_of_the_session() {
    let fields = |profile: &str| {
        [
            ("Follow-up question", String::new()),
            ("Profile A", profile.to_owned()),
            ("Session   fresh / resume", "fresh".to_owned()),
        ]
    };
    let check = |shown: &str, chosen: &str, session: Option<&str>| {
        let values = ["Why?", chosen, "resume"].map(String::from);
        invalid_launch_field(
            &fields(shown),
            &values,
            2,
            &std::ops::RangeInclusive::new(3, 2),
            session,
            |_| false,
        )
        .is_none()
    };
    let (first, other) = ("claude:fixture:low", "codex:fixture:low");
    assert!(check(first, first, None) && !check(first, other, None));
    // The form of a kept draft opens with the profile the owner typed.
    assert!(!check(other, other, Some(first)));
    assert!(check(other, first, Some(first)));
}
