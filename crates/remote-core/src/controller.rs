//! The remote screen's brain, on the UI thread: touches, strip keys and
//! typing in; wire messages and haptics out. No UI and no network here,
//! so it is tested with a recording [`Sink`].

use std::time::Instant;

use protocol::{keys, ChordKey, ClientMessage, Mods, Motion, MouseButton};

use crate::echo::Echo;
use crate::gesture::{pointer_gain, Gesture, Gestures};
use crate::live::{Edit, LiveField};
use crate::motion::Totals;
use crate::scroll::Strip;
use crate::strip::{modifier_usages, Level, Modifiers, Press};
use crate::twofinger::{Out as TwoOut, Phase as TouchPhase, TwoFingers};

/// Where the controller's messages go: the session, or a test.
pub trait Sink {
    /// A Control-lane message.
    fn control(&self, message: ClientMessage);
    /// A Motion datagram.
    fn motion(&self, motion: Motion);
}

impl Sink for crate::session::Session {
    fn control(&self, message: ClientMessage) {
        crate::session::Session::control(self, message);
    }

    fn motion(&self, motion: Motion) {
        crate::session::Session::motion(self, motion);
    }
}

/// A haptic the host plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptic {
    /// A click landed.
    Light,
    /// A long press fired.
    Medium,
    /// A modifier changed, a scroll notch passed.
    Selection,
}

/// The remote screen's state.
pub struct Controller<S: Sink> {
    sink: S,
    totals: Totals,
    gestures: Gestures,
    strip: Strip,
    two: TwoFingers,
    mods: Modifiers,
    live: LiveField,
    echo: Echo,
    /// Pointer speed, 0.5–2.
    pub speed: f32,
    /// Play haptics.
    pub vibration: bool,
    /// Modifiers held through a drag or a held click button.
    held_mods: Mods,
    /// Haptics to play, taken by the host after each call.
    haptics: Vec<Haptic>,
}

impl<S: Sink> Controller<S> {
    /// A controller sending to `sink`.
    pub fn new(sink: S) -> Self {
        Self {
            sink,
            totals: Totals::default(),
            gestures: Gestures::default(),
            strip: Strip::default(),
            two: TwoFingers::default(),
            mods: Modifiers::default(),
            live: LiveField::default(),
            echo: Echo::default(),
            speed: 1.0,
            vibration: true,
            held_mods: Mods::NONE,
            haptics: Vec::new(),
        }
    }

    /// The sink, for the host.
    pub fn sink(&self) -> &S {
        &self.sink
    }

    /// A new connection was welcomed: the computer's totals start from
    /// zero, so ours do.
    pub fn connected(&mut self) {
        self.totals = Totals::default();
        self.held_mods = Mods::NONE;
    }

    /// Scroll with the finger (natural) or against it.
    pub fn set_natural_scroll(&mut self, natural: bool) {
        self.strip.natural = natural;
        self.two.set_natural(natural);
    }

    /// Haptics produced since the last call.
    pub fn take_haptics(&mut self) -> Vec<Haptic> {
        std::mem::take(&mut self.haptics)
    }

    /// Whether the host should keep calling [`Self::tick`]: a finger is
    /// on the pad (long press) or a flick is running.
    #[must_use]
    pub fn needs_ticks(&self) -> bool {
        self.gestures.touching() || self.strip.flinging() || self.two.flinging()
    }

    /// The level of a sticky modifier, for its key's look.
    #[must_use]
    pub fn modifier_level(&self, m: Mods) -> Level {
        self.mods.level(m)
    }

    // ── The touchpad ────────────────────────────────────────────────

    /// A finger went down on the pad, at points `(x, y)`.
    pub fn pad_down(&mut self, now: Instant, x: f32, y: f32) {
        self.echo.clear();
        // Two fingers have it: Slint reports the finger left behind as
        // a new touch, which must not move the pointer.
        if self.two.engaged() {
            return;
        }
        let out = self.gestures.down(now, x, y);
        self.apply(out);
    }

    /// The finger moved.
    pub fn pad_move(&mut self, now: Instant, x: f32, y: f32) {
        if self.two.engaged() {
            return;
        }
        let out = self.gestures.moved(now, x, y);
        self.apply(out);
    }

    /// The finger lifted.
    pub fn pad_up(&mut self, now: Instant) {
        // Slint lifts the first finger when the second lands; by then
        // two fingers have it and this is no tap.
        if self.two.engaged() {
            return;
        }
        let out = self.gestures.up(now);
        self.apply(out);
    }

    /// The touch was taken away.
    pub fn pad_cancel(&mut self) {
        let out = self.gestures.cancel();
        self.apply(out);
    }

