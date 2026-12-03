//! One `log` stream to two places: stderr (Xcode's console, and what
//! `ios/run.sh` streams) and `remotouch.log` in the app's Documents
//! folder, which the Files app shows, so a log can be sent without a
//! Mac.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use log::{LevelFilter, Log, Metadata, Record};

/// Past this the file starts over at launch.
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

/// winit's iOS backend warns on every turn of the run loop and for
/// each desktop-only call Slint makes; none of it is actionable, so
/// below `Error` it is dropped before it is formatted.
const NOISY: &str = "winit::platform_impl";

struct Tee {
    file: Option<Mutex<File>>,
}

impl Log for Tee {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() == log::Level::Error || !metadata.target().starts_with(NOISY)
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let line = format!(
            "{}.{:03} {:<5} {}: {}",
            now.as_secs(),
            now.subsec_millis(),
            record.level(),
            record.target(),
            record.args()
        );
        eprintln!("{line}");
        if let Some(file) = &self.file
            && let Ok(mut file) = file.lock()
        {
            // A full disk loses log lines, not the app.
            let _ = writeln!(file, "{line}");
        }
    }

    fn flush(&self) {
        if let Some(file) = &self.file
            && let Ok(mut file) = file.lock()
        {
            let _ = file.flush();
        }
    }
}

/// Install the tee. Call once per process.
pub fn init(log_dir: Option<&Path>) {
    let tee = Tee {
        file: log_dir.and_then(open).map(Mutex::new),
    };
    if log::set_boxed_logger(Box::new(tee)).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
}

fn open(dir: &Path) -> Option<File> {
    let path = dir.join("remotouch.log");
    let too_big = path.metadata().is_ok_and(|meta| meta.len() > MAX_LOG_BYTES);
    let opened = if too_big {
        File::create(&path)
    } else {
        OpenOptions::new().create(true).append(true).open(&path)
    };
    match opened {
        Ok(file) => Some(file),
        Err(e) => {
            eprintln!("remotouch: could not open {}: {e}", path.display());
            None
        }
    }
}
