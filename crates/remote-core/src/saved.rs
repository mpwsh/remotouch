//! What the phone keeps (SPEC.md §5.7): the computers it paired with,
//! and its settings. JSON in the app's private storage, rewritten whole
//! through a temporary file.

use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use base64::Engine;
use protocol::pairing::PairingLink;
use protocol::Os;
use serde::{Deserialize, Serialize};

use crate::strip::Press;

/// A computer this phone paired with, known by its key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Computer {
    /// Its key's fingerprint, URL-safe base64: the id.
    pub fingerprint: String,
    /// Its name.
    pub name: String,
    /// Where it was last reachable.
    pub addresses: Vec<IpAddr>,
    /// Its port.
    pub port: u16,
    /// Its OS, as it said in its last `Welcome`.
    pub os: Option<Os>,
    /// Last connected, seconds since the Unix epoch.
    pub last_used: Option<u64>,
    /// The custom buttons for this computer, in order.
    #[serde(default, deserialize_with = "custom_buttons")]
    pub custom: Vec<Press>,
}

/// The custom buttons as written; 0.1.0 wrote empty slots as `null`.
fn custom_buttons<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Press>, D::Error> {
    let slots: Vec<Option<Press>> = Vec::deserialize(d)?;
    Ok(slots.into_iter().flatten().collect())
}

impl Computer {
    /// The computer a pairing link describes.
    #[must_use]
    pub fn from_link(link: &PairingLink) -> Self {
        Self {
            fingerprint: b64(&link.fingerprint),
            name: link.name.clone(),
            addresses: link.addresses.clone(),
            port: link.port,
            os: None,
            last_used: None,
            custom: Vec::new(),
        }
    }

    /// The key to pin.
    #[must_use]
    pub fn fingerprint_bytes(&self) -> Option<[u8; 32]> {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(&self.fingerprint)
            .ok()?
            .try_into()
            .ok()
    }
}

/// The phone's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches on the settings page, saved by name"
)]
pub struct Settings {
    /// The name computers show for this phone; empty: the platform's.
    pub phone_name: String,
    /// Pointer speed, 0.5–2.
    pub pointer_speed: f32,
    /// Scroll content with the finger.
    pub natural_scroll: bool,
    /// Haptic feedback.
    pub vibration: bool,
    /// The click buttons under the pad. Hidden, a tap clicks and two
    /// fingers right-click.
    pub show_clicks: bool,
    /// The scroll strip beside the pad. Hidden, two fingers scroll.
    pub show_scroll_strip: bool,
    /// The keys strip: its pages and keys. Hidden, only the keyboard
    /// button stays.
    pub show_keys: bool,
    /// The accent colour the interface is drawn in (`accent`).
    pub accent: crate::accent::Rgb,
    /// Where the floating keyboard button rests: fractions of the pad's
    /// area, across and down.
    pub keyboard_bubble: (f32, f32),
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            phone_name: String::new(),
            pointer_speed: 1.0,
            natural_scroll: true,
            vibration: true,
            show_clicks: true,
            show_scroll_strip: true,
            show_keys: true,
            accent: crate::accent::PRESETS[0],
            keyboard_bubble: (1.0, 0.5),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    computers: Vec<Computer>,
    #[serde(default)]
    settings: Settings,
}

/// The phone's saved state.
#[derive(Debug)]
pub struct Saved {
    path: Option<PathBuf>,
    /// Paired computers, most recently used first.
    pub computers: Vec<Computer>,
    /// Settings.
    pub settings: Settings,
}

