//! The keys strip (SPEC.md §7.5): sticky modifiers labelled for the
//! computer's OS, and pages of keys, shortcuts and media keys.

use protocol::{keys, Action, ChordKey, Mods, Os};
use serde::{Deserialize, Serialize};

/// What a strip key sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Press {
    /// A key by HID usage; with active modifiers it becomes a chord.
    Key(u16),
    /// A shortcut the computer spells for its OS.
    Action(Action),
    /// A fixed chord.
    Chord(Mods, ChordKey),
}

/// A glyph the UI draws for a key; `Text` keys show their label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// The label alone.
    Text,
    /// ← → ↑ ↓.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Enter.
    Enter,
    /// Backspace.
    Backspace,
    /// Media: previous, play/pause, next.
    Previous,
    /// Play/pause.
    PlayPause,
    /// Next.
    Next,
    /// Volume down.
    VolumeDown,
    /// Volume up.
    VolumeUp,
    /// Mute.
    Mute,
    /// ⌘.
    Command,
    /// ⌥.
    Option,
    /// The Custom page's add button.
    Add,
}

/// One key on the strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripKey {
    /// What it sends.
    pub press: Press,
    /// Its label (also the accessible name when it shows a glyph).
    pub label: String,
    /// What it shows.
    pub glyph: Glyph,
    /// Holding it repeats (arrows, Backspace).
    pub repeats: bool,
}

/// The strip's pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Esc, Tab, arrows, editing keys.
    Keys,
    /// F1–F12.
    FKeys,
    /// Media keys.
    Media,
    /// Copy, paste and the rest.
    Shortcuts,
    /// The user's own buttons.
    Custom,
}

impl Page {
    /// Every page, in order.
    pub const ALL: [Page; 5] = [
        Page::Keys,
        Page::FKeys,
        Page::Media,
        Page::Shortcuts,
        Page::Custom,
    ];

    /// The page's tab label.
    #[must_use]
    pub fn label(self) -> String {
        i18n::translate(
            match self {
                Page::Keys => "phone-page-keys",
                Page::FKeys => "phone-page-fn",
                Page::Media => "phone-page-media",
                Page::Shortcuts => "phone-page-shortcuts",
                Page::Custom => "phone-page-custom",
            },
            None,
        )
    }
}

/// The keys beside the modifiers while the phone's keyboard is up: the
/// ones it lacks. Backspace and Return are on the keyboard itself.
#[must_use]
pub fn typing_keys() -> Vec<StripKey> {
    vec![
        key(keys::ESCAPE, "Esc", Glyph::Text, false),
        key(keys::TAB, "Tab", Glyph::Text, false),
        key(keys::LEFT, "Left", Glyph::Left, true),
        key(keys::UP, "Up", Glyph::Up, true),
        key(keys::DOWN, "Down", Glyph::Down, true),
        key(keys::RIGHT, "Right", Glyph::Right, true),
        key(keys::HOME, "Home", Glyph::Text, false),
        key(keys::END, "End", Glyph::Text, false),
        key(keys::PAGE_UP, "PgUp", Glyph::Text, true),
        key(keys::PAGE_DOWN, "PgDn", Glyph::Text, true),
        key(keys::DELETE, "Del", Glyph::Text, true),
    ]
}

fn key(usage: u16, label: &str, glyph: Glyph, repeats: bool) -> StripKey {
    StripKey {
        press: Press::Key(usage),
        label: label.to_string(),
        glyph,
        repeats,
    }
}

fn action(action: Action, glyph: Glyph) -> StripKey {
    StripKey {
        press: Press::Action(action),
        label: action_label(action),
        glyph,
        repeats: false,
    }
}

/// The words for an action.
#[must_use]
pub fn action_label(action: Action) -> String {
    let id = match action {
        Action::Copy => "action-copy",
        Action::Cut => "action-cut",
        Action::Paste => "action-paste",
        Action::Undo => "action-undo",
        Action::Redo => "action-redo",
        Action::SelectAll => "action-select-all",
        Action::Find => "action-find",
        Action::SwitchApp => "action-switch-app",
        Action::NewTab => "action-new-tab",
        Action::CloseTab => "action-close-tab",
        Action::ShowDesktop => "action-show-desktop",
        Action::PlayPause => "action-play-pause",
        Action::NextTrack => "action-next",
        Action::PrevTrack => "action-previous",
        Action::VolumeUp => "action-volume-up",
        Action::VolumeDown => "action-volume-down",
        Action::Mute => "action-mute",
    };
    i18n::translate(id, None)
}

