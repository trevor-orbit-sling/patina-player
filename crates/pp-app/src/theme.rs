//! Live theming: settings in, Material 3 tokens out.
//!
//! Shells read a complete theme and subscribe to `Event::ThemeChanged` to repaint it.
//! Settings persist as `theme.json` in the profile directory.
//!
//! Fresh-install defaults follow roadmap decision 5: colours follow the playing cover (Material),
//! and the verdigris seed is used when nothing is playing.
use crate::{App, Event};

use crate::desktop::DesktopHints;
use pp_theme::{Contrast, Extraction, Mode, Spec, Tokens, Variant};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

/// Verdigris, the green film on aged copper. DESIGN.md section 1.
pub const VERDIGRIS: u32 = 0xff3e_9e8f;
const SETTINGS_FILE: &str = "theme.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    #[default]
    SystemLightDark,
    Light,
    Dark,
    Black,
    SystemLightBlack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColourSource {
    /// The desktop accent colour.
    System,
    /// The active Omarchy palette.
    Omarchy,
    #[default]
    Custom,
    /// An imported light/dark pair, falling back to the seed for older profiles.
    Theme,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Palette {
    #[default]
    TonalSpot,
    Neutral,
    Vibrant,
    Expressive,
    Rainbow,
    FruitSalad,
    Monochrome,
    Fidelity,
    Content,
}

impl From<Palette> for Variant {
    fn from(palette: Palette) -> Self {
        match palette {
            Palette::TonalSpot => Self::TonalSpot,
            Palette::Neutral => Self::Neutral,
            Palette::Vibrant => Self::Vibrant,
            Palette::Expressive => Self::Expressive,
            Palette::Rainbow => Self::Rainbow,
            Palette::FruitSalad => Self::FruitSalad,
            Palette::Monochrome => Self::Monochrome,
            Palette::Fidelity => Self::Fidelity,
            Palette::Content => Self::Content,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpecVersion {
    #[default]
    #[serde(rename = "2021")]
    V2021,
    #[serde(rename = "2025")]
    V2025,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContrastLevel {
    VeryLow,
    Low,
    #[default]
    Default,
    High,
    VeryHigh,
}

impl From<ContrastLevel> for Contrast {
    fn from(level: ContrastLevel) -> Self {
        match level {
            ContrastLevel::VeryLow => Self::VeryLow,
            ContrastLevel::Low => Self::Low,
            ContrastLevel::Default => Self::Default,
            ContrastLevel::High => Self::High,
            ContrastLevel::VeryHigh => Self::VeryHigh,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NowPlayingSource {
    Disabled,
    /// Google's scoring picks the seed from the cover.
    #[default]
    Material,
    /// A quiet, mode-led scheme from the cover. Symfonium's algorithm is not documented, so this
    /// is our reading: the Material seed with the Neutral palette.
    ThemeMode,
    /// The cover's largest colour cluster.
    Dominant,
    /// The cover's most chromatic cluster.
    Vibrant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FontChoice {
    #[default]
    System,
    Inter,
    RobotoFlex,
    OpenSans,
    Lato,
    Montserrat,
    Poppins,
    #[serde(rename = "source-sans-3")]
    SourceSans3,
    Noto,
    #[serde(rename = "noto-sans")]
    NotoSans,
    IbmPlexSans,
    Manrope,
    DmSans,
    WorkSans,
    Nunito,
    Figtree,
    Outfit,
    PlusJakartaSans,
    Lexend,
    Lora,
    Merriweather,
    JetbrainsMono,
    Mono,
}

/// Everything on Settings > Appearance. This is the persisted document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeSettings {
    pub mode: ThemeMode,
    pub source: ColourSource,
    pub match_omarchy: bool,
    /// `#rrggbb`.
    pub seed: String,
    pub palette: Palette,
    pub spec: SpecVersion,
    pub contrast: ContrastLevel,
    pub now_playing: NowPlayingSource,
    pub ignore_surfaces: bool,
    pub instant: bool,
    pub tint_artwork: bool,
    pub tint_strength: u8,
    pub tint_everywhere: bool,
    /// Corner radius multiplier, 0 (square) to 2.
    pub radius: f32,
    pub font: FontChoice,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            mode: ThemeMode::default(),
            source: ColourSource::default(),
            match_omarchy: false,
            seed: hex(VERDIGRIS),
            palette: Palette::default(),
            spec: SpecVersion::default(),
            contrast: ContrastLevel::default(),
            now_playing: NowPlayingSource::default(),
            ignore_surfaces: false,
            instant: false,
            tint_artwork: false,
            tint_strength: 100,
            tint_everywhere: true,
            radius: 1.0,
            font: FontChoice::default(),
        }
    }
}

impl ThemeSettings {
    /// Repair anything a hand-edited or older file could carry.
    fn sanitised(mut self) -> Self {
        if self.source == ColourSource::Omarchy {
            self.source = ColourSource::Custom;
            self.match_omarchy = true;
        }
        self.tint_strength = self.tint_strength.min(100);
        self.seed = hex(parse_hex(&self.seed).unwrap_or(VERDIGRIS));
        self.radius = if self.radius.is_finite() {
            self.radius.clamp(0.0, 2.0)
        } else {
            1.0
        };
        self
    }
}

/// One row of the contrast check on the Appearance page.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContrastCheck {
    pub id: &'static str,
    pub ratio: f64,
    pub minimum: f64,
    pub pass: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedPreset {
    pub id: &'static str,
    pub colour: String,
}

/// What the UI needs to paint: every role, plus the settings that produced them.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePayload {
    /// Increases with every change. The UI ignores anything older than what it has applied.
    pub rev: u64,
    /// The resolved mode: `light`, `dark` or `black`.
    pub mode: &'static str,
    /// `--md-sys-color-*` to `#rrggbb`, complete. Apply all of them in one frame.
    pub tokens: Tokens,
    pub settings: ThemeSettings,
    /// The seed the scheme was built from.
    pub seed: String,
    /// True when the seed came from the playing cover.
    pub from_cover: bool,
    /// The desktop accent, when the desktop has one.
    pub system_accent: Option<String>,
    /// Whether the active Omarchy palette could be read.
    pub omarchy_available: bool,
    pub omarchy_detected: bool,
    pub checks: Vec<ContrastCheck>,
    pub presets: Vec<SeedPreset>,
    /// Set when the cover could not be read. The base colours are used instead.
    pub cover_error: Option<String>,
    /// Time spent in the colour engine for this payload, cover decoding included.
    pub compute_micros: u64,
}

impl ThemePayload {
    /// Get an opaque sRGB colour by its Material role name, such as `on-surface`.
    pub fn role_argb(&self, role: &str) -> Option<u32> {
        let rgb = self
            .tokens
            .get(&format!("--md-sys-color-{role}"))?
            .strip_prefix('#')?;
        if rgb.len() != 6 {
            return None;
        }
        Some(0xff00_0000 | u32::from_str_radix(rgb, 16).ok()?)
    }
}

struct Cover {
    bytes: Vec<u8>,
    /// Extracted seeds, by [`Extraction`] as an index. Filled on first use.
    seeds: [Option<Result<u32, String>>; 3],
}

impl Cover {
    fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            seeds: [None, None, None],
        }
    }

    fn seed(&mut self, method: Extraction) -> Result<u32, String> {
        let slot = &mut self.seeds[method as usize];
        slot.get_or_insert_with(|| {
            pp_theme::extract(&self.bytes, method).map_err(|error| error.to_string())
        })
        .clone()
    }
}

struct Inner {
    settings: ThemeSettings,
    file: Option<PathBuf>,
    hints: DesktopHints,
    system_dark: bool,
    omarchy: Option<pp_desktop::OmarchyPalette>,
    omarchy_detected: bool,
    cover: Option<Cover>,
    rev: u64,
}

/// Managed state. One lock; every command is a short critical section.
pub(crate) struct ThemeState(Mutex<Inner>);

impl ThemeState {
    /// Load settings from `dir/theme.json`. A missing or unreadable file means a fresh install.
    pub fn load(dir: Option<&Path>, hints: DesktopHints) -> Self {
        let file = dir.map(|dir| dir.join(SETTINGS_FILE));
        let settings = file
            .as_deref()
            .and_then(|file| fs::read(file).ok())
            .and_then(|bytes| {
                let mut value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
                if value.get("schemes").is_some_and(|v| !v.is_null())
                    && value.get("source").and_then(|v| v.as_str()) == Some("theme")
                {
                    value["source"] = serde_json::json!("custom");
                }
                serde_json::from_value::<ThemeSettings>(value).ok()
            })
            .unwrap_or_default()
            .sanitised();
        Self(Mutex::new(Inner {
            settings,
            file,
            system_dark: hints.prefers_dark.unwrap_or(true),
            omarchy: pp_desktop::omarchy_current_dir()
                .and_then(|dir| pp_desktop::read_omarchy_palette(&dir)),
            omarchy_detected: pp_desktop::omarchy_detected(),
            hints,
            cover: None,
            rev: 0,
        }))
    }

    pub fn update_hints(&self, app: &App, hints: DesktopHints) {
        let mut inner = self.lock();
        if hints == inner.hints {
            return;
        }
        inner.hints = hints;
        inner.rev += 1;
        broadcast(app, &inner.payload());
    }

    pub fn update_omarchy(&self, app: &App, palette: Option<pp_desktop::OmarchyPalette>) {
        let mut inner = self.lock();
        let detected = pp_desktop::omarchy_detected();
        if inner.omarchy != palette || inner.omarchy_detected != detected {
            inner.omarchy = palette;
            inner.omarchy_detected = detected;
            inner.rev += 1;
            broadcast(app, &inner.payload());
        }
    }

    pub fn playing_cover(&self, app: &App, bytes: Option<Vec<u8>>) {
        if let Ok(payload) = self.update(|inner| {
            inner.cover = bytes.map(Cover::new);
            Ok(())
        }) {
            broadcast(app, &payload);
        }
    }

    /// Calculate the desktop's primary role for this exact cover without changing the desktop.
    pub(crate) fn accent_for_cover(&self, bytes: Option<Vec<u8>>) -> Option<String> {
        let mut preview = {
            let current = self.lock();
            Inner {
                settings: current.settings.clone(),
                file: None,
                hints: current.hints.clone(),
                system_dark: current.system_dark,
                omarchy: current.omarchy,
                omarchy_detected: current.omarchy_detected,
                cover: bytes.map(Cover::new),
                rev: current.rev,
            }
        };
        preview.payload().tokens.remove("--md-sys-color-primary")
    }

    pub fn button_layout(&self) -> String {
        self.lock().hints.button_layout.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // A panic while holding the lock cannot leave the settings half-written: every field is
        // replaced whole. Keep serving rather than poisoning the whole app.
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn update(
        &self,
        change: impl FnOnce(&mut Inner) -> Result<(), String>,
    ) -> Result<ThemePayload, String> {
        let mut inner = self.lock();
        change(&mut inner)?;
        inner.rev += 1;
        Ok(inner.payload())
    }
}

impl Inner {
    fn mode(&self) -> Mode {
        let system_dark = if self.settings.match_omarchy {
            self.omarchy
                .and_then(|p| match p.mode {
                    Some(pp_desktop::OmarchyMode::Dark) => Some(true),
                    Some(pp_desktop::OmarchyMode::Light) => Some(false),
                    None => p.background.map(|bg| luminance(&hex(bg)) < 0.179),
                })
                .unwrap_or(self.hints.prefers_dark.unwrap_or(self.system_dark))
        } else {
            self.hints.prefers_dark.unwrap_or(self.system_dark)
        };
        match self.settings.mode {
            ThemeMode::Light => Mode::Light,
            ThemeMode::Dark => Mode::Dark,
            ThemeMode::Black => Mode::Black,
            ThemeMode::SystemLightDark if system_dark => Mode::Dark,
            ThemeMode::SystemLightBlack if system_dark => Mode::Black,
            ThemeMode::SystemLightDark | ThemeMode::SystemLightBlack => Mode::Light,
        }
    }

    fn base_seed(&self) -> u32 {
        if self.settings.match_omarchy {
            return self.omarchy.and_then(|p| p.accent).unwrap_or(VERDIGRIS);
        }
        match self.settings.source {
            ColourSource::System => self.hints.accent.unwrap_or(VERDIGRIS),
            ColourSource::Omarchy => self.omarchy.and_then(|p| p.accent).unwrap_or(VERDIGRIS),
            ColourSource::Custom | ColourSource::Theme => {
                parse_hex(&self.settings.seed).unwrap_or(VERDIGRIS)
            }
        }
    }

    /// The roadmap 1.7 pseudocode, in full.
    fn payload(&mut self) -> ThemePayload {
        let started = Instant::now();
        let settings = self.settings.clone();
        let mode = self.mode();
        let (spec, contrast) = (
            match settings.spec {
                SpecVersion::V2021 => Spec::V2021,
                SpecVersion::V2025 => Spec::V2025,
            },
            Contrast::from(settings.contrast),
        );
        let scheme = |seed: u32, variant: Variant| {
            pp_theme::generate(seed, variant, spec, contrast, mode)
                .expect("pp-theme generates a scheme for every seed")
        };
        let base_seed = self.base_seed();
        let user_variant = Variant::from(settings.palette);

        // The Omarchy source mirrors the desktop theme, so the cover never overrides it
        // (Trevor, 2026-11-27).
        let now_playing = if settings.match_omarchy {
            NowPlayingSource::Disabled
        } else {
            settings.now_playing
        };
        let (method, variant) = match now_playing {
            NowPlayingSource::Disabled => (None, user_variant),
            NowPlayingSource::Material => (Some(Extraction::Material), user_variant),
            NowPlayingSource::ThemeMode => (Some(Extraction::Material), Variant::Neutral),
            NowPlayingSource::Dominant => (Some(Extraction::Dominant), user_variant),
            NowPlayingSource::Vibrant => (Some(Extraction::Vibrant), user_variant),
        };
        let mut cover_error = None;
        let cover_seed = match (method, self.cover.as_mut()) {
            (Some(method), Some(cover)) => match cover.seed(method) {
                Ok(seed) => Some(seed),
                Err(error) => {
                    cover_error = Some(error);
                    None
                }
            },
            _ => None,
        };

        let base_scheme = || {
            let mut tokens = scheme(base_seed, user_variant);
            if settings.match_omarchy
                && let Some(palette) = self.omarchy
            {
                apply_omarchy(&mut tokens, palette, mode);
            }
            tokens
        };
        let (seed, tokens) = match cover_seed {
            Some(seed) => {
                let mut tokens = scheme(seed, variant);
                if settings.ignore_surfaces {
                    pp_theme::ignore_surfaces(&base_scheme(), &mut tokens);
                }
                (seed, tokens)
            }
            None => (base_seed, base_scheme()),
        };

        ThemePayload {
            rev: self.rev,
            mode: match mode {
                Mode::Light => "light",
                Mode::Dark => "dark",
                Mode::Black => "black",
            },
            checks: contrast_checks(&tokens),
            tokens,
            settings,
            seed: hex(seed),
            from_cover: cover_seed.is_some(),
            system_accent: self.hints.accent.map(hex),
            omarchy_available: self.omarchy.is_some(),
            omarchy_detected: self.omarchy_detected,
            presets: vec![
                SeedPreset {
                    id: "verdigris",
                    colour: hex(VERDIGRIS),
                },
                SeedPreset {
                    id: "rose",
                    colour: hex(0xffc2_4a6a),
                },
                SeedPreset {
                    id: "amber",
                    colour: hex(0xffd9_772b),
                },
                SeedPreset {
                    id: "cobalt",
                    colour: hex(0xff1f_8fc8),
                },
                SeedPreset {
                    id: "violet",
                    colour: hex(0xff7d_5fc4),
                },
            ],
            cover_error,
            compute_micros: started.elapsed().as_micros() as u64,
        }
    }

    fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = file.parent() {
                fs::create_dir_all(dir)?;
            }
            // Write beside the file, then rename, so a crash never leaves half a document.
            let scratch = file.with_extension("json.tmp");
            fs::write(&scratch, serde_json::to_vec_pretty(&self.settings)?)?;
            fs::rename(&scratch, file)
        };
        write().map_err(|error| format!("Could not save appearance settings: {error}"))
    }
}

fn hex(colour: u32) -> String {
    format!("#{:06x}", colour & 0x00ff_ffff)
}

fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
        .map(|rgb| 0xff00_0000 | rgb)
}

/// WCAG 2 relative luminance of `#rrggbb`.
fn luminance(colour: &str) -> f64 {
    let rgb = parse_hex(colour).unwrap_or(0);
    let channel = |shift: u32| {
        let v = f64::from((rgb >> shift) & 0xff) / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

// Interpolate in sRGB, with integer arithmetic so palette changes are reproducible.
fn mix(a: u32, b: u32, amount: u32) -> u32 {
    let channel = |shift: u32| -> u32 {
        let x = (a >> shift) & 255;
        let y = (b >> shift) & 255;
        (x * (256 - amount) + y * amount + 128) / 256
    };
    0xff00_0000 | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

fn ratio(a: u32, b: u32) -> f64 {
    let (a, b) = (luminance(&hex(a)), luminance(&hex(b)));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn apply_omarchy(tokens: &mut Tokens, p: pp_desktop::OmarchyPalette, mode: Mode) {
    fn set(tokens: &mut Tokens, role: &str, value: Option<u32>) {
        if let Some(value) = value {
            tokens.insert(format!("--md-sys-color-{role}"), hex(value));
        }
    }
    fn get(tokens: &Tokens, role: &str) -> u32 {
        parse_hex(&tokens[&format!("--md-sys-color-{role}")]).unwrap()
    }
    let bg = p.background;
    if mode != Mode::Black {
        for role in ["background", "surface", "surface-dim"] {
            set(tokens, role, bg);
        }
        set(tokens, "surface-container-lowest", p.darker_background);
        set(tokens, "surface-container-low", p.dark_background);
        if let (Some(bg), Some(light)) = (bg, p.lighter_background) {
            set(tokens, "surface-container", Some(mix(bg, light, 128)));
            set(tokens, "surface-container-high", Some(light));
            let end = if luminance(&hex(light)) >= luminance(&hex(bg)) {
                0xffffffff
            } else {
                0xff000000
            };
            set(
                tokens,
                "surface-container-highest",
                Some(mix(light, end, 32)),
            );
            set(tokens, "surface-bright", Some(mix(light, end, 32)));
        }
    } else {
        for role in [
            "background",
            "surface",
            "surface-dim",
            "surface-bright",
            "surface-container-lowest",
            "surface-container-low",
            "surface-container",
            "surface-container-high",
            "surface-container-highest",
        ] {
            set(tokens, role, Some(0xff000000));
        }
    }
    set(tokens, "on-surface", p.foreground);
    set(tokens, "on-background", p.foreground);
    let actual_bg = get(tokens, "surface");
    let variant = [p.light_foreground, p.dark_foreground]
        .into_iter()
        .flatten()
        .find(|&c| ratio(c, actual_bg) >= 4.5)
        .or(p.light_foreground)
        .or(p.dark_foreground);
    set(tokens, "on-surface-variant", variant);
    set(tokens, "outline", p.muted);
    set(
        tokens,
        "outline-variant",
        p.selection
            .or_else(|| p.muted.map(|c| mix(actual_bg, c, 128))),
    );
    set(tokens, "primary", p.accent);
    if let Some(accent) = p.accent {
        let ink = if ratio(accent, 0xff000000) >= ratio(accent, 0xffffffff) {
            0xff000000
        } else {
            0xffffffff
        };
        set(tokens, "on-primary", Some(ink));
        set(
            tokens,
            "primary-container",
            p.selection.or(Some(mix(actual_bg, accent, 64))),
        );
    }
    set(tokens, "secondary", p.blue);
    set(tokens, "tertiary", p.magenta);
    if let Some(red) = p.red {
        let r = ((red >> 16) & 255) as f64;
        let g = ((red >> 8) & 255) as f64;
        let b = (red & 255) as f64;
        let delta = r - g.min(b);
        // Red must be the dominant channel and have a hue within 30 degrees of red.
        if delta > 0.0 && r > g.max(b) && (g - b).abs() / delta <= 0.5 {
            set(tokens, "error", Some(red));
        }
    }
    // A pathological theme can span both light and dark surfaces, for which no single
    // foreground can meet AA. Bring only the conflicting surfaces to the nearest AA
    // boundary for the background's black/white ink before adjusting the text.
    let surface_roles = [
        "surface",
        "surface-container-lowest",
        "surface-container-low",
        "surface-container",
        "surface-container-high",
        "surface-container-highest",
    ];
    let surfaces: Vec<_> = surface_roles.iter().map(|role| get(tokens, role)).collect();
    let original = get(tokens, "on-surface");
    let possible = (0..=256).any(|step| {
        [0xff000000, 0xffffffff].into_iter().any(|end| {
            let ink = mix(original, end, step);
            surfaces.iter().all(|&bg| ratio(ink, bg) >= 4.5)
        })
    });
    if !possible {
        let ink = if ratio(actual_bg, 0xff000000) >= ratio(actual_bg, 0xffffffff) {
            0xff000000
        } else {
            0xffffffff
        };
        let destination = if ink == 0xff000000 {
            0xffffffff
        } else {
            0xff000000
        };
        for role in surface_roles {
            let bg = get(tokens, role);
            if ratio(ink, bg) < 4.5
                && let Some(adjusted) = (1..=256)
                    .map(|step| mix(bg, destination, step))
                    .find(|&c| ratio(ink, c) >= 4.5)
            {
                tracing::warn!(role, from = %hex(bg), to = %hex(adjusted), "Adjusted incompatible Omarchy surface for contrast");
                set(tokens, role, Some(adjusted));
            }
        }
    }
    // Each shared ink must work on every surface where it is used. Search both lightness
    // directions and choose the smallest sRGB change; preserve exact colours when already valid.
    for (ink, backgrounds) in [
        (
            "primary",
            &[
                "surface",
                "surface-container-lowest",
                "surface-container-low",
                "surface-container",
                "surface-container-high",
                "surface-container-highest",
            ][..],
        ),
        (
            "on-surface",
            &[
                "surface",
                "surface-container-lowest",
                "surface-container-low",
                "surface-container",
                "surface-container-high",
                "surface-container-highest",
            ][..],
        ),
        ("on-background", &["background"][..]),
        (
            "on-surface-variant",
            &[
                "surface",
                "surface-container",
                "surface-container-high",
                "surface-container-highest",
            ][..],
        ),
        ("on-primary", &["primary"][..]),
        ("on-primary-container", &["primary-container"][..]),
        ("on-secondary", &["secondary"][..]),
        ("on-tertiary", &["tertiary"][..]),
        ("on-error", &["error"][..]),
    ] {
        let original = get(tokens, ink);
        let backgrounds: Vec<_> = backgrounds.iter().map(|role| get(tokens, role)).collect();
        if backgrounds.iter().all(|&bg| ratio(original, bg) >= 4.5) {
            continue;
        }
        let candidate = (1..=256).find_map(|step| {
            [0xff000000, 0xffffffff]
                .into_iter()
                .map(|end| mix(original, end, step))
                .find(|&c| backgrounds.iter().all(|&bg| ratio(c, bg) >= 4.5))
        });
        if let Some(adjusted) = candidate {
            tracing::warn!(role = ink, from = %hex(original), to = %hex(adjusted), "Adjusted Omarchy text for contrast");
            set(tokens, ink, Some(adjusted));
        } else {
            tracing::warn!(
                role = ink,
                "Omarchy surfaces cannot share an AA text colour"
            );
        }
    }
}

fn contrast_checks(tokens: &Tokens) -> Vec<ContrastCheck> {
    const PAIRS: [(&str, &str, &str, f64); 6] = [
        ("text", "on-surface", "surface", 4.5),
        (
            "secondary-text",
            "on-surface-variant",
            "surface-container-high",
            4.5,
        ),
        ("primary-label", "on-primary", "primary", 4.5),
        (
            "selected-text",
            "on-secondary-container",
            "secondary-container",
            4.5,
        ),
        ("accent", "primary", "surface", 3.0),
        ("outline", "outline", "surface", 3.0),
    ];
    let role = |name: &str| {
        tokens
            .get(&format!("--md-sys-color-{name}"))
            .map_or(0.0, |colour| luminance(colour))
    };
    PAIRS
        .iter()
        .map(|&(id, fg, bg, minimum)| {
            let (a, b) = (role(fg), role(bg));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            ContrastCheck {
                id,
                ratio: (ratio * 10.0).round() / 10.0,
                minimum,
                pass: ratio >= minimum,
            }
        })
        .collect()
}

fn broadcast(app: &App, payload: &ThemePayload) {
    app.core.covers.set_theme(payload);
    crate::covers::Cache::warm_tints(app);
    // A window that is closing may not take the event. The caller still gets the payload.
    app.publish(Event::ThemeChanged(std::sync::Arc::new(payload.clone())));
}

/// The UI reports when a payload reached the screen. This is how "theme follows the track within
/// 150 ms" is measured. Off unless `PATINA_LOG_THEME` is set: `1` logs to stderr, anything else is
/// a file to append to.
pub fn theme_applied(
    rev: u64,
    reason: String,
    applied_ms: f64,
    painted_ms: f64,
    compute_micros: u64,
) {
    let Some(target) = std::env::var_os("PATINA_LOG_THEME") else {
        return;
    };
    let reason: String = reason
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(24)
        .collect();
    let line = format!(
        "theme rev={rev} reason={reason} engine_ms={:.2} command_to_tokens_ms={applied_ms:.2} command_to_frame_ms={painted_ms:.2}",
        compute_micros as f64 / 1000.0
    );
    if target == "1" {
        eprintln!("{line}");
    } else if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(target)
    {
        use std::io::Write;
        let _ = writeln!(file, "{line}");
    }
}

async fn compute<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|_| "The theme worker stopped.".to_owned())?
}

impl crate::ThemeApi<'_> {
    /// Read all Material roles. Pass the shell's current colour preference if available.
    pub async fn get(&self, system_dark: Option<bool>) -> Result<ThemePayload, String> {
        let app = self.0.clone();
        compute(move || {
            let mut inner = app.core.theme.lock();
            if let Some(dark) = system_dark {
                inner.system_dark = dark;
            }
            let payload = inner.payload();
            app.core.covers.set_theme(&payload);
            Ok(payload)
        })
        .await
    }

    /// Replace the settings, save them, and re-theme.
    pub async fn set(&self, settings: ThemeSettings) -> Result<ThemePayload, String> {
        self.update(move |inner| {
            let old = std::mem::replace(&mut inner.settings, settings.sanitised());
            if let Err(error) = inner.save() {
                inner.settings = old;
                return Err(error);
            }
            Ok(())
        })
        .await
    }

    /// The desktop switched between light and dark.
    pub async fn system(&self, dark: bool) -> Result<ThemePayload, String> {
        self.update(move |inner| {
            inner.system_dark = dark;
            Ok(())
        })
        .await
    }

    /// Supply a preview cover for a mock session. Playback updates this automatically.
    pub async fn cover(&self, bytes: Vec<u8>) -> Result<ThemePayload, String> {
        self.update(move |inner| {
            inner.cover = (!bytes.is_empty()).then(|| Cover::new(bytes));
            Ok(())
        })
        .await
    }

    async fn update(
        &self,
        update: impl FnOnce(&mut Inner) -> Result<(), String> + Send + 'static,
    ) -> Result<ThemePayload, String> {
        let app = self.0.clone();
        compute(move || {
            let payload = app.core.theme.update(update)?;
            broadcast(&app, &payload);
            Ok(payload)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(dir: Option<&Path>) -> ThemeState {
        ThemeState::load(
            dir,
            DesktopHints {
                accent: Some(0xff35_84e4),
                prefers_dark: Some(true),
                ..DesktopHints::default()
            },
        )
    }
    fn role<'a>(payload: &'a ThemePayload, name: &str) -> &'a str {
        &payload.tokens[&format!("--md-sys-color-{name}")]
    }
    fn cover_fixture(accent: [u8; 3]) -> Vec<u8> {
        let image = image::RgbImage::from_fn(64, 64, |x, _| {
            image::Rgb(match x {
                0..36 => [90, 90, 90],
                36..60 => accent,
                _ => [255, 0, 0],
            })
        });
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    const WARM: [u8; 3] = [192, 113, 54];
    const COOL: [u8; 3] = [57, 89, 187];

    #[test]
    fn fresh_install_follows_the_cover_and_falls_back_to_verdigris() {
        let state = state(None);
        let payload = state.lock().payload();
        assert_eq!(payload.settings.now_playing, NowPlayingSource::Material);
        assert_eq!(payload.seed, "#3e9e8f");
        assert!(!payload.from_cover);
        assert_eq!(payload.mode, "dark");
        // The first-paint fallback in tokens.css is this exact scheme.
        assert_eq!(role(&payload, "primary"), "#83d5c6");
        assert_eq!(role(&payload, "surface"), "#0e1513");
    }

    #[test]
    fn a_cover_rethemes_and_a_different_cover_rethemes_again() {
        let state = state(None);
        let with = |accent| {
            state
                .update(|inner| {
                    inner.cover = Some(Cover {
                        bytes: cover_fixture(accent),
                        seeds: [None, None, None],
                    });
                    Ok(())
                })
                .unwrap()
        };
        let (warm, cool) = (with(WARM), with(COOL));
        assert!(warm.from_cover && cool.from_cover);
        assert_ne!(role(&warm, "primary"), role(&cool, "primary"));
        assert_ne!(role(&warm, "primary"), "#83d5c6");
        assert!(cool.rev > warm.rev);
    }

    #[test]
    fn every_role_the_ui_reads_is_emitted_in_every_mode() {
        let css = include_str!("../../../design/src/tokens.css");
        let roles: Vec<&str> = css
            .lines()
            .filter_map(|line| line.trim().strip_prefix("--md-sys-color-"))
            .filter_map(|rest| rest.split(':').next())
            .collect();
        assert_eq!(roles.len(), 37);
        for mode in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::Black] {
            for spec in [SpecVersion::V2021, SpecVersion::V2025] {
                let state = state(None);
                let payload = state
                    .update(|inner| {
                        inner.settings.mode = mode;
                        inner.settings.spec = spec;
                        Ok(())
                    })
                    .unwrap();
                for name in &roles {
                    assert!(
                        payload
                            .tokens
                            .contains_key(&format!("--md-sys-color-{name}")),
                        "{name}"
                    );
                }
            }
        }
    }

    #[test]
    fn modes_resolve_from_the_system_preference() {
        let state = state(None);
        let resolve = |mode, dark| {
            state
                .update(|inner| {
                    inner.settings.mode = mode;
                    inner.system_dark = dark;
                    inner.hints.prefers_dark = None;
                    Ok(())
                })
                .unwrap()
        };
        assert_eq!(resolve(ThemeMode::SystemLightDark, false).mode, "light");
        assert_eq!(resolve(ThemeMode::SystemLightDark, true).mode, "dark");
        assert_eq!(resolve(ThemeMode::SystemLightBlack, true).mode, "black");
        assert_eq!(resolve(ThemeMode::SystemLightBlack, false).mode, "light");
        let portal = state
            .update(|inner| {
                inner.hints.prefers_dark = Some(true);
                Ok(())
            })
            .unwrap();
        assert_eq!(portal.mode, "black");
        let black = resolve(ThemeMode::Black, false);
        assert_eq!(role(&black, "surface"), "#000000");
        assert_eq!(role(&black, "background"), "#000000");
    }

    #[test]
    fn ignore_surfaces_keeps_base_surfaces_and_takes_cover_accents() {
        let state = state(None);
        let base = state
            .update(|inner| {
                inner.settings.now_playing = NowPlayingSource::Disabled;
                Ok(())
            })
            .unwrap();
        let mixed = state
            .update(|inner| {
                inner.settings.now_playing = NowPlayingSource::Material;
                inner.settings.ignore_surfaces = true;
                inner.cover = Some(Cover {
                    bytes: cover_fixture(WARM),
                    seeds: [None, None, None],
                });
                Ok(())
            })
            .unwrap();
        assert_eq!(
            role(&mixed, "surface-container"),
            role(&base, "surface-container")
        );
        assert_eq!(role(&mixed, "on-surface"), role(&base, "on-surface"));
        assert_ne!(role(&mixed, "primary"), role(&base, "primary"));
    }

    #[test]
    fn every_option_changes_the_tokens() {
        let state = state(None);
        state
            .update(|inner| {
                inner.cover = Some(Cover {
                    bytes: cover_fixture(WARM),
                    seeds: [None, None, None],
                });
                inner.settings.now_playing = NowPlayingSource::Disabled;
                Ok(())
            })
            .unwrap();
        let tokens_after = |change: &dyn Fn(&mut ThemeSettings)| {
            let before = state.lock().settings.clone();
            let after = state
                .update(|inner| {
                    change(&mut inner.settings);
                    Ok(())
                })
                .unwrap()
                .tokens;
            state.lock().settings = before;
            after
        };
        let start = tokens_after(&|_| {});
        assert_ne!(tokens_after(&|s| s.mode = ThemeMode::Light), start);
        assert_ne!(tokens_after(&|s| s.source = ColourSource::System), start);
        assert_ne!(tokens_after(&|s| s.seed = "#c24a6a".into()), start);
        for palette in [
            Palette::Neutral,
            Palette::Vibrant,
            Palette::Expressive,
            Palette::Rainbow,
            Palette::FruitSalad,
            Palette::Monochrome,
            Palette::Fidelity,
            Palette::Content,
        ] {
            assert_ne!(tokens_after(&|s| s.palette = palette), start, "{palette:?}");
        }
        assert_ne!(tokens_after(&|s| s.spec = SpecVersion::V2025), start);
        for contrast in [
            ContrastLevel::VeryLow,
            ContrastLevel::Low,
            ContrastLevel::High,
            ContrastLevel::VeryHigh,
        ] {
            assert_ne!(
                tokens_after(&|s| s.contrast = contrast),
                start,
                "{contrast:?}"
            );
        }
        let mut seen = vec![start.clone()];
        for source in [
            NowPlayingSource::Material,
            NowPlayingSource::ThemeMode,
            NowPlayingSource::Dominant,
            NowPlayingSource::Vibrant,
        ] {
            let tokens = tokens_after(&|s| s.now_playing = source);
            assert!(
                !seen.contains(&tokens),
                "{source:?} repeats an earlier scheme"
            );
            seen.push(tokens);
        }
    }

    #[test]
    fn an_unreadable_cover_keeps_the_base_colours_and_says_why() {
        let state = state(None);
        let payload = state
            .update(|inner| {
                inner.cover = Some(Cover {
                    bytes: b"not an image".to_vec(),
                    seeds: [None, None, None],
                });
                Ok(())
            })
            .unwrap();
        assert!(!payload.from_cover);
        assert!(payload.cover_error.is_some());
        assert_eq!(payload.seed, "#3e9e8f");
    }

    #[test]
    fn settings_survive_a_restart_and_bad_files_are_repaired() {
        let dir = std::env::temp_dir().join(format!("pp-theme-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let first = state(Some(&dir));
        first
            .update(|inner| {
                inner.settings.mode = ThemeMode::Black;
                inner.settings.palette = Palette::FruitSalad;
                inner.settings.seed = "#C24A6A".into();
                inner.settings.font = FontChoice::Inter;
                inner.settings = inner.settings.clone().sanitised();
                inner.save()
            })
            .unwrap();
        let second = state(Some(&dir));
        let settings = second.lock().settings.clone();
        assert_eq!(settings.mode, ThemeMode::Black);
        assert_eq!(settings.palette, Palette::FruitSalad);
        assert_eq!(settings.seed, "#c24a6a");
        assert_eq!(settings.font, FontChoice::Inter);

        fs::write(
            dir.join(SETTINGS_FILE),
            br#"{"seed":"red","radius":9,"mode":"dark"}"#,
        )
        .unwrap();
        let repaired = state(Some(&dir)).lock().settings.clone();
        assert_eq!(
            (repaired.seed.as_str(), repaired.radius, repaired.mode),
            ("#3e9e8f", 2.0, ThemeMode::Dark)
        );
        fs::write(dir.join(SETTINGS_FILE), b"{ nonsense").unwrap();
        assert_eq!(state(Some(&dir)).lock().settings, ThemeSettings::default());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saved_imported_scheme_falls_back_without_losing_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            br#"{"source":"theme","schemes":{"light":{},"dark":{}},"font":"inter"}"#,
        )
        .unwrap();
        let settings = state(Some(dir.path())).lock().settings.clone();
        assert_eq!(settings.source, ColourSource::default());
        assert_eq!(settings.font, FontChoice::Inter);
    }

    #[test]
    fn legacy_omarchy_source_migrates_and_switch_preserves_choices() {
        let old: ThemeSettings =
            serde_json::from_str(r#"{"source":"omarchy","palette":"vibrant"}"#).unwrap();
        let mut settings = old.sanitised();
        assert!(settings.match_omarchy);
        assert_eq!(settings.source, ColourSource::Custom);
        assert_eq!(settings.palette, Palette::Vibrant);
        settings.source = ColourSource::System;
        settings.match_omarchy = false;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: ThemeSettings = serde_json::from_str(&saved).unwrap();
        assert!(!restored.match_omarchy);
        assert_eq!(restored.source, ColourSource::System);
        assert_eq!(restored.palette, Palette::Vibrant);
    }

    #[test]
    fn omarchy_seed_and_system_mode_follow_palette() {
        let state = state(None);
        let payload = state
            .update(|inner| {
                inner.settings.match_omarchy = true;
                inner.settings.mode = ThemeMode::SystemLightDark;
                inner.settings.now_playing = NowPlayingSource::Disabled;
                inner.omarchy = Some(pp_desktop::OmarchyPalette {
                    accent: Some(0xff1e66f5),
                    background: Some(0xffeff1f5),
                    foreground: Some(0xff4c4f69),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap();
        assert_eq!((payload.seed.as_str(), payload.mode), ("#1e66f5", "light"));
        let payload = state
            .update(|inner| {
                inner.omarchy = Some(pp_desktop::OmarchyPalette {
                    accent: Some(0xff7aa2f7),
                    background: Some(0xff1a1b26),
                    foreground: Some(0xffa9b1d6),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap();
        assert_eq!((payload.seed.as_str(), payload.mode), ("#7aa2f7", "dark"));
        assert_eq!(
            serde_json::to_string(&ColourSource::Omarchy).unwrap(),
            "\"omarchy\""
        );
    }

    #[test]
    fn omarchy_real_shaped_palettes_map_and_preserve_text_contrast() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../pp-desktop/tests/omarchy");
        for (name, mode, background, accent) in [
            ("green", "dark", "#171e19", "#a3be8c"),
            ("catppuccin-latte", "light", "#eff1f5", "#1e66f5"),
            ("partial", "light", "#f8f8f8", "#3471a8"),
        ] {
            let palette = pp_desktop::read_omarchy_palette(&root.join(name)).unwrap();
            let state = state(None);
            let payload = state
                .update(|inner| {
                    inner.settings.match_omarchy = true;
                    inner.omarchy = Some(palette);
                    Ok(())
                })
                .unwrap();
            assert_eq!(payload.mode, mode, "{name}");
            assert_eq!(role(&payload, "surface"), background, "{name}");
            if [
                "surface",
                "surface-container-lowest",
                "surface-container-low",
                "surface-container",
                "surface-container-high",
                "surface-container-highest",
            ]
            .iter()
            .all(|bg| {
                ratio(
                    parse_hex(accent).unwrap(),
                    parse_hex(role(&payload, bg)).unwrap(),
                ) >= 4.5
            }) {
                assert_eq!(role(&payload, "primary"), accent, "{name}");
            }
            assert!(
                ratio(
                    parse_hex(role(&payload, "primary")).unwrap(),
                    parse_hex(background).unwrap()
                ) >= 4.5,
                "{name}: primary/surface"
            );
            for (ink, bg) in [
                ("on-surface", "surface"),
                ("on-surface-variant", "surface-container-high"),
                ("on-primary", "primary"),
                ("on-primary-container", "primary-container"),
                ("on-secondary", "secondary"),
                ("on-tertiary", "tertiary"),
                ("on-error", "error"),
            ] {
                assert!(
                    ratio(
                        parse_hex(role(&payload, ink)).unwrap(),
                        parse_hex(role(&payload, bg)).unwrap()
                    ) >= 4.5,
                    "{name}: {ink}/{bg}"
                );
            }
            if name == "green" {
                assert_eq!(role(&payload, "surface-container-lowest"), "#0c120d");
                assert_eq!(role(&payload, "surface-container-low"), "#121914");
                assert_eq!(role(&payload, "surface-container-high"), "#29372c");
                assert_eq!(role(&payload, "on-surface"), "#e4eee2");
                assert_eq!(role(&payload, "secondary"), "#81a1c1");
                assert_eq!(role(&payload, "tertiary"), "#b48ead");
                assert_ne!(role(&payload, "error"), "#a3be8c");
            }
            if name == "partial" {
                assert_eq!(role(&payload, "error"), "#bb2222");
            }
            let black = state
                .update(|inner| {
                    inner.settings.mode = ThemeMode::Black;
                    Ok(())
                })
                .unwrap();
            assert_eq!(role(&black, "surface"), "#000000");
            assert_eq!(role(&black, "surface-container-highest"), "#000000");
        }
    }

    #[test]
    fn incompatible_omarchy_surfaces_are_repaired_for_shared_text() {
        let state = state(None);
        let payload = state
            .update(|inner| {
                inner.settings.match_omarchy = true;
                inner.omarchy = Some(pp_desktop::OmarchyPalette {
                    mode: Some(pp_desktop::OmarchyMode::Dark),
                    background: Some(0xff101010),
                    foreground: Some(0xffffffff),
                    lighter_background: Some(0xffeeeeee),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap();
        for ink in ["on-surface", "on-surface-variant"] {
            for bg in [
                "surface",
                "surface-container",
                "surface-container-high",
                "surface-container-highest",
            ] {
                assert!(
                    ratio(
                        parse_hex(role(&payload, ink)).unwrap(),
                        parse_hex(role(&payload, bg)).unwrap()
                    ) >= 4.5,
                    "{ink}/{bg}"
                );
            }
        }
    }

    #[test]
    fn contrast_checks_report_wcag_ratios() {
        let payload = state(None).lock().payload();
        let text = payload
            .checks
            .iter()
            .find(|check| check.id == "text")
            .unwrap();
        assert!(text.pass && text.ratio > 12.0);
        assert!((luminance("#ffffff") - 1.0).abs() < 1e-9 && luminance("#000000") == 0.0);
    }
}
