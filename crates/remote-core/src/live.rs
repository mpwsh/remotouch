//! Live typing (SPEC.md §7.4): every change in a hidden text field
//! becomes keys on the computer.
//!
//! Phone keyboards do not send key presses; they edit text, sometimes a
//! whole word at once (autocorrect, a swipe, Android's composing word).
//! So the field is compared with what it held before: what was removed
//! is that many Backspaces, what was added is typed. The field always
//! starts with an invisible sentinel, so Backspace on an "empty" field
//! still changes it.

/// The invisible first character of the field (ZERO WIDTH SPACE).
pub const SENTINEL: char = '\u{200B}';

/// Past this many characters the field is emptied (back to the
/// sentinel) between words, so a long session stays cheap.
const RESET_AFTER: usize = 64;

/// What to send for one change of the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Press Backspace this many times.
    Backspaces(usize),
    /// Type this text.
    Text(String),
    /// Press Enter.
    Enter,
}

/// The field as last seen.
#[derive(Debug)]
pub struct LiveField {
    last: Vec<char>,
}

impl Default for LiveField {
    fn default() -> Self {
        Self {
            last: vec![SENTINEL],
        }
    }
}

/// The result of one change: what to send, and the text to put back in
/// the field when it should be reset.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Change {
    /// What to send, in order.
    pub edits: Vec<Edit>,
    /// Set the field to this, when `Some`.
    pub reset_to: Option<String>,
}

impl LiveField {
    /// What a fresh field holds.
    #[must_use]
    pub fn initial() -> String {
        SENTINEL.to_string()
    }

    /// The field now reads `text` (with any composing text the keyboard
    /// shows appended: it is on the screen, so it is typed). `composing`
    /// says whether the keyboard is mid-word: the field is never reset
    /// under it.
    pub fn changed(&mut self, text: &str, composing: bool) -> Change {
        let mut now: Vec<char> = text.chars().collect();
        // The computer's cursor is at the end of what was typed, so the
        // field is compared from its start. One exception: a field
        // focused from code can have its cursor before the sentinel,
        // and what is typed there lands in front of it. Moved behind
        // the sentinel it reads as what it is: typed text.
        if let Some(at) = now.iter().position(|c| *c == SENTINEL)
            && at > 0
        {
            let sentinel = now.remove(at);
            now.insert(0, sentinel);
        }
        let same = self
            .last
            .iter()
            .zip(&now)
            .take_while(|(a, b)| a == b)
            .count();
        let removed = self.last.len() - same;
        let added: String = now[same..].iter().collect();
        let sentinel_gone = !now.contains(&SENTINEL);

        let mut edits = Vec::new();
        // The sentinel stands for "what was before": deleting it alone
        // is one Backspace. Deleted with more, it was never typed.
        let backspaces = if sentinel_gone && removed > 1 {
            removed - 1
        } else {
            removed
        };
        if backspaces > 0 {
            edits.push(Edit::Backspaces(backspaces));
        }
        let mut run = String::new();
        for c in added.chars().filter(|c| *c != SENTINEL) {
            if c == '\n' || c == '\r' {
                if !run.is_empty() {
                    edits.push(Edit::Text(std::mem::take(&mut run)));
                }
                edits.push(Edit::Enter);
            } else {
                run.push(c);
            }
        }
        if !run.is_empty() {
            edits.push(Edit::Text(run));
        }

        let mut reset_to = None;
        if sentinel_gone || !text.starts_with(SENTINEL) {
            let kept: String = now.iter().filter(|c| **c != SENTINEL).collect();
            reset_to = Some(format!("{SENTINEL}{kept}"));
        } else if !composing && now.len() > RESET_AFTER && now.last() == Some(&' ') {
            reset_to = Some(Self::initial());
        } else if now.iter().any(|c| *c == '\n' || *c == '\r') {
            // A multi-line field: keep it one line.
            reset_to = Some(Self::initial());
        }
        self.last = match &reset_to {
            Some(text) => text.chars().collect(),
            None => now,
        };
        Change { edits, reset_to }
    }

    /// Forget the field (it was cleared or replaced from outside).
    pub fn reset(&mut self) {
        self.last = vec![SENTINEL];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str) -> String {
        format!("{SENTINEL}{text}")
    }

    #[test]
    fn typed_characters_are_typed() {
        let mut f = LiveField::default();
        assert_eq!(
            f.changed(&field("h"), false).edits,
            [Edit::Text("h".into())]
        );
        assert_eq!(
            f.changed(&field("hi"), false).edits,
            [Edit::Text("i".into())]
        );
    }

    #[test]
    fn backspace_on_an_empty_field_is_one_backspace() {
        let mut f = LiveField::default();
        let change = f.changed("", false);
        assert_eq!(change.edits, [Edit::Backspaces(1)]);
        assert_eq!(change.reset_to, Some(LiveField::initial()));
    }

    #[test]
    fn an_autocorrected_word_is_rewritten_by_its_difference() {
        let mut f = LiveField::default();
        f.changed(&field("teh "), false);
        assert_eq!(
            f.changed(&field("the "), false).edits,
            [Edit::Backspaces(3), Edit::Text("he ".into())]
        );
    }

    #[test]
    fn a_composing_word_is_typed_as_it_grows() {
        let mut f = LiveField::default();
        // Android: the composing word is shown, then committed.
        f.changed(&field("hel"), true);
        assert_eq!(
            f.changed(&field("hello"), true).edits,
            [Edit::Text("lo".into())]
        );
        assert_eq!(f.changed(&field("hello"), false).edits, []);
    }

    #[test]
    fn a_newline_is_enter() {
        let mut f = LiveField::default();
        let change = f.changed(&field("ok\n"), false);
        assert_eq!(change.edits, [Edit::Text("ok".into()), Edit::Enter]);
        assert_eq!(change.reset_to, Some(LiveField::initial()));
    }

    #[test]
    fn selecting_all_and_deleting_does_not_count_the_sentinel() {
        let mut f = LiveField::default();
        f.changed(&field("ab"), false);
        assert_eq!(f.changed("", false).edits, [Edit::Backspaces(2)]);
    }

    #[test]
    fn a_long_field_resets_between_words_only() {
        let mut f = LiveField::default();
        let long = "x".repeat(70);
        assert_eq!(f.changed(&field(&long), false).reset_to, None);
        let change = f.changed(&field(&format!("{long} ")), false);
        assert_eq!(change.reset_to, Some(LiveField::initial()));
        assert_eq!(change.edits, [Edit::Text(" ".into())]);
    }

    #[test]
    fn a_key_typed_before_the_sentinel_is_typed_once() {
        // A field focused from code keeps its cursor at the start.
        let mut f = LiveField::default();
        let change = f.changed(&format!("a{SENTINEL}"), false);
        assert_eq!(change.edits, [Edit::Text("a".into())]);
        // Put back in order, so the next key compares from the end.
        assert_eq!(change.reset_to, Some(field("a")));
    }

    #[test]
    fn a_repeated_letter_at_the_end_is_one_more_letter() {
        let mut f = LiveField::default();
        f.changed(&field("ab"), false);
        assert_eq!(
            f.changed(&field("abb"), false).edits,
            [Edit::Text("b".into())]
        );
    }
}