/// The most custom buttons a computer has.
pub const MAX_CUSTOM: usize = 10;

/// The keys of a page. `custom` holds the Custom page's buttons; that
/// page ends with an add button while there is room for more. `os`
/// spells the custom buttons' shortcuts.
#[must_use]
pub fn page_keys(page: Page, custom: &[Press], os: Os) -> Vec<StripKey> {
    match page {
        // Key caps keep their usual English names: that is what the
        // keys say on most keyboards.
        Page::Keys => vec![
            key(keys::ESCAPE, "Esc", Glyph::Text, false),
            key(keys::TAB, "Tab", Glyph::Text, false),
            key(keys::LEFT, "Left", Glyph::Left, true),
            key(keys::UP, "Up", Glyph::Up, true),
            key(keys::DOWN, "Down", Glyph::Down, true),
            key(keys::RIGHT, "Right", Glyph::Right, true),
            key(keys::BACKSPACE, "Backspace", Glyph::Backspace, true),
            key(keys::ENTER, "Enter", Glyph::Enter, false),
            key(keys::HOME, "Home", Glyph::Text, false),
            key(keys::END, "End", Glyph::Text, false),
            key(keys::PAGE_UP, "PgUp", Glyph::Text, true),
            key(keys::PAGE_DOWN, "PgDn", Glyph::Text, true),
            key(keys::DELETE, "Del", Glyph::Text, true),
        ],
        Page::FKeys => (1..=12)
            .filter_map(|n| {
                keys::f_key(n).map(|usage| key(usage, &format!("F{n}"), Glyph::Text, false))
            })
            .collect(),
        Page::Media => vec![
            action(Action::PrevTrack, Glyph::Previous),
            action(Action::PlayPause, Glyph::PlayPause),
            action(Action::NextTrack, Glyph::Next),
            action(Action::VolumeDown, Glyph::VolumeDown),
            action(Action::VolumeUp, Glyph::VolumeUp),
            action(Action::Mute, Glyph::Mute),
        ],
        Page::Shortcuts => [
            Action::Copy,
            Action::Paste,
            Action::Cut,
            Action::Undo,
            Action::Redo,
            Action::SelectAll,
            Action::Find,
            Action::SwitchApp,
            Action::NewTab,
            Action::CloseTab,
            Action::ShowDesktop,
        ]
        .into_iter()
        .map(|a| action(a, Glyph::Text))
        .collect(),
        Page::Custom => {
            let mut buttons: Vec<StripKey> = custom.iter().map(|p| describe(*p, os)).collect();
            if buttons.len() < MAX_CUSTOM {
                buttons.push(StripKey {
                    press: Press::Key(0),
                    label: i18n::translate("phone-custom-add", None),
                    glyph: Glyph::Add,
                    repeats: false,
                });
            }
            buttons
        }
    }
}

/// Every key and shortcut a custom button can be picked from: the
/// other pages together, and Space.
#[must_use]
pub fn choices() -> Vec<StripKey> {
    let mut all: Vec<StripKey> = [Page::Keys, Page::FKeys, Page::Media, Page::Shortcuts]
        .into_iter()
        .flat_map(|page| page_keys(page, &[], Os::Other))
        .collect();
    all.insert(2, key(keys::SPACE, "Space", Glyph::Text, false));
    all
}

/// The strip key for a stored press: a picked key keeps its label and
/// glyph; a shortcut is spelled out ("Cmd+Shift+Z", "Ctrl+]").
#[must_use]
pub fn describe(press: Press, os: Os) -> StripKey {
    if let Some(found) = choices().into_iter().find(|k| k.press == press) {
        return found;
    }
    let label = match press {
        Press::Chord(mods, key) => combo_label(mods, key, os),
        Press::Key(usage) => key_name(ChordKey::Hid(usage)),
        Press::Action(action) => action_label(action),
    };
    StripKey {
        press,
        label,
        glyph: Glyph::Text,
        repeats: false,
    }
}

/// A shortcut built from modifiers and a key. A key with no modifiers
/// stays a plain key.
#[must_use]
pub fn combo(mods: Mods, key: ChordKey) -> Press {
    match key {
        ChordKey::Hid(usage) if mods == Mods::NONE => Press::Key(usage),
        _ => Press::Chord(mods, key),
    }
}

