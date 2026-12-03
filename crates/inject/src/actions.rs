//! Shortcuts per OS (SPEC.md §6.4): an [`Action`] becomes the chord the
//! computer's OS uses for it, or a media key.

use protocol::keys;
use protocol::{Action, ChordKey, Mods, Os};

use crate::MediaKey;

/// What an action presses on a given OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// A chord.
    Chord(Mods, ChordKey),
    /// A media key.
    Media(MediaKey),
}

/// The press for `action` on `os`.
#[must_use]
pub fn press_for(os: Os, action: Action) -> Press {
    let mac = os == Os::MacOs;
    // ⌘ on a Mac, Ctrl elsewhere: the "command" modifier of shortcuts.
    let cmd = if mac { Mods::META } else { Mods::CTRL };
    let chord = |mods: Mods, c: char| Press::Chord(mods, ChordKey::Char(c));
    match action {
        Action::Copy => chord(cmd, 'c'),
        Action::Cut => chord(cmd, 'x'),
        Action::Paste => chord(cmd, 'v'),
        Action::Undo => chord(cmd, 'z'),
        Action::Redo => match os {
            Os::Windows => chord(Mods::CTRL, 'y'),
            _ => chord(cmd.with(Mods::SHIFT), 'z'),
        },
        Action::SelectAll => chord(cmd, 'a'),
        Action::Find => chord(cmd, 'f'),
        Action::SwitchApp => {
            let held = if mac { Mods::META } else { Mods::ALT };
            Press::Chord(held, ChordKey::Hid(keys::TAB))
        }
        Action::NewTab => chord(cmd, 't'),
        Action::CloseTab => chord(cmd, 'w'),
        Action::ShowDesktop => {
            if mac {
                // F11 is Show Desktop in macOS's default shortcuts.
                Press::Chord(Mods::NONE, ChordKey::Hid(keys::F1 + 10))
            } else {
                chord(Mods::META, 'd')
            }
        }
        Action::PlayPause => Press::Media(MediaKey::PlayPause),
        Action::NextTrack => Press::Media(MediaKey::Next),
        Action::PrevTrack => Press::Media(MediaKey::Previous),
        Action::VolumeUp => Press::Media(MediaKey::VolumeUp),
        Action::VolumeDown => Press::Media(MediaKey::VolumeDown),
        Action::Mute => Press::Media(MediaKey::Mute),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_command_c_on_a_mac_and_control_c_elsewhere() {
        assert_eq!(
            press_for(Os::MacOs, Action::Copy),
            Press::Chord(Mods::META, ChordKey::Char('c'))
        );
        for os in [Os::Windows, Os::Linux] {
            assert_eq!(
                press_for(os, Action::Copy),
                Press::Chord(Mods::CTRL, ChordKey::Char('c'))
            );
        }
    }

    #[test]
    fn redo_follows_each_platforms_convention() {
        assert_eq!(
            press_for(Os::MacOs, Action::Redo),
            Press::Chord(Mods::META.with(Mods::SHIFT), ChordKey::Char('z'))
        );
        assert_eq!(
            press_for(Os::Windows, Action::Redo),
            Press::Chord(Mods::CTRL, ChordKey::Char('y'))
        );
        assert_eq!(
            press_for(Os::Linux, Action::Redo),
            Press::Chord(Mods::CTRL.with(Mods::SHIFT), ChordKey::Char('z'))
        );
    }

    #[test]
    fn switching_apps_holds_command_on_a_mac_and_alt_elsewhere() {
        assert_eq!(
            press_for(Os::MacOs, Action::SwitchApp),
            Press::Chord(Mods::META, ChordKey::Hid(keys::TAB))
        );
        assert_eq!(
            press_for(Os::Windows, Action::SwitchApp),
            Press::Chord(Mods::ALT, ChordKey::Hid(keys::TAB))
        );
    }

    #[test]
    fn media_actions_are_media_keys_everywhere() {
        for os in [Os::MacOs, Os::Windows, Os::Linux] {
            assert_eq!(
                press_for(os, Action::PlayPause),
                Press::Media(MediaKey::PlayPause)
            );
        }
    }
}
