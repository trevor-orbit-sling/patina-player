//! Omarchy stores the active palette in current/theme/colors.toml. Newer releases keep `current`
//! under ~/.local/state/omarchy, older ones under ~/.config/omarchy; themes without colors.toml
//! fall back to their alacritty.toml.
use notify::{RecursiveMode, Watcher};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OmarchyMode {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OmarchyPalette {
    pub mode: Option<OmarchyMode>,
    pub accent: Option<u32>,
    pub selection: Option<u32>,
    pub muted: Option<u32>,
    pub background: Option<u32>,
    pub dark_background: Option<u32>,
    pub darker_background: Option<u32>,
    pub lighter_background: Option<u32>,
    pub foreground: Option<u32>,
    pub dark_foreground: Option<u32>,
    pub light_foreground: Option<u32>,
    pub bright_foreground: Option<u32>,
    pub hyprland_active_border: Option<u32>,
    pub red: Option<u32>,
    pub yellow: Option<u32>,
    pub orange: Option<u32>,
    pub green: Option<u32>,
    pub cyan: Option<u32>,
    pub blue: Option<u32>,
    pub magenta: Option<u32>,
    pub brown: Option<u32>,
    pub bright_red: Option<u32>,
    pub bright_yellow: Option<u32>,
    pub bright_orange: Option<u32>,
    pub bright_green: Option<u32>,
    pub bright_cyan: Option<u32>,
    pub bright_blue: Option<u32>,
    pub bright_magenta: Option<u32>,
    pub bright_brown: Option<u32>,
}

fn colour(value: &str) -> Option<u32> {
    let value = value.trim().trim_matches('"').trim_matches('\'');
    let hex = value
        .strip_prefix('#')
        .or_else(|| value.strip_prefix("0x"))
        .or_else(|| value.strip_prefix("0X"))?;
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
        .map(|rgb| 0xff00_0000 | rgb)
}

/// Read the current palette. Invalid or incomplete files are ignored.
pub fn read_omarchy_palette(current: &Path) -> Option<OmarchyPalette> {
    read_colors_toml(current).or_else(|| read_alacritty(current))
}

fn read_colors_toml(current: &Path) -> Option<OmarchyPalette> {
    let text = std::fs::read_to_string(current.join("theme/colors.toml")).ok()?;
    let doc: toml::Table = toml::from_str(&text).ok()?;
    let get = |key: &str| doc.get(key).and_then(toml::Value::as_str).and_then(colour);
    let mode = doc.get("mode").and_then(toml::Value::as_str).and_then(|s| {
        if s.eq_ignore_ascii_case("light") {
            Some(OmarchyMode::Light)
        } else if s.eq_ignore_ascii_case("dark") {
            Some(OmarchyMode::Dark)
        } else {
            None
        }
    });
    let palette = OmarchyPalette {
        mode,
        accent: get("accent"),
        selection: get("selection"),
        muted: get("muted"),
        background: get("background"),
        dark_background: get("dark_background"),
        darker_background: get("darker_background"),
        lighter_background: get("lighter_background"),
        foreground: get("foreground"),
        dark_foreground: get("dark_foreground"),
        light_foreground: get("light_foreground"),
        bright_foreground: get("bright_foreground"),
        hyprland_active_border: get("hyprland_active_border"),
        red: get("red"),
        yellow: get("yellow"),
        orange: get("orange"),
        green: get("green"),
        cyan: get("cyan"),
        blue: get("blue"),
        magenta: get("magenta"),
        brown: get("brown"),
        bright_red: get("bright_red"),
        bright_yellow: get("bright_yellow"),
        bright_orange: get("bright_orange"),
        bright_green: get("bright_green"),
        bright_cyan: get("bright_cyan"),
        bright_blue: get("bright_blue"),
        bright_magenta: get("bright_magenta"),
        bright_brown: get("bright_brown"),
    };
    (palette != OmarchyPalette::default()).then_some(palette)
}

/// Older themes ship only terminal colours: use Alacritty's primary background/foreground and
/// its normal blue (or cursor colour) as the accent.
fn read_alacritty(current: &Path) -> Option<OmarchyPalette> {
    let text = std::fs::read_to_string(current.join("theme/alacritty.toml")).ok()?;
    let doc: toml::Table = toml::from_str(&text).ok()?;
    let colors = doc.get("colors")?.as_table()?;
    let pick = |section: &str, key: &str| {
        colors
            .get(section)
            .and_then(|v| v.as_table())
            .and_then(|t| t.get(key))
            .and_then(|v| v.as_str())
            .and_then(colour)
    };
    Some(OmarchyPalette {
        background: Some(pick("primary", "background")?),
        foreground: Some(pick("primary", "foreground")?),
        accent: Some(pick("normal", "blue").or_else(|| pick("cursor", "cursor"))?),
        ..Default::default()
    })
}

/// Omarchy is a Linux distribution, so other systems have none of these directories.
fn base(var: &str, fallback: &str) -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(fallback)))
}