impl Saved {
    /// Nothing saved, kept in memory (tests).
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            path: None,
            computers: Vec::new(),
            settings: Settings::default(),
        }
    }

    /// Load from `dir`; a missing or unreadable file is a fresh start
    /// (logged): nothing in it is irreplaceable, a computer pairs again.
    #[must_use]
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("remotouch.json");
        let file: File = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("{}: {e}; starting fresh", path.display());
                File::default()
            }),
            Err(_) => File::default(),
        };
        Self {
            path: Some(path),
            computers: file.computers,
            settings: file.settings,
        }
    }

    /// Write everything.
    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let file = File {
            computers: self.computers.clone(),
            settings: self.settings.clone(),
        };
        let result = serde_json::to_vec_pretty(&file)
            .map_err(io::Error::other)
            .and_then(|bytes| {
                if let Some(dir) = path.parent() {
                    fs::create_dir_all(dir)?;
                }
                let tmp = path.with_extension("json.tmp");
                fs::write(&tmp, bytes)?;
                fs::rename(&tmp, path)
            });
        if let Err(e) = result {
            log::error!("could not save {}: {e}", path.display());
        }
    }

    /// Add the computer a link describes, or update its name and
    /// addresses if it is known (same key).
    pub fn remember(&mut self, link: &PairingLink) -> String {
        let fresh = Computer::from_link(link);
        let id = fresh.fingerprint.clone();
        if let Some(known) = self.computers.iter_mut().find(|c| c.fingerprint == id) {
            known.name = fresh.name;
            known.addresses = fresh.addresses;
            known.port = fresh.port;
        } else {
            self.computers.push(fresh);
        }
        self.save();
        id
    }

    /// The computer with this id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Computer> {
        self.computers.iter().find(|c| c.fingerprint == id)
    }

    /// The computer with this id, to change.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Computer> {
        self.computers.iter_mut().find(|c| c.fingerprint == id)
    }

    /// Mark a computer used now, with the OS it reported; most recent
    /// first.
    pub fn used(&mut self, id: &str, os: Os, now: u64) {
        if let Some(i) = self.computers.iter().position(|c| c.fingerprint == id) {
            let mut computer = self.computers.remove(i);
            computer.os = Some(os);
            computer.last_used = Some(now);
            self.computers.insert(0, computer);
            self.save();
        }
    }

    /// Forget a computer.
    pub fn remove(&mut self, id: &str) {
        self.computers.retain(|c| c.fingerprint != id);
        self.save();
    }
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(name: &str, fp: u8) -> PairingLink {
        PairingLink {
            name: name.into(),
            addresses: vec!["192.168.1.20".parse().unwrap()],
            port: 47600,
            fingerprint: [fp; 32],
            offer: [0; 8],
            secret: [0; 16],
        }
    }

    #[test]
    fn scanning_a_known_computer_updates_it() {
        let mut saved = Saved::in_memory();
        let id = saved.remember(&link("old name", 1));
        saved.remember(&link("new name", 1));
        assert_eq!(saved.computers.len(), 1);
        assert_eq!(saved.get(&id).map(|c| c.name.as_str()), Some("new name"));
    }

    #[test]
    fn the_last_used_computer_comes_first() {
        let mut saved = Saved::in_memory();
        saved.remember(&link("a", 1));
        let b = saved.remember(&link("b", 2));
        saved.used(&b, Os::MacOs, 10);
        assert_eq!(saved.computers[0].name, "b");
        assert_eq!(saved.computers[0].os, Some(Os::MacOs));
    }

    #[test]
    fn a_saved_fingerprint_reads_back() {
        let mut saved = Saved::in_memory();
        let id = saved.remember(&link("a", 7));
        assert_eq!(
            saved.get(&id).and_then(Computer::fingerprint_bytes),
            Some([7; 32])
        );
    }

    #[test]
    fn settings_survive_a_reload() {
        let dir = std::env::temp_dir().join(format!("remotouch-saved-{}", rand::random::<u64>()));
        let mut saved = Saved::load(&dir);
        saved.settings.pointer_speed = 1.5;
        saved.remember(&link("a", 3));
        let again = Saved::load(&dir);
        assert!((again.settings.pointer_speed - 1.5).abs() < f32::EPSILON);
        assert_eq!(again.computers.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_buttons_saved_by_0_1_0_lose_their_empty_slots() {
        let json = r#"{"fingerprint":"x","name":"Mac","addresses":[],"port":47600,
            "os":null,"last_used":null,"custom":[null,{"Key":41}]}"#;
        let computer: Computer = serde_json::from_str(json).expect("0.1.0's file reads");
        assert_eq!(computer.custom, [Press::Key(41)]);
    }

    #[test]
    fn settings_saved_before_the_show_switches_show_everything() {
        let json =
            r#"{"phone_name":"","pointer_speed":1.2,"natural_scroll":false,"vibration":true}"#;
        let settings: Settings = serde_json::from_str(json).expect("older settings read");
        assert!(
            settings.show_clicks && settings.show_scroll_strip && settings.show_keys,
            "{settings:?}"
        );
    }
}
