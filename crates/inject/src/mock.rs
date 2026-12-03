//! An injector that records what it was asked to do, for tests here and
//! in the server.

use std::sync::{Arc, Mutex};

use protocol::{ChordKey, Mods, MouseButton};

use crate::{Injector, MediaKey};

/// One recorded call.
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    /// `move_by`.
    Move(f64, f64),
    /// `button`.
    Button(MouseButton, bool),
    /// `scroll`.
    Scroll(f64, f64),
    /// `key`.
    Key(u16, bool),
    /// `text`.
    Text(String),
    /// `chord`.
    Chord(Mods, ChordKey),
    /// `media`.
    Media(MediaKey),
}

/// Records every call; clones share the record.
#[derive(Debug, Clone, Default)]
pub struct Recorder {
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Recorder {
    /// Everything recorded so far.
    ///
    /// # Panics
    /// If a test panicked while recording (poisoned lock).
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().expect("recorder lock").clone()
    }

    /// Forget what was recorded.
    ///
    /// # Panics
    /// If a test panicked while recording (poisoned lock).
    pub fn clear(&self) {
        self.calls.lock().expect("recorder lock").clear();
    }

    fn push(&self, call: Call) {
        self.calls.lock().expect("recorder lock").push(call);
    }
}

impl Injector for Recorder {
    fn move_by(&mut self, dx: f64, dy: f64) {
        self.push(Call::Move(dx, dy));
    }

    fn button(&mut self, button: MouseButton, down: bool) {
        self.push(Call::Button(button, down));
    }

    fn scroll(&mut self, notches_x: f64, notches_y: f64) {
        self.push(Call::Scroll(notches_x, notches_y));
    }

    fn key(&mut self, usage: u16, down: bool) {
        self.push(Call::Key(usage, down));
    }

    fn text(&mut self, text: &str) {
        self.push(Call::Text(text.to_string()));
    }

    fn chord(&mut self, mods: Mods, key: ChordKey) {
        self.push(Call::Chord(mods, key));
    }

    fn media(&mut self, key: MediaKey) {
        self.push(Call::Media(key));
    }
}
