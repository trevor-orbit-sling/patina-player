//! Material colour schemes and deterministic cover-art seed extraction.
#![forbid(unsafe_code)]

use image::{ImageFormat, ImageReader, imageops::FilterType};
use material_colors::{
    color::Rgb,
    dynamic_color::{Platform, SpecVersion},
    hct::Hct,
    quantize::{Quantizer, QuantizerCelebi},
    scheme::{Scheme, variant::*},
    score::Score,
};
use std::{collections::BTreeMap, fmt};

/// All roles keyed by their CSS custom property name, in lexical order.
pub type Tokens = BTreeMap<String, String>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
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
impl Variant {
    pub const ALL: [Self; 9] = [
        Self::TonalSpot,
        Self::Neutral,
        Self::Vibrant,
        Self::Expressive,
        Self::Rainbow,
        Self::FruitSalad,
        Self::Monochrome,
        Self::Fidelity,
        Self::Content,
    ];
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spec {
    V2021,
    V2025,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
    Black,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contrast {
    VeryLow,
    Low,
    Default,
    High,
    VeryHigh,
}
impl Contrast {
    fn value(self) -> f64 {
        match self {
            Self::VeryLow => -1.0,
            Self::Low => -0.5,
            Self::Default => 0.0,
            Self::High => 0.5,
            Self::VeryHigh => 1.0,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extraction {
    Material,
    Dominant,
    Vibrant,
}
#[derive(Debug)]
pub enum Error {
    Image(image::ImageError),
    UnsupportedImage,
    NoOpaquePixels,
    InvalidScheme,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}
impl From<image::ImageError> for Error {
    fn from(e: image::ImageError) -> Self {
        Self::Image(e)
    }
}

/// Generate Material 2021 or 2025 roles for the phone platform.
pub fn generate(
    seed: u32,
    variant: Variant,
    spec: Spec,
    contrast: Contrast,
    mode: Mode,
) -> Result<Tokens, Error> {
    let version = match spec {
        Spec::V2021 => SpecVersion::Spec2021,
        Spec::V2025 => SpecVersion::Spec2025,
    };
    let hct: Hct = Rgb::from_u32(seed).into();
    let dark = mode != Mode::Light;
    let c = Some(contrast.value());
    let dynamic = match variant {
        Variant::TonalSpot => {
            SchemeTonalSpot::with_spec(hct, dark, c, version, Platform::Phone).scheme
        }
        Variant::Neutral => SchemeNeutral::with_spec(hct, dark, c, version, Platform::Phone).scheme,
        Variant::Vibrant => SchemeVibrant::with_spec(hct, dark, c, version, Platform::Phone).scheme,
        Variant::Expressive => {
            SchemeExpressive::with_spec(hct, dark, c, version, Platform::Phone).scheme
        }
        Variant::Rainbow => SchemeRainbow::with_spec(hct, dark, c, version, Platform::Phone).scheme,
        Variant::FruitSalad => {
            SchemeFruitSalad::with_spec(hct, dark, c, version, Platform::Phone).scheme
        }
        Variant::Monochrome => {
            SchemeMonochrome::with_spec(hct, dark, c, version, Platform::Phone).scheme
        }
        Variant::Fidelity => {
            SchemeFidelity::with_spec(hct, dark, c, version, Platform::Phone).scheme
        }
        Variant::Content => SchemeContent::with_spec(hct, dark, c, version, Platform::Phone).scheme,
    };
    let extra = if dynamic.spec_version == SpecVersion::Spec2025 {
        vec![
            ("primary-dim", dynamic.primary_dim()),
            ("secondary-dim", dynamic.secondary_dim()),
            ("tertiary-dim", dynamic.tertiary_dim()),
            ("error-dim", dynamic.error_dim()),
        ]
    } else {
        Vec::new()
    };
    let scheme = Scheme::from(dynamic);
    let mut tokens: Tokens = scheme
        .into_iter()
        .map(|(name, color)| {
            (
                format!("--md-sys-color-{}", name.replace('_', "-")),
                format!("#{}", color.as_hex()),
            )
        })
        .collect();
    for (name, color) in extra {
        tokens.insert(
            format!("--md-sys-color-{name}"),
            format!("#{}", color.as_hex()),
        );
    }
    if mode == Mode::Black {
        apply_black(&mut tokens);
    }
    Ok(tokens)
}

/// Validate a complete fixed scheme. Values are CSS #RRGGBB or #AARRGGBB.
pub fn fixed_scheme(tokens: Tokens, mode: Mode) -> Result<Tokens, Error> {
    let reference = generate(
        0xff6750a4,
        Variant::TonalSpot,
        Spec::V2021,
        Contrast::Default,
        Mode::Light,
    )?;
    let extra = ["primary-dim", "secondary-dim", "tertiary-dim", "error-dim"]
        .map(|name| format!("--md-sys-color-{name}"));
    if !(tokens.len() == reference.len()
        || (tokens.len() == reference.len() + extra.len()
            && extra.iter().all(|k| tokens.contains_key(k))))
        || reference.keys().any(|k| !tokens.contains_key(k))
        || tokens.values().any(|v| {
            let b = v.as_bytes();
            !matches!(b.len(), 7 | 9) || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit)
        })
    {
        return Err(Error::InvalidScheme);
    }
    let mut tokens = tokens;
    // Imported eight-digit values use Symfonium's #AARRGGBB; CSS uses #RRGGBBAA.
    for value in tokens.values_mut() {
        if value.len() == 9 {
            *value = format!("#{}{}", &value[3..], &value[1..3]);
        }
    }
    if mode == Mode::Black {
        apply_black(&mut tokens);
    }
    Ok(tokens)
}
fn apply_black(tokens: &mut Tokens) {
    for (name, value) in [
        ("background", "#000000"),
        ("surface", "#000000"),
        ("surface-dim", "#000000"),
        ("surface-container-lowest", "#000000"),
        ("surface-container-low", "#080808"),
        ("surface-container", "#101010"),
        ("surface-container-high", "#181818"),
        ("surface-container-highest", "#202020"),
        ("surface-bright", "#282828"),
    ] {
        tokens.insert(format!("--md-sys-color-{name}"), value.into());
    }
}
/// Keep the base background/surface family and associated foregrounds while using new accents.
pub fn ignore_surfaces(base: &Tokens, accents: &mut Tokens) {
    for name in [
        "background",
        "on-background",
        "surface",
        "surface-dim",
        "surface-bright",
        "surface-variant",
        "on-surface",
        "on-surface-variant",
        "surface-container-lowest",
        "surface-container-low",
        "surface-container",
        "surface-container-high",
        "surface-container-highest",
        "inverse-surface",
        "inverse-on-surface",
        "outline",
        "outline-variant",
        "shadow",
        "scrim",
    ] {
        let key = format!("--md-sys-color-{name}");
        if let Some(value) = base.get(&key) {
            accents.insert(key, value.clone());
        }
    }
}
/// Render a complete CSS rule with stable ordering.
pub fn css(tokens: &Tokens) -> String {
    let mut out = String::from(":root {\n");
    for (key, value) in tokens {
        out.push_str(&format!("  {key}: {value};\n"));
    }
    out.push_str("}\n");
    out
}

/// Decode JPEG, PNG or WebP; sample at most 64x64 before Celebi quantization.
/// Transparent pixels are ignored. Dominant selects the largest cluster; Vibrant selects
/// the most chromatic sufficiently populated cluster. These are documented approximations,
/// since Symfonium's exact extraction algorithm is not available in the research.
pub fn extract(bytes: &[u8], method: Extraction) -> Result<u32, Error> {
    let format = image::guess_format(bytes)?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    ) {
        return Err(Error::UnsupportedImage);
    }
    let reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let image = reader
        .decode()?
        .resize(64, 64, FilterType::Triangle)
        .to_rgba8();
    let pixels: Vec<Rgb> = image
        .pixels()
        .filter(|p| p[3] >= 128)
        .map(|p| Rgb::new(p[0], p[1], p[2]))
        .collect();
    if pixels.is_empty() {
        return Err(Error::NoOpaquePixels);
    }
    let colors = QuantizerCelebi::quantize(&pixels, 64).color_to_count;
    let chosen = match method {
        Extraction::Material => Score::score(&colors, Some(1), None, None)[0],
        Extraction::Dominant => {
            *colors
                .iter()
                .max_by_key(|(c, n)| (**n, **c))
                .expect("nonempty quantization")
                .0
        }
        Extraction::Vibrant => {
            let threshold = (pixels.len() as u32 / 100).max(1);
            *colors
                .iter()
                .filter(|(_, n)| **n >= threshold)
                .max_by(|(a, na), (b, nb)| {
                    let ca = {
                        let h: Hct = (**a).into();
                        h.get_chroma()
                    };
                    let cb = {
                        let h: Hct = (**b).into();
                        h.get_chroma()
                    };
                    ca.total_cmp(&cb).then(na.cmp(nb)).then(a.cmp(b))
                })
                .or_else(|| colors.iter().max_by_key(|(c, n)| (**n, **c)))
                .expect("nonempty quantization")
                .0
        }
    };
    Ok(u32::from_be_bytes([
        255,
        chosen.red,
        chosen.green,
        chosen.blue,
    ]))
}