    /// Time passed: long presses and flicks.
    pub fn tick(&mut self, now: Instant) {
        let out = self.gestures.tick(now);
        self.apply(out);
        let scrolled = self.strip.tick(now);
        self.scroll(scrolled);
        if let Some(out) = self.two.tick(now) {
            self.two_fingers(out);
        }
    }

    /// Any raw touch on the screen, in points (the host's, beside
    /// Slint's one-finger events), for two-finger gestures.
    pub fn touch(&mut self, now: Instant, id: u64, x: f32, y: f32, phase: TouchPhase) {
        let pad_touched = self.gestures.touching();
        for out in self.two.touch(now, id, x, y, phase, pad_touched) {
            self.two_fingers(out);
        }
    }

    fn two_fingers(&mut self, out: TwoOut) {
        match out {
            TwoOut::Began => {
                let ended = self.gestures.cancel();
                self.apply(ended);
            }
            TwoOut::Scroll { x, y } => {
                self.totals.add_scroll(x, y);
                self.flush_motion();
            }
            TwoOut::RightClick => {
                self.click(MouseButton::Right);
                self.haptic(Haptic::Medium);
            }
        }
    }

    fn apply(&mut self, gestures: Vec<Gesture>) {
        for gesture in gestures {
            match gesture {
                Gesture::Move { dx, dy, dt } => {
                    let gain = pointer_gain(dx, dy, dt, self.speed);
                    self.totals.add_pointer(dx * gain, dy * gain);
                    self.flush_motion();
                }
                Gesture::Click => {
                    self.click(MouseButton::Left);
                    self.haptic(Haptic::Light);
                }
                Gesture::RightClick => {
                    self.click(MouseButton::Right);
                    self.haptic(Haptic::Medium);
                }
                Gesture::DragStart => {
                    self.button(MouseButton::Left, true);
                    self.haptic(Haptic::Light);
                }
                Gesture::DragEnd => self.button(MouseButton::Left, false),
            }
        }
    }

    /// A click button under the pad went down or up.
    pub fn button(&mut self, button: MouseButton, down: bool) {
        self.flush_motion();
        if down {
            self.echo.clear();
            self.held_mods = self.mods.active();
            self.hold_mods(self.held_mods, true);
        }
        self.sink.control(ClientMessage::Button {
            button,
            down,
            at: self.totals.pointer(),
            seq: self.totals.seq(),
        });
        if !down {
            self.hold_mods(self.held_mods, false);
            self.held_mods = Mods::NONE;
            self.mods.used();
        }
    }

    fn click(&mut self, button: MouseButton) {
        self.button(button, true);
        self.button(button, false);
    }

    fn hold_mods(&self, mods: Mods, down: bool) {
        for usage in modifier_usages(mods) {
            self.sink.control(ClientMessage::Key { usage, down });
        }
    }

    fn flush_motion(&mut self) {
        if let Some(packet) = self.totals.packet() {
            self.sink.motion(packet);
        }
    }

    // ── The scroll strip ────────────────────────────────────────────

    /// A finger touched the strip at height `y`.
    pub fn strip_down(&mut self, now: Instant, y: f32) {
        self.echo.clear();
        self.strip.down(now, y);
    }

    /// It moved.
    pub fn strip_move(&mut self, now: Instant, y: f32) {
        let scrolled = self.strip.moved(now, y);
        self.scroll(scrolled);
    }

    /// It lifted (maybe leaving a flick).
    pub fn strip_up(&mut self, now: Instant) {
        self.strip.up(now);
    }

    fn scroll(&mut self, scrolled: crate::scroll::Scrolled) {
        if scrolled.notches != 0.0 {
            self.totals.add_scroll(0.0, scrolled.notches);
            self.flush_motion();
        }
        if scrolled.tick {
            self.haptic(Haptic::Selection);
        }
    }

    // ── Keys ────────────────────────────────────────────────────────

    /// A sticky modifier was tapped; returns its new level.
    pub fn tap_modifier(&mut self, m: Mods) -> Level {
        self.haptic(Haptic::Selection);
        self.mods.tap(m)
    }

    /// A strip key went down (again, while held: a repeat) or up.
    pub fn press(&mut self, press: Press, down: bool) {
        match press {
            Press::Key(0) => {}
            Press::Key(usage) => {
                let mods = self.mods.active();
                if down {
                    if usage == keys::BACKSPACE && mods.is_empty() {
                        self.echo.backspace();
                    } else {
                        self.echo.interrupt();
                    }
                }
                if mods.is_empty() {
                    self.sink.control(ClientMessage::Key { usage, down });
                } else if down {
                    self.sink.control(ClientMessage::Chord {
                        mods,
                        key: ChordKey::Hid(usage),
                    });
                    self.mods.used();
                }
            }
            Press::Action(action) => {
                if down {
                    self.echo.interrupt();
                    self.sink.control(ClientMessage::Action(action));
                }
            }
            Press::Chord(mods, key) => {
                if down {
                    self.echo.interrupt();
                    self.sink.control(ClientMessage::Chord {
                        mods: mods.with(self.mods.active()),
                        key,
                    });
                    self.mods.used();
                }
            }
        }
    }

