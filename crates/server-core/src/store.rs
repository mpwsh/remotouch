//! The paired phones (SPEC.md §5.7), kept in `devices.json`.
//!
//! A phone is known by its device key. The file is rewritten whole on
//! every change, through a temporary file and a rename, so a crash
//! never leaves half a file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use protocol::{DeviceInfo, Os};
use serde::{Deserialize, Serialize};

/// A phone's stable id: its device key, URL-safe base64.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeviceId(pub String);

impl DeviceId {
    /// The id of the phone holding `key`.
    #[must_use]
    pub fn of_key(key: &[u8; 32]) -> Self {
        Self(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(key))
    }
}

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One paired phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDevice {
    /// Its id (the device key).
    pub id: DeviceId,
    /// Its name, model, OS and version, as it last said.
    pub name: String,
    /// The hardware model.
    pub model: String,
    /// Its OS.
    pub os: Os,
    /// Its OS version.
    pub os_version: String,
    /// When it paired, in seconds since the Unix epoch.
    pub paired_at: u64,
    /// When it was last connected, in seconds since the Unix epoch.
    pub last_seen: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    devices: Vec<PairedDevice>,
}

/// The paired phones and where they are kept.
#[derive(Debug)]
pub struct DeviceStore {
    path: Option<PathBuf>,
    devices: Vec<PairedDevice>,
}

/// Seconds since the Unix epoch, now.
#[must_use]
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl DeviceStore {
    /// A store that lives in memory only, for tests.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            path: None,
            devices: Vec::new(),
        }
    }

    /// Load `devices.json` from `dir`; a missing file is an empty store.
    ///
    /// # Errors
    /// The file exists but cannot be read or parsed. It is never
    /// overwritten silently: every paired phone is in it.
    pub fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("devices.json");
        let devices = match fs::read(&path) {
            Ok(bytes) => {
                serde_json::from_slice::<File>(&bytes)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
                    .devices
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(Self {
            path: Some(path),
            devices,
        })
    }

    /// Every paired phone, in pairing order.
    #[must_use]
    pub fn devices(&self) -> &[PairedDevice] {
        &self.devices
    }

    /// The phone with this id.
    #[must_use]
    pub fn get(&self, id: &DeviceId) -> Option<&PairedDevice> {
        self.devices.iter().find(|d| &d.id == id)
    }

    /// Add a phone, or update it if it paired before.
    pub fn pair(&mut self, id: DeviceId, info: &DeviceInfo) {
        let now = unix_now();
        if let Some(existing) = self.devices.iter_mut().find(|d| d.id == id) {
            apply_info(existing, info);
            existing.last_seen = now;
        } else {
            let mut device = PairedDevice {
                id,
                name: String::new(),
                model: String::new(),
                os: info.os,
                os_version: String::new(),
                paired_at: now,
                last_seen: now,
            };
            apply_info(&mut device, info);
            self.devices.push(device);
        }
        self.save();
    }

    /// A paired phone connected and said who it is now.
    pub fn seen(&mut self, id: &DeviceId, info: Option<&DeviceInfo>) {
        if let Some(device) = self.devices.iter_mut().find(|d| &d.id == id) {
            if let Some(info) = info {
                apply_info(device, info);
            }
            device.last_seen = unix_now();
            self.save();
        }
    }

    /// The phone renamed itself.
    pub fn rename(&mut self, id: &DeviceId, name: &str) {
        let name = protocol::clamp_name(name);
        if name.is_empty() {
            return;
        }
        if let Some(device) = self.devices.iter_mut().find(|d| &d.id == id) {
            device.name = name;
            self.save();
        }
    }

    /// Forget a phone. `true` if it was paired.
    pub fn forget(&mut self, id: &DeviceId) -> bool {
        let before = self.devices.len();
        self.devices.retain(|d| &d.id != id);
        let removed = self.devices.len() != before;
        if removed {
            self.save();
        }
        removed
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let file = File {
            devices: self.devices.clone(),
        };
        let result = serde_json::to_vec_pretty(&file)
            .map_err(io::Error::other)
            .and_then(|bytes| {
                let tmp = path.with_extension("json.tmp");
                fs::write(&tmp, bytes)?;
                fs::rename(&tmp, path)
            });
        if let Err(e) = result {
            log::error!("could not save {}: {e}", path.display());
        }
    }
}

fn apply_info(device: &mut PairedDevice, info: &DeviceInfo) {
    let name = protocol::clamp_name(&info.name);
    if !name.is_empty() {
        device.name = name;
    }
    device.model = protocol::clamp_name(&info.model);
    device.os = info.os;
    device.os_version = protocol::clamp_name(&info.os_version);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str) -> DeviceInfo {
        DeviceInfo {
            name: name.into(),
            model: "Pixel 8".into(),
            os: Os::Android,
            os_version: "15".into(),
            app_version: "0.1.0".into(),
        }
    }

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("remotouch-store-{}", rand::random::<u64>()))
    }

    #[test]
    fn paired_phones_survive_a_reload() {
        let dir = scratch();
        fs::create_dir_all(&dir).expect("dir");
        let mut store = DeviceStore::load(&dir).expect("empty");
        store.pair(DeviceId::of_key(&[1; 32]), &info("Ana's Pixel"));
        let again = DeviceStore::load(&dir).expect("reload");
        assert_eq!(again.devices().len(), 1);
        assert_eq!(again.devices()[0].name, "Ana's Pixel");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pairing_again_updates_instead_of_adding() {
        let mut store = DeviceStore::in_memory();
        let id = DeviceId::of_key(&[2; 32]);
        store.pair(id.clone(), &info("old"));
        store.pair(id, &info("new"));
        assert_eq!(store.devices().len(), 1);
        assert_eq!(store.devices()[0].name, "new");
    }

    #[test]
    fn a_blank_name_keeps_the_one_known() {
        let mut store = DeviceStore::in_memory();
        let id = DeviceId::of_key(&[3; 32]);
        store.pair(id.clone(), &info("Ana's Pixel"));
        store.seen(&id, Some(&info("  ")));
        store.rename(&id, "");
        assert_eq!(store.devices()[0].name, "Ana's Pixel");
    }

    #[test]
    fn forgetting_removes_the_phone() {
        let mut store = DeviceStore::in_memory();
        let id = DeviceId::of_key(&[4; 32]);
        store.pair(id.clone(), &info("x"));
        assert!(store.forget(&id));
        assert!(!store.forget(&id));
        assert!(store.get(&id).is_none());
    }

    #[test]
    fn a_corrupt_file_is_an_error_not_an_empty_store() {
        let dir = scratch();
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("devices.json"), "{").expect("write");
        assert!(DeviceStore::load(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
