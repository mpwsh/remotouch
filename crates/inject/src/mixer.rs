//! Several phones, one keyboard and mouse (D11).
//!
//! Each phone's held keys and buttons are kept apart, and the OS sees a
//! key go down when the first phone presses it and up when the last one
//! lets go. When a phone leaves — disconnect, timeout, `ReleaseAll`,
//! Forget — exactly what it held is released. Pausing input releases
//! everything and ignores input until resumed.

use std::collections::{HashMap, HashSet};

use protocol::{Action, ChordKey, Mods, MouseButton, Os};

use crate::actions::{press_for, Press};
use crate::Injector;

/// Who is pressing: the server's id for a connected phone.
pub type ClientId = u64;

#[derive(Debug, Default)]
struct Holds {
    keys: HashSet<u16>,
    buttons: HashSet<MouseButton>,
}

/// The server's single way to inject input.
pub struct Mixer {
    injector: Box<dyn Injector>,
    os: Os,
    holds: HashMap<ClientId, Holds>,
    /// How many phones hold each key.
    key_counts: HashMap<u16, u32>,
    /// How many phones hold each button.
    button_counts: HashMap<MouseButton, u32>,
    paused: bool,
}

impl Mixer {
    /// A mixer over `injector`, translating actions for `os`.
    #[must_use]
    pub fn new(injector: Box<dyn Injector>, os: Os) -> Self {
        Self {
            injector,
            os,
            holds: HashMap::new(),
            key_counts: HashMap::new(),
            button_counts: HashMap::new(),
            paused: false,
        }
    }

    /// Whether input is paused.
    #[must_use]
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Pause (release everything, then ignore input) or resume.
    pub fn set_paused(&mut self, paused: bool) {
        if paused && !self.paused {
            let clients: Vec<ClientId> = self.holds.keys().copied().collect();
            for client in clients {
                self.release_all(client);
            }
        }
        self.paused = paused;
    }

    /// Move the pointer by this many pixels.
    pub fn move_by(&mut self, dx: f64, dy: f64) {
        if !self.paused && (dx != 0.0 || dy != 0.0) {
            self.injector.move_by(dx, dy);
        }
    }

    /// Scroll by this many notches.
    pub fn scroll(&mut self, notches_x: f64, notches_y: f64) {
        if !self.paused && (notches_x != 0.0 || notches_y != 0.0) {
            self.injector.scroll(notches_x, notches_y);
        }
    }

    /// `client` pressed or released a button.
    pub fn button(&mut self, client: ClientId, button: MouseButton, down: bool) {
        if self.paused {
            return;
        }
        let holds = self.holds.entry(client).or_default();
        if down {
            if !holds.buttons.insert(button) {
                return; // already held by this phone
            }
            let count = self.button_counts.entry(button).or_default();
            *count += 1;
            if *count == 1 {
                self.injector.button(button, true);
            }
        } else if holds.buttons.remove(&button) {
            self.release_button(button);
        }
    }

    /// `client` pressed or released a key.
    pub fn key(&mut self, client: ClientId, usage: u16, down: bool) {
        if self.paused {
            return;
        }
        let holds = self.holds.entry(client).or_default();
        if down {
            if holds.keys.insert(usage) {
                *self.key_counts.entry(usage).or_default() += 1;
            }
            // A second down from the same phone is its key repeat: the
            // OS sees it as one.
            self.injector.key(usage, true);
        } else if holds.keys.remove(&usage) {
            self.release_key(usage);
        }
    }

    /// Type text.
    pub fn text(&mut self, text: &str) {
        if !self.paused && !text.is_empty() {
            self.injector.text(text);
        }
    }

    /// Press a chord.
    pub fn chord(&mut self, mods: Mods, key: ChordKey) {
        if !self.paused {
            self.injector.chord(mods, key);
        }
    }

    /// Do an action the way this OS spells it.
    pub fn action(&mut self, action: Action) {
        if self.paused {
            return;
        }
        match press_for(self.os, action) {
            Press::Chord(mods, key) => self.injector.chord(mods, key),
            Press::Media(key) => self.injector.media(key),
        }
    }

    /// Let go of everything `client` holds, and forget it.
    pub fn release_all(&mut self, client: ClientId) {
        let Some(holds) = self.holds.remove(&client) else {
            return;
        };
        for usage in holds.keys {
            self.release_key(usage);
        }
        for button in holds.buttons {
            self.release_button(button);
        }
    }

