//! Some consoles deliver a paste as separate keystrokes, including Enter.
//! Group queued text for editing only. Timing never decides whether to send.
use super::*;
use gladsheim_core::draft::LineInput;

pub(super) fn lines() -> LineInput {
    if cfg!(windows) || env::var_os("GLADSHEIM_UNFRAMED_INPUT").as_deref() == Some("1".as_ref()) {
        LineInput::Unframed
    } else {
        LineInput::SeparatePaste
    }
}

fn character(e: &Event) -> Option<char> {
    let Event::Key(k) = e else { return None };
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    Some(match k.code {
        KeyCode::Enter if ctrl => '\n',
        KeyCode::Enter => '\r',
        KeyCode::Tab => '\t',
        KeyCode::Esc => '\x1b',
        KeyCode::Char('n') if ctrl => '\n',
        KeyCode::Char(c) if ctrl && c.is_ascii_alphabetic() => (c as u8 & 31) as char,
        KeyCode::Char(c) if !c.is_control() && !chord(k) => c,
        _ => return None,
    })
}

pub(super) fn read(pending: &mut Option<Event>, unframed: bool) -> io::Result<Event> {
    let first = match pending.take() {
        Some(e) => e,
        None => event::read()?,
    };
    if !unframed || matches!(first, Event::Key(k) if k.kind == KeyEventKind::Release) {
        return Ok(first);
    }
    let Some(c) = character(&first) else {
        return Ok(first);
    };
    let mut text = String::from(c);
    while text.len() <= 16384 && event::poll(Duration::ZERO)? {
        let next = event::read()?;
        if matches!(next, Event::Key(k) if k.kind == KeyEventKind::Release) {
            continue;
        }
        let Some(ch) = character(&next) else {
            *pending = Some(next);
            break;
        };
        text.push(ch);
    }
    // A standalone editing shortcut still works. Inside a block, control
    // characters are data and the entire invalid insertion is rejected.
    if text.len() == c.len_utf8() && c.is_control() && !matches!(c, '\r' | '\n') {
        Ok(first)
    } else {
        Ok(Event::Paste(text))
    }
}

#[test]
fn altgr_keeps_the_address() {
    let key = event::KeyEvent::new(
        KeyCode::Char('@'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    assert_eq!(character(&Event::Key(key)), Some('@'));
}
