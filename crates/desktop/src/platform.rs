//! What the app asks of the computer it runs on: where to keep its
//! files, what the computer is called, which OS version it runs.

use std::path::PathBuf;
use std::process::Command;

use protocol::DeviceInfo;

/// Where the identity key, the paired phones and the settings live:
/// `~/Library/Application Support/remotouch` on a Mac, the platform's
/// equivalent elsewhere.
pub fn data_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("remotouch")
}

/// The computer as phones will see it.
pub fn computer_info() -> DeviceInfo {
    DeviceInfo {
        name: protocol::clamp_name(&computer_name()),
        model: String::new(),
        os: inject::current_os(),
        os_version: os_version(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// The name the user gave the computer (`Mara's MacBook Pro`), or its
/// host name.
fn computer_name() -> String {
    #[cfg(target_os = "macos")]
    if let Some(name) = run("scutil", &["--get", "ComputerName"]) {
        return name;
    }
    #[cfg(target_os = "windows")]
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        return name;
    }
    if let Some(name) = run("hostname", &[]) {
        return name.trim_end_matches(".local").to_string();
    }
    "remotouch".to_string()
}

fn os_version() -> String {
    #[cfg(target_os = "macos")]
    if let Some(version) = run("sw_vers", &["-productVersion"]) {
        return version;
    }
    #[cfg(target_os = "linux")]
    if let Ok(release) = std::fs::read_to_string("/etc/os-release") {
        for line in release.lines() {
            if let Some(version) = line.strip_prefix("VERSION_ID=") {
                return version.trim_matches('"').to_string();
            }
        }
    }
    String::new()
}

/// A command's first line of output, if it ran and printed one.
fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_string())
}
