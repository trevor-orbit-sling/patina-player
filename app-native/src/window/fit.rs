//! Keeps a restored window usable after screens change or on a small, scaled screen.
//! Linux compositors do this themselves.

/// Logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, PartialEq)]
pub struct Fitted {
    pub size: (f32, f32),
    /// None, without a known screen, leaves the position to the system.
    pub position: Option<(i32, i32)>,
}

/// Room for the taskbar, or the menu bar on a Mac.
const SYSTEM_BAR: f32 = 48.0;
/// How much of the title bar must be on a screen for the window to be easy to move.
const GRIP: (f32, f32) = (120.0, 24.0);

/// `screens` starts with the main one.
pub fn fit(size: (f32, f32), position: Option<(i32, i32)>, screens: &[Screen]) -> Fitted {
    let holds_title = |screen: &Screen| {
        position.is_some_and(|(x, y)| {
            let (x, y) = (x as f32, y as f32);
            let wide = (x + size.0).min(screen.x + screen.width) - x.max(screen.x);
            wide >= GRIP.0 && y >= screen.y - 1.0 && y + GRIP.1 <= screen.y + screen.height
        })
    };
    let held = screens.iter().find(|screen| holds_title(screen));
    let Some(screen) = held.or(screens.first()) else {
        return Fitted { size, position };
    };
    let size = (
        size.0.min(screen.width),
        size.1.min(screen.height - SYSTEM_BAR),
    );
    // Windows would step a new window down and right without checking that all of it fits.
    let centred = || {
        let menu_bar = if cfg!(target_os = "macos") {
            SYSTEM_BAR
        } else {
            0.0
        };
        (
            (screen.x + (screen.width - size.0) / 2.0) as i32,
            (screen.y + menu_bar + (screen.height - SYSTEM_BAR - size.1) / 2.0) as i32,
        )
    };
    Fitted {
        size,
        position: held.and(position).or_else(|| Some(centred())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Screen = Screen {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    const LEFT: Screen = Screen {
        x: -1280.0,
        y: 0.0,
        width: 1280.0,
        height: 1024.0,
    };

    #[test]
    fn keeps_a_window_that_is_still_on_a_screen() {
        for position in [(100, 80), (-1200, 40), (-60, 0)] {
            let fitted = fit((1000.0, 700.0), Some(position), &[MAIN, LEFT]);
            assert_eq!(fitted.size, (1000.0, 700.0));
            assert_eq!(fitted.position, Some(position));
        }
    }

    #[test]
    fn centres_a_new_window_or_one_whose_screen_is_gone() {
        let bar = if cfg!(target_os = "macos") { 48 } else { 0 };
        let lost = [(-1200, 40), (100, -400), (1900, 40), (100, 1070)];
        for position in lost.map(Some).into_iter().chain([None]) {
            let fitted = fit((1000.0, 700.0), position, &[MAIN]);
            assert_eq!(fitted.position, Some((460, 166 + bar)));
        }
    }

    #[test]
    fn shrinks_to_a_small_scaled_screen() {
        // 1366 × 768 at 150%.
        let small = Screen {
            width: 1366.0 / 1.5,
            height: 512.0,
            ..MAIN
        };
        let fitted = fit((1280.0, 800.0), None, &[small]);
        assert_eq!(fitted.size, (1366.0 / 1.5, 464.0));
        let bar = if cfg!(target_os = "macos") { 48 } else { 0 };
        assert_eq!(fitted.position, Some((0, bar)));
    }

    #[test]
    fn changes_nothing_without_screens() {
        let fitted = fit((1280.0, 800.0), Some((5, 5)), &[]);
        assert_eq!(fitted.size, (1280.0, 800.0));
        assert_eq!(fitted.position, Some((5, 5)));
    }
}
