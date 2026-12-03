//! `settings.json` in the data folder. No settings page in this version:
//! the file is read at start, and written with the defaults the first
//! time so it is there to edit.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// What the computer's app reads at start.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The UDP port phones connect to.
    pub port: u16,
    /// Phones connected at once.
    pub max_phones: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: protocol::DEFAULT_PORT,
            max_phones: 8,
        }
    }
}

impl Settings {
    /// The settings in `dir`, or the defaults (written there) when there
    /// are none. A file that does not parse is logged and left alone.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        if let Ok(bytes) = fs::read(&path) {
            serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("{}: {e}; using the defaults", path.display());
                Self::default()
            })
        } else {
            let defaults = Self::default();
            if let Ok(json) = serde_json::to_vec_pretty(&defaults) {
                let _ = fs::create_dir_all(dir);
                let _ = fs::write(&path, json);
            }
            defaults
        }
    }
}
