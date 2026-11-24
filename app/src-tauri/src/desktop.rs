//! Desktop hints the shell needs before `pp-desktop` exists: the title bar button layout, the
//! system accent colour and the light/dark preference.
//!
//! `DesktopHintsProvider` is the hook. `pp-desktop` will implement it over the XDG settings portal
//! (live updates, KDE support). Until then `GsettingsHints` reads GNOME's settings once at start-up
//! and falls back to GNOME's defaults anywhere `gsettings` is missing.

use std::process::Command;

/// GNOME's default: no buttons on the left, close on the right.
pub const DEFAULT_BUTTON_LAYOUT: &str = "appmenu:close";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopHints {
    /// The desktop's `button-layout` string, for example `appmenu:minimize,maximize,close`.
    pub button_layout: String,
    /// System accent colour as `0xAARRGGBB`, when the desktop has one.
    pub accent: Option<u32>,
    /// `Some(true)` when the desktop asks for dark. `None` when it has no opinion.
    pub prefers_dark: Option<bool>,
}

impl Default for DesktopHints {
    fn default() -> Self {
        Self {
            button_layout: DEFAULT_BUTTON_LAYOUT.into(),
            accent: None,
            prefers_dark: None,
        }
    }
}

/// Where the shell gets its desktop hints. `pp-desktop` supplies the real one later.
pub trait DesktopHintsProvider: Send + Sync {
    fn hints(&self) -> DesktopHints;
}

/// Interim provider: one `gsettings` read per key. `PATINA_BUTTON_LAYOUT` overrides the layout
/// (used to prove left-hand and close-only layouts).
pub struct GsettingsHints;

impl DesktopHintsProvider for GsettingsHints {
    fn hints(&self) -> DesktopHints {
        let button_layout = std::env::var("PATINA_BUTTON_LAYOUT")
            .ok()
            .or_else(|| gsettings("org.gnome.desktop.wm.preferences", "button-layout"))
            .filter(|layout| layout.contains(':'))
            .unwrap_or_else(|| DEFAULT_BUTTON_LAYOUT.into());
        DesktopHints {
            button_layout,
            accent: gsettings("org.gnome.desktop.interface", "accent-color")
                .and_then(|name| gnome_accent(&name)),
            prefers_dark: gsettings("org.gnome.desktop.interface", "color-scheme")
                .map(|scheme| scheme == "prefer-dark"),
        }
    }
}

fn gsettings(schema: &str, key: &str) -> Option<String> {
    let out = Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let value = text.trim().trim_matches('\'');
    (!value.is_empty()).then(|| value.to_owned())
}

/// GNOME's named accent colours (libadwaita's values).
fn gnome_accent(name: &str) -> Option<u32> {
    Some(match name {
        "blue" => 0xff35_84e4,
        "teal" => 0xff21_90a4,
        "green" => 0xff3a_944a,
        "yellow" => 0xffc8_8800,
        "orange" => 0xffed_5b00,
        "red" => 0xffe6_2d42,
        "pink" => 0xffd5_6199,
        "purple" => 0xff91_41ac,
        "slate" => 0xff6f_8396,
        _ => return None,
    })
}

/// The title bar asks for this once at start-up.
#[tauri::command(async)]
pub fn window_button_layout(state: tauri::State<'_, crate::theme::ThemeState>) -> String {
    state.button_layout()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_gnome_close_only() {
        assert_eq!(DesktopHints::default().button_layout, "appmenu:close");
    }

    #[test]
    fn accent_names_map_to_opaque_colours() {
        assert_eq!(gnome_accent("blue"), Some(0xff35_84e4));
        assert_eq!(gnome_accent("mauve"), None);
    }
}