/// A shortcut's modifiers and key, for editing it; an action has none.
#[must_use]
pub fn split(press: Press) -> (Mods, Option<ChordKey>) {
    match press {
        Press::Key(usage) => (Mods::NONE, Some(ChordKey::Hid(usage))),
        Press::Chord(mods, key) => (mods, Some(key)),
        Press::Action(_) => (Mods::NONE, None),
    }
}

/// The modifiers a shortcut can have, named and ordered as the
/// computer's OS writes shortcuts. Shift included: here it is part of
/// the shortcut, not a key typed on the phone.
#[must_use]
pub fn combo_modifiers(os: Os) -> Vec<ModifierKey> {
    let m = |mods: Mods, label: &str| ModifierKey {
        mods,
        label: label.to_string(),
        glyph: Glyph::Text,
    };
    match os {
        Os::MacOs | Os::Ios => vec![
            m(Mods::CTRL, "Ctrl"),
            m(Mods::ALT, "Option"),
            m(Mods::SHIFT, "Shift"),
            m(Mods::META, "Cmd"),
        ],
        Os::Windows => vec![
            m(Mods::META, "Win"),
            m(Mods::CTRL, "Ctrl"),
            m(Mods::ALT, "Alt"),
            m(Mods::SHIFT, "Shift"),
        ],
        Os::Linux | Os::Android | Os::Other => vec![
            m(Mods::META, "Super"),
            m(Mods::CTRL, "Ctrl"),
            m(Mods::ALT, "Alt"),
            m(Mods::SHIFT, "Shift"),
        ],
    }
}

/// "Ctrl+]", "Cmd+Shift+Z", "F5".
#[must_use]
pub fn combo_label(mods: Mods, key: ChordKey, os: Os) -> String {
    let mut parts: Vec<String> = combo_modifiers(os)
        .into_iter()
        .filter(|m| mods.contains(m.mods))
        .map(|m| m.label)
        .collect();
    parts.push(key_name(key));
    parts.join("+")
}

/// A key's name in a shortcut: a character in capitals, a named key
/// by its strip label ("Esc", "F5", "Left").
#[must_use]
pub fn key_name(key: ChordKey) -> String {
    match key {
        ChordKey::Char(c) => c.to_uppercase().collect(),
        ChordKey::Hid(usage) => choices()
            .into_iter()
            .find(|k| k.press == Press::Key(usage))
            .map_or_else(|| "?".to_string(), |k| k.label),
    }
}

// ── Modifiers ───────────────────────────────────────────────────────────

/// How a sticky modifier is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Level {
    /// Off.
    #[default]
    Off,
    /// For the next key or click.
    Once,
    /// Until tapped again.
    Locked,
}

/// One modifier key as the strip shows it for the computer's OS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifierKey {
    /// Which modifier.
    pub mods: Mods,
    /// Its name on that OS ("Ctrl", "Win", "Option"…).
    pub label: String,
    /// Its symbol on a Mac; `Text` elsewhere.
    pub glyph: Glyph,
}

/// The modifiers shown above the phone's keyboard, labelled and ordered
/// as the computer's OS does. No Shift: the phone's keyboard has one.
/// They go with the keyboard because they change the next key typed or
/// tapped on [`typing_keys`].
#[must_use]
pub fn modifier_keys(os: Os) -> Vec<ModifierKey> {
    let m = |mods: Mods, label: &str, glyph: Glyph| ModifierKey {
        mods,
        label: label.to_string(),
        glyph,
    };
    match os {
        Os::MacOs | Os::Ios => vec![
            m(Mods::META, "Command", Glyph::Command),
            m(Mods::ALT, "Option", Glyph::Option),
            // "Ctrl" in words: the ⌃ symbol reads as an arrow.
            m(Mods::CTRL, "Ctrl", Glyph::Text),
        ],
        Os::Windows => vec![
            m(Mods::CTRL, "Ctrl", Glyph::Text),
            m(Mods::META, "Win", Glyph::Text),
            m(Mods::ALT, "Alt", Glyph::Text),
        ],
        Os::Linux | Os::Android | Os::Other => vec![
            m(Mods::CTRL, "Ctrl", Glyph::Text),
            m(Mods::META, "Super", Glyph::Text),
            m(Mods::ALT, "Alt", Glyph::Text),
        ],
    }
}

/// The sticky modifiers: tap once for the next key, twice to lock, once
/// more to let go.
#[derive(Debug, Default)]
pub struct Modifiers {
    once: Mods,
    locked: Mods,
}

