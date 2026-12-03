//! The injector on an OS whose backend is not written yet (Windows and
//! Linux until their milestone, SPEC.md §14): it logs what it would
//! have done, once, and does nothing.

use protocol::{ChordKey, Mods, MouseButton};

use crate::{Injector, MediaKey};

/// Logs once, injects nothing.
#[derive(Debug, Default)]
pub struct Unsupported {
    warned: bool,
}

impl Unsupported {
    fn warn(&mut self) {
        if !self.warned {
            self.warned = true;
            log::warn!("input injection is not built for this OS yet; input is ignored");
        }
    }
}

impl Injector for Unsupported {
    fn move_by(&mut self, _dx: f64, _dy: f64) {
        self.warn();
    }

    fn button(&mut self, _button: MouseButton, _down: bool) {
        self.warn();
    }

    fn scroll(&mut self, _notches_x: f64, _notches_y: f64) {
        self.warn();
    }

    fn key(&mut self, _usage: u16, _down: bool) {
        self.warn();
    }

    fn text(&mut self, _text: &str) {
        self.warn();
    }

    fn chord(&mut self, _mods: Mods, _key: ChordKey) {
        self.warn();
    }

    fn media(&mut self, _key: MediaKey) {
        self.warn();
    }
}
