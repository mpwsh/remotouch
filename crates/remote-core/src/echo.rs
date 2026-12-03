//! The echo (SPEC.md §7.4): the end of what was just typed, shown over
//! the pad so the typist sees what the computer got without looking up.
//!
//! It follows what was sent, not the hidden field: Backspace takes the
//! last character off, Enter or a key that moves the computer's cursor
//! starts afresh with the next character, and touching the pad clears
//! it.

/// How many characters the echo keeps. The label shows the newest
/// lines that fit; older text is only there to be cut.
const KEEP: usize = 160;

/// The text to show, and whether it changed since the host last looked.
#[derive(Debug, Default)]
pub struct Echo {
    text: String,
    /// The next character replaces the text instead of following it.
    fresh: bool,
    /// Bumped on every change, so the host redraws only then.
    version: u64,
}

impl Echo {
    /// The text to show; empty hides the label.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Changes every time the text does.
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// `text` was typed on the computer.
    pub fn typed(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if std::mem::take(&mut self.fresh) {
            self.text.clear();
        }
        self.text.push_str(text);
        let count = self.text.chars().count();
        if count > KEEP
            && let Some((at, _)) = self.text.char_indices().nth(count - KEEP)
        {
            self.text.drain(..at);
        }
        self.version += 1;
    }

    /// Backspace was pressed on the computer.
    pub fn backspace(&mut self) {
        if self.fresh {
            // Whatever it deletes is not on show.
            self.clear();
            return;
        }
        if self.text.pop().is_some() {
            self.version += 1;
        }
    }

    /// Enter, an arrow or a shortcut: what follows is somewhere else.
    pub const fn interrupt(&mut self) {
        self.fresh = true;
    }

    /// Hide it: the pad was touched, the keyboard went away, time
    /// passed.
    pub fn clear(&mut self) {
        self.fresh = false;
        if !self.text.is_empty() {
            self.text.clear();
            self.version += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_follows_what_came_before() {
        let mut e = Echo::default();
        e.typed("hel");
        e.typed("lo");
        assert_eq!(e.text(), "hello");
    }

    #[test]
    fn backspace_takes_off_the_last_character() {
        let mut e = Echo::default();
        e.typed("añ");
        e.backspace();
        assert_eq!(e.text(), "a");
    }

    #[test]
    fn after_an_interruption_the_next_text_starts_afresh() {
        let mut e = Echo::default();
        e.typed("search");
        e.interrupt();
        assert_eq!(e.text(), "search", "still shown until something follows");
        e.typed("n");
        assert_eq!(e.text(), "n");
    }

    #[test]
    fn backspace_after_an_interruption_clears_it() {
        let mut e = Echo::default();
        e.typed("ok");
        e.interrupt();
        e.backspace();
        assert_eq!(e.text(), "");
    }

    #[test]
    fn only_the_newest_characters_are_kept() {
        let mut e = Echo::default();
        e.typed(&"é".repeat(KEEP + 7));
        e.typed("z");
        assert_eq!(e.text().chars().count(), KEEP);
        assert!(e.text().ends_with('z'), "newest kept: {:?}", e.text());
    }

    #[test]
    fn the_version_changes_only_with_the_text() {
        let mut e = Echo::default();
        let start = e.version();
        e.backspace();
        e.clear();
        assert_eq!(e.version(), start, "nothing to change");
        e.typed("a");
        assert_ne!(e.version(), start);
    }
}