    fn release_key(&mut self, usage: u16) {
        if let Some(count) = self.key_counts.get_mut(&usage) {
            *count -= 1;
            if *count == 0 {
                self.key_counts.remove(&usage);
                self.injector.key(usage, false);
            }
        }
    }

    fn release_button(&mut self, button: MouseButton) {
        if let Some(count) = self.button_counts.get_mut(&button) {
            *count -= 1;
            if *count == 0 {
                self.button_counts.remove(&button);
                self.injector.button(button, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::keys;

    use super::*;
    use crate::mock::{Call, Recorder};
    use crate::MediaKey;

    fn mixer() -> (Mixer, Recorder) {
        let recorder = Recorder::default();
        let mixer = Mixer::new(Box::new(recorder.clone()), Os::MacOs);
        (mixer, recorder)
    }

    #[test]
    fn a_phone_that_leaves_releases_what_it_held() {
        let (mut m, rec) = mixer();
        m.key(1, keys::LEFT_SHIFT, true);
        m.button(1, MouseButton::Left, true);
        rec.clear();
        m.release_all(1);
        let calls = rec.calls();
        assert!(
            calls.contains(&Call::Key(keys::LEFT_SHIFT, false)),
            "{calls:?}"
        );
        assert!(
            calls.contains(&Call::Button(MouseButton::Left, false)),
            "{calls:?}"
        );
        assert_eq!(calls.len(), 2, "{calls:?}");
    }

    #[test]
    fn one_phone_leaving_does_not_release_another_phones_key() {
        let (mut m, rec) = mixer();
        m.key(1, keys::LEFT_SHIFT, true);
        m.key(2, keys::LEFT_SHIFT, true);
        rec.clear();
        m.release_all(1);
        assert_eq!(rec.calls(), [], "phone 2 still holds Shift");
        m.key(2, keys::LEFT_SHIFT, false);
        assert_eq!(rec.calls(), [Call::Key(keys::LEFT_SHIFT, false)]);
    }

    #[test]
    fn a_button_two_phones_hold_goes_down_once_and_up_once() {
        let (mut m, rec) = mixer();
        m.button(1, MouseButton::Left, true);
        m.button(2, MouseButton::Left, true);
        m.button(1, MouseButton::Left, false);
        m.button(2, MouseButton::Left, false);
        assert_eq!(
            rec.calls(),
            [
                Call::Button(MouseButton::Left, true),
                Call::Button(MouseButton::Left, false)
            ]
        );
    }

    #[test]
    fn a_key_up_for_a_key_never_pressed_is_ignored() {
        let (mut m, rec) = mixer();
        m.key(1, keys::ENTER, false);
        assert_eq!(rec.calls(), []);
    }

    #[test]
    fn pausing_releases_everything_and_drops_input_until_resumed() {
        let (mut m, rec) = mixer();
        m.key(1, keys::LEFT_META, true);
        rec.clear();
        m.set_paused(true);
        m.move_by(5.0, 5.0);
        m.text("ignored");
        m.key(1, keys::ENTER, true);
        assert_eq!(rec.calls(), [Call::Key(keys::LEFT_META, false)]);
        m.set_paused(false);
        m.text("hi");
        assert_eq!(rec.calls().last(), Some(&Call::Text("hi".into())));
    }

    #[test]
    fn actions_become_this_oss_shortcut() {
        let (mut m, rec) = mixer();
        m.action(Action::Paste);
        m.action(Action::Mute);
        assert_eq!(
            rec.calls(),
            [
                Call::Chord(Mods::META, ChordKey::Char('v')),
                Call::Media(MediaKey::Mute)
            ]
        );
    }

    #[test]
    fn a_held_key_repeats_without_counting_twice() {
        let (mut m, rec) = mixer();
        m.key(1, keys::BACKSPACE, true);
        m.key(1, keys::BACKSPACE, true);
        m.key(1, keys::BACKSPACE, false);
        assert_eq!(
            rec.calls(),
            [
                Call::Key(keys::BACKSPACE, true),
                Call::Key(keys::BACKSPACE, true),
                Call::Key(keys::BACKSPACE, false)
            ]
        );
    }
}
