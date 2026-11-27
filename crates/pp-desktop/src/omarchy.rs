//! Omarchy stores the active palette in current/theme/colors.toml. Newer releases keep `current`
//! under ~/.local/state/omarchy, older ones under ~/.config/omarchy; themes without colors.toml
//! fall back to their alacritty.toml.
use notify::{RecursiveMode, Watcher};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OmarchyPalette {
    pub accent: u32,
    pub background: u32,
    pub foreground: u32,
}

#[derive(Deserialize)]
struct Colours {
    accent: String,
    background: String,
    foreground: String,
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
    let colours: Colours = toml::from_str(&text).ok()?;
    Some(OmarchyPalette {
        accent: colour(&colours.accent)?,
        background: colour(&colours.background)?,
        foreground: colour(&colours.foreground)?,
    })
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
        background: pick("primary", "background")?,
        foreground: pick("primary", "foreground")?,
        accent: pick("normal", "blue").or_else(|| pick("cursor", "cursor"))?,
    })
}

fn base(var: &str, fallback: &str) -> Option<PathBuf> {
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
    // Read the starting palette before returning, so a switch that lands before the
    // thread is scheduled is still seen as a change.
    let mut last = read_omarchy_palette(&current);
    thread::spawn(move || {
        let _watcher = watcher;
        while events_rx.recv().is_ok() {
            thread::sleep(Duration::from_millis(150));
            let _ = events_rx.try_recv();
            let palette = read_omarchy_palette(&current);
            if palette != last {
                last = palette;
                if tx.send(palette).is_err() {
                    break;
                }
            }
        }
    });
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(changed.accent, 0xff1e66f5);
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
            (0xff7aa2f7, 0xff1a1b26, 0xffc0caf5)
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
            assert_eq!((palette.accent, palette.background), (accent, background));
        }
    }
}
