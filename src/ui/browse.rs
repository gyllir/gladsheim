//! Search a snapshot of compact review summaries. Resolve the chosen ID
//! again in the room so a concurrently created review cannot shift focus.
use super::*;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub(super) const THREAD_KEYS: &str =
    "Enter open   F2 rename   F3 favorite   F4 archive   Del delete   F5 full text   Esc back";

pub(super) fn short(text: &str, width: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if width == 0 {
        return String::new();
    }
    if line.width() <= width {
        return line;
    }
    let mut left = width - 1;
    let mut title = String::new();
    for c in line.chars() {
        let n = c.width().unwrap_or(0);
        if n > left {
            break;
        }
        left -= n;
        title.push(c);
    }
    title.push('…');
    title
}

struct Entry {
    row: Value,
    searchable: String,
    open: bool,
}

fn load(home: &Path) -> Result<Vec<Entry>> {
    let mut before = None;
    let mut entries = Vec::new();
    loop {
        let mut page = call(
            home,
            Action::Browse {
                before,
                around: None,
            },
        )?;
        for row in page["items"]
            .as_array_mut()
            .context("missing summaries")?
            .drain(..)
        {
            let searchable = ["title", "question", "revision", "created", "id"]
                .map(|k| field(&row[k]))
                .join(" ")
                .to_lowercase();
            let open = matches!(field(&row["phase"]), "blind" | "open");
            entries.push(Entry {
                row,
                searchable,
                open,
            });
        }
        let Some(next) = page["next"].as_i64() else {
            break;
        };
        ensure!(
            before.is_none_or(|cursor| next < cursor),
            "invalid review cursor"
        );
        before = Some(next);
    }
    Ok(entries)
}

pub(super) fn choose(home: &Path, current: Option<&str>, color: bool) -> Result<Option<String>> {
    open(&mut Search::default(), home, current, color, true)
}

#[derive(Default)]
pub(super) struct Search {
    query: String,
    filter: usize,
    full_text: bool,
    pub(super) returning: bool,
    pub(super) positions: std::collections::HashMap<String, (usize, Option<usize>)>,
}

fn matches(home: &Path, query: &str) -> Result<(String, std::collections::HashSet<String>)> {
    let ids = call(
        home,
        Action::Search {
            term: query.to_owned(),
        },
    )?;
    Ok((query.to_lowercase(), serde_json::from_value(ids)?))
}

fn preview(row: &Value, view: &Value, needle: &str) -> String {
    let prefix = match field(&row["purpose"]) {
        "review" => clip(field(&row["revision"]), 12),
        kind => kind.to_string(),
    };
    let point = view["points"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| matches!(field(&p["status"]), "open" | "deferred"))
        .max_by_key(|p| {
            let recent = p["decisions"].as_array().and_then(|d| d.last());
            let hit = !needle.is_empty()
                && (field(&p["excerpt"]).to_lowercase().contains(needle)
                    || recent.is_some_and(|d| {
                        ["evidence", "objection"]
                            .iter()
                            .any(|k| field(&d[k]).to_lowercase().contains(needle))
                    }));
            (hit, p["status"] == "deferred")
        });
    match point {
        Some(p) => format!(
            "{prefix}   P{} {}   {}",
            p["number"],
            field(&p["status"]),
            field(&p["excerpt"])
        ),
        None => format!("{prefix}   {}", field(&row["question"])),
    }
}