impl Modifiers {
    /// A modifier key was tapped; returns its new level.
    pub fn tap(&mut self, m: Mods) -> Level {
        if self.locked.contains(m) {
            self.locked = self.locked.without(m);
            Level::Off
        } else if self.once.contains(m) {
            self.once = self.once.without(m);
            self.locked = self.locked.with(m);
            Level::Locked
        } else {
            self.once = self.once.with(m);
            Level::Once
        }
    }

    /// A modifier's level.
    #[must_use]
    pub fn level(&self, m: Mods) -> Level {
        if self.locked.contains(m) {
            Level::Locked
        } else if self.once.contains(m) {
            Level::Once
        } else {
            Level::Off
        }
    }

    /// The modifiers in effect.
    #[must_use]
    pub fn active(&self) -> Mods {
        self.once.with(self.locked)
    }

    /// A key or click used them: the one-shot ones let go.
    pub fn used(&mut self) {
        self.once = Mods::NONE;
    }

    /// Let go of all of them.
    pub fn clear(&mut self) {
        self.once = Mods::NONE;
        self.locked = Mods::NONE;
    }
}

/// The HID usages of a set of modifiers, for holding them around a
/// click.
#[must_use]
pub fn modifier_usages(mods: Mods) -> Vec<u16> {
    [
        (Mods::CTRL, keys::LEFT_CTRL),
        (Mods::ALT, keys::LEFT_ALT),
        (Mods::SHIFT, keys::LEFT_SHIFT),
        (Mods::META, keys::LEFT_META),
    ]
    .into_iter()
    .filter(|(m, _)| mods.contains(*m))
    .map(|(_, usage)| usage)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_modifier_cycles_once_locked_off() {
        let mut m = Modifiers::default();
        assert_eq!(m.tap(Mods::META), Level::Once);
        assert_eq!(m.tap(Mods::META), Level::Locked);
        assert_eq!(m.tap(Mods::META), Level::Off);
        assert_eq!(m.active(), Mods::NONE);
    }

    #[test]
    fn a_one_shot_modifier_lets_go_after_use_and_a_locked_one_stays() {
        let mut m = Modifiers::default();
        m.tap(Mods::SHIFT);
        m.tap(Mods::CTRL);
        m.tap(Mods::CTRL);
        assert_eq!(m.active(), Mods::SHIFT.with(Mods::CTRL));
        m.used();
        assert_eq!(m.active(), Mods::CTRL);
    }

    #[test]
    fn the_strip_names_modifiers_as_the_computers_os_does() {
        let labels =
            |os| -> Vec<String> { modifier_keys(os).into_iter().map(|k| k.label).collect() };
        assert_eq!(labels(Os::MacOs), ["Command", "Option", "Ctrl"]);
        assert_eq!(labels(Os::Windows), ["Ctrl", "Win", "Alt"]);
        assert_eq!(labels(Os::Linux), ["Ctrl", "Super", "Alt"]);
    }

    #[test]
    fn a_stored_press_is_described_by_its_page() {
        let key = describe(Press::Key(keys::ESCAPE), Os::MacOs);
        assert_eq!(key.label, "Esc");
        let media = describe(Press::Action(Action::Mute), Os::MacOs);
        assert_eq!(media.glyph, Glyph::Mute);
    }

    #[test]
    fn a_built_shortcut_is_spelled_for_the_computers_os() {
        let redo = combo(Mods::META.with(Mods::SHIFT), ChordKey::Char('z'));
        let bracket = combo(Mods::CTRL, ChordKey::Char(']'));
        assert_eq!(
            [
                describe(redo, Os::MacOs).label,
                describe(bracket, Os::Windows).label
            ],
            ["Shift+Cmd+Z", "Ctrl+]"]
        );
    }

    #[test]
    fn a_named_key_without_modifiers_stays_a_plain_key() {
        assert_eq!(
            combo(Mods::NONE, ChordKey::Hid(keys::F1 + 4)),
            Press::Key(keys::F1 + 4)
        );
    }

    #[test]
    fn the_custom_page_ends_with_an_add_button_until_it_is_full() {
        let some = vec![Press::Key(keys::ESCAPE); 3];
        let full = vec![Press::Key(keys::ESCAPE); MAX_CUSTOM];
        assert_eq!(
            (
                page_keys(Page::Custom, &some, Os::MacOs).len(),
                page_keys(Page::Custom, &full, Os::MacOs).len()
            ),
            (4, MAX_CUSTOM)
        );
    }

    #[test]
    fn there_are_twelve_f_keys() {
        assert_eq!(page_keys(Page::FKeys, &[], Os::MacOs).len(), 12);
    }
}