    fn tap_key(&self, usage: u16) {
        self.sink.control(ClientMessage::Key { usage, down: true });
        self.sink.control(ClientMessage::Key { usage, down: false });
    }

    /// Type `text`: a lone character with modifiers held is a shortcut.
    fn type_text(&mut self, text: &str) {
        let mods = self.mods.active();
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && !mods.is_empty()
        {
            self.sink.control(ClientMessage::Chord {
                mods,
                key: ChordKey::Char(c),
            });
            self.mods.used();
            self.echo.interrupt();
            return;
        }
        self.echo.typed(text);
        let all: Vec<char> = text.chars().collect();
        for chunk in all.chunks(protocol::MAX_TEXT_CHARS) {
            self.sink
                .control(ClientMessage::Text(chunk.iter().collect()));
        }
    }

    // ── Typing ──────────────────────────────────────────────────────

    /// The hidden typing field changed. Returns the text to put back in the
    /// field when it is reset.
    pub fn live_changed(&mut self, text: &str, composing: bool) -> Option<String> {
        let change = self.live.changed(text, composing);
        for edit in change.edits {
            match edit {
                Edit::Backspaces(n) => {
                    for _ in 0..n {
                        self.backspace();
                    }
                }
                Edit::Text(text) => self.type_text(&text),
                Edit::Enter => self.live_enter(),
            }
        }
        change.reset_to
    }

    /// The keyboard's return key.
    pub fn live_enter(&mut self) {
        self.tap_key(keys::ENTER);
        self.echo.interrupt();
    }

    /// The keyboard's Backspace with nothing typed in the field: it
    /// goes straight to the computer, once per press or repeat, without
    /// waiting for the field to be refilled (SPEC.md D38).
    pub fn backspace(&mut self) {
        self.tap_key(keys::BACKSPACE);
        self.echo.backspace();
    }

    /// The end of what was just typed, to show over the pad.
    #[must_use]
    pub fn echo(&self) -> &str {
        self.echo.text()
    }

    /// Changes whenever [`Self::echo`] does.
    #[must_use]
    pub const fn echo_version(&self) -> u64 {
        self.echo.version()
    }

    /// Stop showing what was typed.
    pub fn clear_echo(&mut self) {
        self.echo.clear();
    }

    /// The typing field was set from outside: start comparing afresh.
    pub fn live_reset(&mut self) -> String {
        self.live.reset();
        LiveField::initial()
    }

    // ── Leaving ─────────────────────────────────────────────────────

    /// The remote screen closes or the app leaves the foreground: let
    /// go of everything.
    pub fn release_all(&mut self) {
        self.pad_cancel();
        self.echo.clear();
        self.mods.clear();
        self.held_mods = Mods::NONE;
        self.sink.control(ClientMessage::ReleaseAll);
    }

    fn haptic(&mut self, haptic: Haptic) {
        if self.vibration {
            self.haptics.push(haptic);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::time::Duration;

    use protocol::{Action, Point};

    use super::*;

    #[derive(Default)]
    struct Recorder {
        control: RefCell<Vec<ClientMessage>>,
        motion: RefCell<Vec<Motion>>,
    }

    impl Sink for &Recorder {
        fn control(&self, message: ClientMessage) {
            self.control.borrow_mut().push(message);
        }

        fn motion(&self, motion: Motion) {
            self.motion.borrow_mut().push(motion);
        }
    }

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_click_lands_where_the_last_motion_left_the_pointer() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        let t = Instant::now();
        c.pad_down(t, 0.0, 0.0);
        c.pad_move(at(t, 16), 10.0, 0.0);
        c.pad_up(at(t, 400));
        c.pad_down(at(t, 1000), 0.0, 0.0);
        c.pad_up(at(t, 1080));
        let last = *rec.motion.borrow().last().expect("moved");
        let control = rec.control.borrow();
        assert_eq!(
            control[..],
            [
                ClientMessage::Button {
                    button: MouseButton::Left,
                    down: true,
                    at: last.pointer,
                    seq: last.seq
                },
                ClientMessage::Button {
                    button: MouseButton::Left,
                    down: false,
                    at: last.pointer,
                    seq: last.seq
                },
            ]
        );
    }

    #[test]
    fn a_sticky_modifier_holds_through_one_click() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        c.tap_modifier(Mods::META);
        let t = Instant::now();
        c.pad_down(t, 0.0, 0.0);
        c.pad_up(at(t, 50));
        let at0 = Point::default();
        assert_eq!(
            rec.control.borrow()[..],
            [
                ClientMessage::Key {
                    usage: keys::LEFT_META,
                    down: true
                },
                ClientMessage::Button {
                    button: MouseButton::Left,
                    down: true,
                    at: at0,
                    seq: 0
                },
                ClientMessage::Button {
                    button: MouseButton::Left,
                    down: false,
                    at: at0,
                    seq: 0
                },
                ClientMessage::Key {
                    usage: keys::LEFT_META,
                    down: false
                },
            ]
        );
        assert_eq!(c.modifier_level(Mods::META), Level::Off);
    }

