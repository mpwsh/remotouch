//! One `log` stream to two places: logcat (`adb logcat -s remotouch`
//! is the live view) and `remotouch.log` in the app's private folder.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use log::{LevelFilter, Log, Metadata, Record};

/// Past this the file starts over at launch.
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

struct Tee {
    logcat: android_logger::AndroidLogger,
    file: Option<Mutex<File>>,
}

impl Log for Tee {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.logcat.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        self.logcat.log(record);
        if let Some(file) = &self.file
            && let Ok(mut file) = file.lock()
        {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            // A full disk loses log lines, not the app.
            let _ = writeln!(
                file,
                "{}.{:03} {:<5} {}: {}",
                now.as_secs(),
                now.subsec_millis(),
                record.level(),
                record.target(),
                record.args()
            );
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

/// Install the tee. A second call (a second Activity in the same
/// process) is refused by `log` and ignored here.
pub fn init(dir: Option<&Path>) {
    let logcat = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_max_level(LevelFilter::Trace)
            .with_tag("remotouch"),
    );
    let tee = Tee {
        logcat,
        file: dir.and_then(open).map(Mutex::new),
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
    opened.ok()
}