/// The active theme's `current` directory: the state location used by newer Omarchy releases
/// first, then the older config location.
pub fn omarchy_current_dir() -> Option<PathBuf> {
    let candidates = [
        base("XDG_STATE_HOME", ".local/state").map(|p| p.join("omarchy/current")),
        base("XDG_CONFIG_HOME", ".config").map(|p| p.join("omarchy/current")),
    ];
    candidates
        .iter()
        .flatten()
        .find(|dir| dir.join("theme").exists())
        .or_else(|| candidates.iter().flatten().find(|dir| dir.exists()))
        .cloned()
}

/// Detect Omarchy without reading the theme or user profile contents.
pub fn omarchy_detected() -> bool {
    detected_at(
        omarchy_current_dir().as_deref(),
        base("XDG_DATA_HOME", ".local/share").as_deref(),
    )
}

/// A directory to watch when an installation exists but no current theme is active.
pub fn omarchy_watch_dir() -> Option<PathBuf> {
    omarchy_current_dir().or_else(|| {
        base("XDG_DATA_HOME", ".local/share")
            .map(|dir| dir.join("omarchy"))
            .filter(|dir| dir.is_dir())
    })
}

fn detected_at(current: Option<&Path>, data: Option<&Path>) -> bool {
    current.is_some_and(|dir| dir.join("theme").is_dir())
        || data.is_some_and(|dir| dir.join("omarchy").is_dir())
}

/// Watch the parent as Omarchy replaces the entire theme directory during a switch.
pub fn watch_omarchy(current: PathBuf) -> notify::Result<mpsc::Receiver<Option<OmarchyPalette>>> {
    let (events_tx, events_rx) = mpsc::sync_channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if !event.is_ok_and(|event| event.kind.is_access()) {
            let _ = events_tx.try_send(());
        }
    })?;
    watcher.watch(&current, RecursiveMode::Recursive)?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _watcher = watcher;
        while events_rx.recv().is_ok() {
            thread::sleep(Duration::from_millis(150));
            let _ = events_rx.try_recv();
            let palette = read_omarchy_palette(&current);
            if tx.send(palette).is_err() {
                break;
            }
        }
    });
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_theme_or_install_directory() {
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let current = dir.path().join("current");
        let data = dir.path().join("share");
        assert!(!detected_at(Some(&current), Some(&data)));
        std::fs::create_dir_all(current.join("theme")).unwrap();
        assert!(detected_at(Some(&current), Some(&data)));
        assert!(!detected_at(None, Some(&data)));
        std::fs::create_dir_all(data.join("omarchy")).unwrap();
        assert!(detected_at(None, Some(&data)));
    }

    #[test]
    fn follows_atomic_theme_replacement() {
        let dir = tempfile::Builder::new()
            .prefix(".omarchy-test-")
            .tempdir_in(env!("CARGO_MANIFEST_DIR"))
            .unwrap();
        let current = dir.path();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/omarchy");
        std::fs::create_dir(current.join("theme")).unwrap();
        std::fs::copy(
            fixture.join("tokyo-night/theme/colors.toml"),
            current.join("theme/colors.toml"),
        )
        .unwrap();
        let changes = watch_omarchy(current.to_owned()).unwrap();
        std::fs::create_dir(current.join("next-theme")).unwrap();
        std::fs::copy(
            fixture.join("catppuccin-latte/theme/colors.toml"),
            current.join("next-theme/colors.toml"),
        )
        .unwrap();
        std::fs::rename(current.join("theme"), current.join("old-theme")).unwrap();
        std::fs::rename(current.join("next-theme"), current.join("theme")).unwrap();
        let changed = changes
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(changed.accent, Some(0xff1e66f5));
    }

    #[test]
    fn alacritty_fallback_and_hex_forms() {
        let dir = tempfile::Builder::new()
            .prefix(".omarchy-alacritty-")
            .tempdir_in(env!("CARGO_MANIFEST_DIR"))
            .unwrap();
        std::fs::create_dir(dir.path().join("theme")).unwrap();
        std::fs::write(
            dir.path().join("theme/alacritty.toml"),
            "[colors.primary]\nbackground = '0x1a1b26'\nforeground = \"#c0caf5\"\n[colors.normal]\nblue = '#7aa2f7'\n",
        )
        .unwrap();
        let p = read_omarchy_palette(dir.path()).unwrap();
        assert_eq!(
            (p.accent, p.background, p.foreground),
            (Some(0xff7aa2f7), Some(0xff1a1b26), Some(0xffc0caf5))
        );
    }

    #[test]
    fn real_theme_fixtures() {
        for (name, accent, background) in [
            ("tokyo-night", 0xff7aa2f7, 0xff1a1b26),
            ("catppuccin-latte", 0xff1e66f5, 0xffeff1f5),
            ("gruvbox", 0xff7daea3, 0xff282828),
        ] {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/omarchy")
                .join(name);
            let palette = read_omarchy_palette(&dir).unwrap();
            assert_eq!(
                (palette.accent, palette.background),
                (Some(accent), Some(background))
            );
        }
    }
}