    #[test]
    fn a_letter_typed_with_a_modifier_is_a_shortcut() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        c.tap_modifier(Mods::CTRL);
        c.live_changed("\u{200B}c", false);
        assert_eq!(
            rec.control.borrow()[..],
            [ClientMessage::Chord {
                mods: Mods::CTRL,
                key: ChordKey::Char('c')
            }]
        );
    }

    #[test]
    fn typed_text_is_echoed_until_the_pad_is_touched() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        c.live_changed("\u{200B}hi", false);
        c.backspace();
        assert_eq!(c.echo(), "h");
        c.pad_down(Instant::now(), 0.0, 0.0);
        assert_eq!(c.echo(), "");
    }

    #[test]
    fn each_backspace_on_an_empty_field_is_one_key_press() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        c.backspace();
        c.backspace();
        let presses = rec
            .control
            .borrow()
            .iter()
            .filter(|m| {
                **m == ClientMessage::Key {
                    usage: keys::BACKSPACE,
                    down: true,
                }
            })
            .count();
        assert_eq!(presses, 2);
    }

    #[test]
    fn a_shortcut_is_not_echoed() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        c.live_changed("\u{200B}a", false);
        c.tap_modifier(Mods::CTRL);
        c.live_changed("\u{200B}ac", false);
        assert_eq!(c.echo(), "a", "the shortcut stays off the echo");
    }

    #[test]
    fn typed_text_longer_than_a_message_goes_in_pieces() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        let text = "a".repeat(protocol::MAX_TEXT_CHARS + 5);
        c.live_changed(&format!("{}{text}", crate::live::SENTINEL), false);
        let sent = rec.control.borrow();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1], ClientMessage::Text("aaaaa".into()));
    }

    #[test]
    fn a_strip_key_with_a_locked_modifier_is_a_chord_each_time() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        c.tap_modifier(Mods::ALT);
        c.tap_modifier(Mods::ALT); // locked
        c.press(Press::Key(keys::LEFT), true);
        c.press(Press::Key(keys::LEFT), false);
        c.press(Press::Key(keys::LEFT), true);
        let chord = ClientMessage::Chord {
            mods: Mods::ALT,
            key: ChordKey::Hid(keys::LEFT),
        };
        assert_eq!(rec.control.borrow()[..], [chord.clone(), chord]);
    }

    #[test]
    fn actions_go_once_on_press() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        c.press(Press::Action(Action::Copy), true);
        c.press(Press::Action(Action::Copy), false);
        assert_eq!(
            rec.control.borrow()[..],
            [ClientMessage::Action(Action::Copy)]
        );
    }

    #[test]
    fn leaving_lets_go_of_a_drag_and_tells_the_computer() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        let t = Instant::now();
        c.pad_down(t, 0.0, 0.0);
        c.pad_up(at(t, 50));
        c.pad_down(at(t, 150), 0.0, 0.0);
        c.pad_move(at(t, 170), 20.0, 0.0);
        rec.control.borrow_mut().clear();
        c.release_all();
        let sent = rec.control.borrow();
        assert!(matches!(
            sent[0],
            ClientMessage::Button {
                button: MouseButton::Left,
                down: false,
                ..
            }
        ));
        assert_eq!(sent.last(), Some(&ClientMessage::ReleaseAll));
    }

    #[test]
    fn scrolling_the_strip_sends_scroll_totals() {
        let rec = Recorder::default();
        let mut c = Controller::new(&rec);
        let t = Instant::now();
        c.strip_down(t, 200.0);
        c.strip_move(at(t, 16), 200.0 - crate::scroll::POINTS_PER_NOTCH);
        let motion = *rec.motion.borrow().last().expect("scrolled");
        assert_eq!(motion.scroll.y, protocol::messages::SCROLL_UNITS_PER_NOTCH);
    }
}
