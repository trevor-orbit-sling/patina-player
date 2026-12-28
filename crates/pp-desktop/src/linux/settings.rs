use crate::{ColorScheme, DesktopSettings, Result};
use std::{path::PathBuf, sync::mpsc, thread};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedValue, Value},
};

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const IFACE: &str = "org.freedesktop.portal.Settings";
fn read<'a>(proxy: &Proxy<'a>, namespace: &str, key: &str) -> Option<OwnedValue> {
    // Read returns a variant containing a variant; ReadOne returns the value directly.
    proxy.call("ReadOne", &(namespace, key)).ok().or_else(|| {
        let nested: OwnedValue = proxy.call("Read", &(namespace, key)).ok()?;
        match &*nested {
            Value::Value(inner) => OwnedValue::try_from(inner.as_ref()).ok(),
            _ => Some(nested),
        }
    })
}
fn kde_layout() -> Option<String> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    let config = std::fs::read_to_string(dir.join("kwinrc")).ok()?;
    let mut section = false;
    let mut left = None;
    let mut right = None;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line == "[org.kde.kdecoration2]";
        } else if section {
            if let Some(v) = line.strip_prefix("ButtonsOnLeft=") {
                left = Some(v);
            }
            if let Some(v) = line.strip_prefix("ButtonsOnRight=") {
                right = Some(v);
            }
        }
    }
    fn convert(s: &str) -> String {
        s.chars()
            .filter_map(|c| match c {
                'M' => Some("menu"),
                'I' => Some("minimize"),
                'A' => Some("maximize"),
                'X' => Some("close"),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(",")
    }
    if left.is_none() && right.is_none() {
        None
    } else {
        Some(format!(
            "{}:{}",
            convert(left.unwrap_or("")),
            convert(right.unwrap_or(""))
        ))
    }
}
fn snapshot(proxy: &Proxy<'_>) -> DesktopSettings {
    let button_layout = read(proxy, "org.gnome.desktop.wm.preferences", "button-layout")
        .and_then(|v| String::try_from(v).ok())
        .or_else(kde_layout);
    let accent_color = read(proxy, "org.freedesktop.appearance", "accent-color")
        .and_then(|v| <(f64, f64, f64)>::try_from(v).ok());
    let color_scheme = match read(proxy, "org.freedesktop.appearance", "color-scheme")
        .and_then(|v| u32::try_from(v).ok())
    {
        Some(1) => ColorScheme::PreferDark,
        Some(2) => ColorScheme::PreferLight,
        _ => ColorScheme::NoPreference,
    };
    DesktopSettings {
        button_layout,
        accent_color,
        color_scheme,
    }
}
/// Read available portal settings. Unsupported values are represented as None/no preference.
pub fn desktop_settings() -> Result<DesktopSettings> {
    let conn = Connection::session()?;
    let proxy = Proxy::new(&conn, DEST, PATH, IFACE)?;
    Ok(snapshot(&proxy))
}
/// Subscribe before returning so changes after this call cannot be missed. Dropping the receiver stops the watcher at the next change.
pub fn watch_desktop_settings() -> Result<mpsc::Receiver<DesktopSettings>> {
    let conn = Connection::session()?;
    let proxy = Proxy::new(&conn, DEST, PATH, IFACE)?;
    let mut signals = proxy.receive_signal("SettingChanged")?;
    let (tx, rx) = mpsc::channel();
    // The iterator owns its proxy/connection internally.
    thread::spawn(move || {
        for _ in &mut signals {
            if let Ok(settings) = desktop_settings()
                && tx.send(settings).is_err()
            {
                break;
            }
        }
    });
    Ok(rx)
}

/// Whether the session belongs to a compositor that owns window management.
pub fn is_tiling_session() -> bool {
    is_tiling_environment(
        std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
        std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some(),
        std::env::var_os("SWAYSOCK").is_some(),
    )
}

fn is_tiling_environment(desktop: Option<&str>, hyprland: bool, sway: bool) -> bool {
    hyprland
        || sway
        || desktop.unwrap_or("").split(':').any(|name| {
            ["hyprland", "sway", "niri", "river"]
                .iter()
                .any(|tiler| name.eq_ignore_ascii_case(tiler))
        })
}

/// Shown until the desktop reports its own layout.
pub fn default_button_layout() -> &'static str {
    "appmenu:close"
}

/// Whether the desktop asks applications to avoid motion. None when it does not say.
pub fn reduced_motion() -> Option<bool> {
    // GNOME exposes this preference through GSettings.
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    match output.stdout.trim_ascii() {
        b"true" => Some(false),
        b"false" => Some(true),
        _ => None,
    }
}

/// Open a folder or web address in the program the desktop chooses for it.
pub fn open(target: impl AsRef<std::ffi::OsStr>) -> Result<()> {
    std::process::Command::new("xdg-open").arg(target).spawn()?;
    Ok(())
}

/// Report a failure that happened before a window could show it.
pub fn show_error(title: &str, message: &str) {
    eprintln!("{title}: {message}");
}

#[cfg(test)]
mod tiling_tests {
    use super::*;
    #[test]
    fn detects_tiling_desktops_and_signatures() {
        for desktop in ["Hyprland", "sway", "niri", "river", "GNOME:Hyprland"] {
            assert!(is_tiling_environment(Some(desktop), false, false));
        }
        assert!(is_tiling_environment(None, true, false));
        assert!(is_tiling_environment(None, false, true));
        assert!(!is_tiling_environment(Some("GNOME"), false, false));
    }
}