pub(super) fn open(
    state: &mut Search,
    home: &Path,
    current: Option<&str>,
    color: bool,
    owner: bool,
) -> Result<Option<String>> {
    let mut entries = load(home)?;
    let mut selected = 0usize;
    let mut restore = current.map(str::to_owned);
    let mut query = state.query.clone();
    let mut full = state.full_text.then(|| matches(home, &query)).transpose()?;
    let mut filter = state.filter;
    let mut detail = Value::Null;
    let filters = ["All", "Open", "Closed", "Favorites", "Archive"];
    loop {
        let needle = query.to_lowercase();
        if full.as_ref().is_some_and(|(q, _)| q != &needle) {
            full = None;
        }
        let hits: Vec<_> = entries
            .iter()
            .filter(|e| {
                (match filter {
                    4 => e.row["archived"] == true,
                    3 => e.row["favorite"] == true,
                    1 => e.open,
                    2 => !e.open,
                    _ => e.row["archived"] != true,
                }) && (e.searchable.contains(&needle)
                    || full
                        .as_ref()
                        .is_some_and(|(_, ids)| ids.contains(field(&e.row["id"]))))
            })
            .collect();
        let last = hits.len().saturating_sub(1);
        if let Some(id) = restore.take() {
            // An archived thread leaves the list. Its neighbour takes the place.
            selected = hits
                .iter()
                .position(|e| e.row["id"] == id)
                .unwrap_or(selected);
        }
        selected = selected.min(last);
        let (w, h) = terminal::size()?;
        let width = usize::from(w.saturating_sub(6)).clamp(1, 124);
        let x = usize::from(w).saturating_sub(width + 4) / 2;
        let height = usize::from(h);
        let size = height.saturating_sub(9).max(1);
        let first = selected / size * size;
        let mut screen = Screen::new(w, h, color, false);
        screen.panel(x, 0, width + 4, height, "Find a thread");
        let x = x + 2;
        let label = if full.is_some() {
            "Full text"
        } else {
            "Search"
        };
        screen.put(x, 1, width, &format!("{label}   {query}▏"), GOLD);
        let position = if hits.is_empty() { 0 } else { selected + 1 };
        screen.put(
            x,
            2,
            width,
            &format!(
                "{}   {position} of {}    Tab filter    ↑ ↓ move    PgUp/PgDn page",
                filters[filter],
                hits.len()
            ),
            ACCENT,
        );
        let wide = width >= 78;
        screen.put(
            x,
            4,
            width,
            if wide {
                "  Room      Created (UTC)      Status        Source     Question"
            } else {
                "  Status        Question"
            },
            GOLD,
        );
        for (i, e) in hits.iter().enumerate().skip(first).take(size) {
            let row = &e.row;
            let arrow = if i == selected {
                ">"
            } else if row["favorite"] == true {
                "*"
            } else {
                " "
            };
            let phase = reading::phase(row);
            let prefix = if wide {
                format!(
                    "{arrow} {:8}  {:16}   {phase:12}  {:9}  ",
                    // Notices name a room by these eight characters. Search finds them too.
                    clip(field(&row["id"]), 8),
                    field(&row["created"]),
                    match field(&row["purpose"]) {
                        "chat" => "Chat".into(),
                        "brainstorm" => "Ideas".into(),
                        "topic" => "Topic".into(),
                        _ => clip(field(&row["revision"]), 9),
                    }
                )
            } else {
                format!("{arrow} {phase:12}  ")
            };
            let title = short(
                row["title"].as_str().unwrap_or(field(&row["question"])),
                width.saturating_sub(prefix.width()),
            );
            screen.put(
                x,
                5 + i - first,
                width,
                &format!("{prefix}{title}"),
                if i == selected { ACTIVE } else { "" },
            );
        }
        if let Some(e) = hits.get(selected) {
            if e.row["has_points"] != true {
                detail = Value::Null;
            } else if detail["id"] != e.row["id"] {
                detail = call(
                    home,
                    Action::Show {
                        id: field(&e.row["id"]).to_owned(),
                    },
                )?;
            }
            screen.put(
                x,
                height.saturating_sub(3),
                width,
                &short(&preview(&e.row, &detail, &needle), width),
                GOLD,
            );
        } else {
            screen.put(
                x,
                5,
                width,
                "No matches. Clear the search or change the filter.",
                GOLD,
            );
        }
        screen.put(
            x,
            height.saturating_sub(2),
            width,
            if owner {
                THREAD_KEYS
            } else {
                "Read only   Enter open   F5 full text   Esc back"
            },
            ACCENT,
        );
        let mut out = io::stdout().lock();
        out.write_all(screen.finish().as_bytes())?;
        out.flush()?;
        drop(out);
        let code = match event::read()? {
            Event::Key(k) if k.kind != event::KeyEventKind::Release => {
                if k.code == KeyCode::Char('u')
                    && k.modifiers.contains(event::KeyModifiers::CONTROL)
                {
                    query.clear();
                    selected = 0;
                    continue;
                }
                k.code
            }
            Event::Paste(text)
                if !text.chars().any(char::is_control) && query.len() + text.len() <= 256 =>
            {
                query.push_str(&text);
                selected = 0;
                continue;
            }
            Event::Mouse(m) => match m.kind {
                MouseEventKind::ScrollUp => KeyCode::Up,
                MouseEventKind::ScrollDown => KeyCode::Down,
                MouseEventKind::Down(MouseButton::Left)
                    if (x..x + width).contains(&usize::from(m.column)) =>
                {
                    let y = usize::from(m.row);
                    if y == 2 {
                        KeyCode::Tab
                    } else if (5..5 + size).contains(&y) && first + y - 5 < hits.len() {
                        selected = first + y - 5;
                        KeyCode::Enter
                    } else {
                        continue;
                    }
                }
                _ => continue,
            },
            _ => continue,
        };
        match code {
            KeyCode::F(5) if !needle.trim().is_empty() => {
                full = Some(matches(home, &query)?);
                selected = 0;
            }
            KeyCode::F(n @ 2..=4) if owner && !hits.is_empty() => {
                let row = &hits[selected].row;
                let id = field(&row["id"]).to_owned();
                let title = if n == 2 {
                    let Some(v) = room::form(
                        "Rename thread",
                        "Clear to restore the original question.",
                        &[("Title", field(&row["title"]).into())],
                    )?
                    else {
                        continue;
                    };
                    Some(v[0].clone())
                } else {
                    None
                };
                call(
                    home,
                    Action::Organize {
                        id: id.clone(),
                        title,
                        favorite: (n == 3).then_some(row["favorite"] != true),
                        archived: (n == 4).then_some(row["archived"] != true),
                    },
                )?;
                entries = load(home)?;
                // The old title no longer matches.
                full = full.map(|_| matches(home, &query)).transpose()?;
                restore = Some(id);
            }
            KeyCode::Delete if owner && !hits.is_empty() => {
                let row = &hits[selected].row;
                if room::confirm_delete(row)? {
                    let id = field(&row["id"]).to_owned();
                    match call(home, Action::Delete { id }) {
                        Ok(_) => {
                            entries = load(home)?;
                            selected = selected.saturating_sub(1);
                        }
                        // A review or a running answer: say why and change nothing.
                        Err(e) => room::tell("Not deleted", &format!("{e:#}"))?,
                    }
                }
            }
            KeyCode::Esc => return Ok(None),
            KeyCode::Enter if !hits.is_empty() => {
                state.query = query;
                state.filter = filter;
                state.full_text = full.is_some();
                state.returning = true;
                return Ok(Some(field(&hits[selected].row["id"]).to_owned()));
            }
            KeyCode::Tab | KeyCode::BackTab => {
                filter = (filter
                    + if code == KeyCode::Tab {
                        1
                    } else {
                        filters.len() - 1
                    })
                    % filters.len();
                selected = 0;
            }
            KeyCode::Up => selected = selected.saturating_sub(1),
            KeyCode::Down => selected = (selected + 1).min(last),
            KeyCode::Home => selected = 0,
            KeyCode::End => selected = last,
            KeyCode::PageUp => selected = selected.saturating_sub(size),
            KeyCode::PageDown => selected = (selected + size).min(last),
            KeyCode::Backspace => {
                query.pop();
                selected = 0;
            }
            KeyCode::Char(c) if !c.is_control() && query.len() + c.len_utf8() <= 256 => {
                query.push(c);
                selected = 0;
            }
            _ => (),
        }
    }
}
