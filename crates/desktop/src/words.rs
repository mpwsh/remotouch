//! Words the window builds from values: times, OS names.

use std::time::Duration;

use protocol::Os;

/// A countdown as minutes and seconds: "1:42".
pub fn countdown(left: Duration) -> String {
    let secs = left.as_secs();
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// "iPhone 15 Pro · iOS 18.1", leaving out what is unknown.
pub fn device_detail(model: &str, os: Os, version: &str) -> String {
    let system = [os.name(), version]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    [model, system.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_countdown_pads_its_seconds() {
        assert_eq!(countdown(Duration::from_secs(102)), "1:42");
        assert_eq!(countdown(Duration::from_secs(5)), "0:05");
    }

    #[test]
    fn a_device_line_leaves_out_what_is_unknown() {
        assert_eq!(
            device_detail("iPhone 15 Pro", Os::Ios, "18.1"),
            "iPhone 15 Pro · iOS 18.1"
        );
        assert_eq!(device_detail("", Os::Android, "15"), "Android 15");
        assert_eq!(device_detail("Pixel 8", Os::Other, ""), "Pixel 8");
    }
}
