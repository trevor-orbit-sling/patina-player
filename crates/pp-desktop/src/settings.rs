#[derive(Debug, Clone, PartialEq)]
pub struct DesktopSettings {
    /// Window buttons as `left:right`, each a comma-separated list.
    pub button_layout: Option<String>,
    pub accent_color: Option<(f64, f64, f64)>,
    pub color_scheme: ColorScheme,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    NoPreference,
    PreferDark,
    PreferLight,
}
