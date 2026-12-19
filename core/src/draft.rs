//! A line ending delivered as ordinary text must never authorize delivery.
//! Adapters that lose paste boundaries need an explicit send gesture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineInput {
    /// The adapter distinguishes pasted text from a submit gesture.
    SeparatePaste,
    /// Typed and pasted line breaks are indistinguishable.
    Unframed,
}

impl LineInput {
    pub fn submits(self, explicit_send: bool, line_break: bool) -> bool {
        explicit_send || (line_break && self == Self::SeparatePaste)
    }
}

/// Preserve CRLF even when an adapter receives the two halves in different
/// batches. Reset whenever the cursor moves or the field changes.
#[derive(Default)]
pub struct Lines {
    after_cr: bool,
}
impl Lines {
    pub fn edit(
        &mut self,
        draft: &mut String,
        cursor: usize,
        text: &str,
    ) -> Result<usize, &'static str> {
        let rest = if self.after_cr {
            text.strip_prefix('\n').unwrap_or(text)
        } else {
            text
        };
        self.after_cr = false;
        let next = insert(draft, cursor, rest, true)?;
        self.after_cr = text.ends_with('\r');
        Ok(next)
    }
}

/// Validate a complete insertion before changing the draft. Return the new
/// cursor in Unicode scalar values, or leave the draft unchanged.
pub fn insert(
    draft: &mut String,
    cursor: usize,
    text: &str,
    multiline: bool,
) -> Result<usize, &'static str> {
    if text.len() > 16384 {
        return Err("Text too long. Fields accept up to 8192 bytes.");
    }
    let insertion = if multiline {
        text.replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ")
    } else {
        text.to_owned()
    };
    if insertion
        .chars()
        .any(|c| c.is_control() && !(multiline && c == '\n'))
    {
        return Err("Paste rejected. Remove control characters or paste into the message field.");
    }
    if draft.len().saturating_add(insertion.len()) > 8192 {
        return Err("Text too long. Fields accept up to 8192 bytes.");
    }
    let at = draft
        .char_indices()
        .map(|(i, _)| i)
        .chain([draft.len()])
        .nth(cursor)
        .ok_or("Move the cursor inside the draft.")?;
    draft.insert_str(at, &insertion);
    Ok(cursor + insertion.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_lines_never_send() {
        for source in [LineInput::Unframed, LineInput::SeparatePaste] {
            assert!(source.submits(true, false));
            assert!(!source.submits(false, false));
        }
        assert!(!LineInput::Unframed.submits(false, true));
        assert!(LineInput::SeparatePaste.submits(false, true));
    }
    #[test]
    fn insert_multiline_or_keep_original() {
        let mut draft = String::from("aäz");
        assert_eq!(insert(&mut draft, 2, "β\r\nγ\t", true), Ok(9));
        assert_eq!(draft, "aäβ\nγ    z");
        let before = draft.clone();
        for bad in ["\x1b", "\0", &"ä".repeat(4096)] {
            assert!(insert(&mut draft, 0, bad, true).is_err());
        }
        assert!(insert(&mut draft, 0, "\n", false).is_err());
        assert_eq!(draft, before);
    }
    #[test]
    fn unframed_batches() {
        let mut lines = Lines::default();
        let mut draft = String::new();
        let mut n = 0;
        for batch in ["one\r", "\ntwo\rthree", "\nfour\t", "x\r\n"] {
            n = lines.edit(&mut draft, n, batch).unwrap();
        }
        assert_eq!(draft, "one\ntwo\nthree\nfour    x\n");
        let before = draft.clone();
        for bad in ["abc\u{4}def", "abc\u{1b}", "a\u{15}b", &"!".repeat(8193)] {
            assert!(lines.edit(&mut draft, n, bad).is_err());
            assert_eq!(draft, before);
        }
    }
}
