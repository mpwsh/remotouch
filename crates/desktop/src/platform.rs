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
    #[cfg(target_os = "windows")]
    if let Some(version) = windows_version() {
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

/// "11" or "10", from `ver`'s build number: Windows 11 still says
/// 10.0, from build 22000 on.
#[cfg(target_os = "windows")]
fn windows_version() -> Option<String> {
    use std::os::windows::process::CommandExt;

    /// No console window flashes up for it.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("cmd")
        .args(["/c", "ver"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    // "Microsoft Windows [Version 10.0.26100.2605]"
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text
        .split("Version ")
        .nth(1)?
        .trim_end_matches([']', '\r', '\n', ' ']);
    let build: u32 = version.split('.').nth(2)?.parse().ok()?;
    Some(if build >= 22_000 { "11" } else { "10" }.to_string())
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

/// The window draws its own slim title bar (SPEC.md D48). Windows and
/// Linux: no OS frame at all, so the bar holds minimise, maximise and
/// close. macOS keeps its traffic lights over the bar.
pub const OWN_FRAME: bool = !cfg!(target_os = "macos");

/// How the window is made, before it opens: on macOS the title bar goes
/// transparent and the content runs under it; on Windows a frameless
/// window keeps its shadow.
pub fn window_attributes(
    attributes: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    #[cfg(target_os = "macos")]
    {
        use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
        attributes
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
    }
    #[cfg(target_os = "windows")]
    {
        use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
        attributes.with_undecorated_shadow(true)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        attributes
    }
}
