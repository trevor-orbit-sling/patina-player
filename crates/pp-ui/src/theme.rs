#![forbid(unsafe_code)]
use crate::{MaterialRoles, Theme, ThemeMode};
use color::{AlphaColor, Oklab, Srgb};
use pp_theme::{Error, Mode, Tokens};
use slint::Color;

// pp-theme returns CSS order, including #RRGGBBAA for imported fixed schemes.
fn parse(value: &str) -> Result<Color, Error> {
    let hex = value.strip_prefix('#').ok_or(Error::InvalidScheme)?;
    if !matches!(hex.len(), 6 | 8) {
        return Err(Error::InvalidScheme);
    }
    let number = u32::from_str_radix(hex, 16).map_err(|_| Error::InvalidScheme)?;
    let [r, g, b, a] = if hex.len() == 6 {
        (number << 8 | 255).to_be_bytes()
    } else {
        number.to_be_bytes()
    };
    Ok(Color::from_argb_u8(a, r, g, b))
}

fn mix(a: Color, b: Color, amount: f32) -> Color {
    let lab = |c: Color| {
        AlphaColor::<Srgb>::from_rgba8(c.red(), c.green(), c.blue(), c.alpha()).convert::<Oklab>()
    };
    let c = lab(a).lerp_rect(lab(b), amount).to_rgba8();
    Color::from_argb_u8(c.a, c.r, c.g, c.b)
}

/// Validate and assemble a complete replacement before mutating the live global.
pub fn material_roles(tokens: &Tokens) -> Result<MaterialRoles, Error> {
    let role = |name: &str| {
        parse(
            tokens
                .get(&format!("--md-sys-color-{name}"))
                .ok_or(Error::InvalidScheme)?,
        )
    };
    // Spec 2021 has no dim accents. Reset them when leaving a 2025 scheme.
    let dim = |name: &str| match tokens.get(&format!("--md-sys-color-{name}-dim")) {
        Some(value) => parse(value),
        None => role(name),
    };
    Ok(MaterialRoles {
        background: role("background")?,
        error: role("error")?,
        error_container: role("error-container")?,
        inverse_on_surface: role("inverse-on-surface")?,
        inverse_primary: role("inverse-primary")?,
        inverse_surface: role("inverse-surface")?,
        on_background: role("on-background")?,
        on_error: role("on-error")?,
        on_error_container: role("on-error-container")?,
        on_primary: role("on-primary")?,
        on_primary_container: role("on-primary-container")?,
        on_primary_fixed: role("on-primary-fixed")?,
        on_primary_fixed_variant: role("on-primary-fixed-variant")?,
        on_secondary: role("on-secondary")?,
        on_secondary_container: role("on-secondary-container")?,
        on_secondary_fixed: role("on-secondary-fixed")?,
        on_secondary_fixed_variant: role("on-secondary-fixed-variant")?,
        on_surface: role("on-surface")?,
        on_surface_variant: role("on-surface-variant")?,
        on_tertiary: role("on-tertiary")?,
        on_tertiary_container: role("on-tertiary-container")?,
        on_tertiary_fixed: role("on-tertiary-fixed")?,
        on_tertiary_fixed_variant: role("on-tertiary-fixed-variant")?,
        outline: role("outline")?,
        outline_variant: role("outline-variant")?,
        primary: role("primary")?,
        primary_container: role("primary-container")?,
        primary_fixed: role("primary-fixed")?,
        primary_fixed_dim: role("primary-fixed-dim")?,
        scrim: role("scrim")?,
        secondary: role("secondary")?,
        secondary_container: role("secondary-container")?,
        secondary_fixed: role("secondary-fixed")?,
        secondary_fixed_dim: role("secondary-fixed-dim")?,
        shadow: role("shadow")?,
        surface: role("surface")?,
        surface_bright: role("surface-bright")?,
        surface_container: role("surface-container")?,
        surface_container_high: role("surface-container-high")?,
        surface_container_highest: role("surface-container-highest")?,
        surface_container_low: role("surface-container-low")?,
        surface_container_lowest: role("surface-container-lowest")?,
        surface_dim: role("surface-dim")?,
        surface_tint: role("surface-tint")?,
        surface_variant: role("surface-variant")?,
        tertiary: role("tertiary")?,
        tertiary_container: role("tertiary-container")?,
        tertiary_fixed: role("tertiary-fixed")?,
        tertiary_fixed_dim: role("tertiary-fixed-dim")?,
        primary_dim: dim("primary")?,
        secondary_dim: dim("secondary")?,
        tertiary_dim: dim("tertiary")?,
        error_dim: dim("error")?,
        hover_primary: mix(role("primary")?, role("on-primary")?, 0.12),
        hover_tonal: mix(
            role("secondary-container")?,
            role("on-secondary-container")?,
            0.10,
        ),
        ink_disabled: mix(role("surface")?, role("on-surface")?, 0.40),
    })
}

/// Blend the complete role set. Enumerating the fields makes a new role a compile-time
/// error here until its transition has also been defined.
pub fn blend_roles(start: &MaterialRoles, end: &MaterialRoles, fraction: f32) -> MaterialRoles {
    macro_rules! blend {
        ($($field:ident),+ $(,)?) => {
            MaterialRoles { $($field: end.$field.mix(&start.$field, fraction)),+ }
        };
    }
    blend!(
        background,
        error,
        error_container,
        inverse_on_surface,
        inverse_primary,
        inverse_surface,
        on_background,
        on_error,
        on_error_container,
        on_primary,
        on_primary_container,
        on_primary_fixed,
        on_primary_fixed_variant,
        on_secondary,
        on_secondary_container,
        on_secondary_fixed,
        on_secondary_fixed_variant,
        on_surface,
        on_surface_variant,
        on_tertiary,
        on_tertiary_container,
        on_tertiary_fixed,
        on_tertiary_fixed_variant,
        outline,
        outline_variant,
        primary,
        primary_container,
        primary_fixed,
        primary_fixed_dim,
        scrim,
        secondary,
        secondary_container,
        secondary_fixed,
        secondary_fixed_dim,
        shadow,
        surface,
        surface_bright,
        surface_container,
        surface_container_high,
        surface_container_highest,
        surface_container_low,
        surface_container_lowest,
        surface_dim,
        surface_tint,
        surface_variant,
        tertiary,
        tertiary_container,
        tertiary_fixed,
        tertiary_fixed_dim,
        primary_dim,
        secondary_dim,
        tertiary_dim,
        error_dim,
        hover_primary,
        hover_tonal,
        ink_disabled
    )
}

pub fn apply_theme(global: &Theme<'_>, tokens: &Tokens, mode: Mode) -> Result<(), Error> {
    global.set_roles(material_roles(tokens)?);
    global.set_mode(match mode {
        Mode::Dark => ThemeMode::Dark,
        Mode::Black => ThemeMode::Black,
        Mode::Light => ThemeMode::Light,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_theme::{Contrast, Spec, Variant, generate};

    #[test]
    fn switches_between_specs_and_preserves_alpha() {
        for spec in [Spec::V2021, Spec::V2025] {
            for mode in [Mode::Dark, Mode::Black, Mode::Light] {
                let mut tokens = generate(
                    0xff3e9e8f,
                    Variant::TonalSpot,
                    spec,
                    Contrast::Default,
                    mode,
                )
                .unwrap();
                if mode == Mode::Black {
                    assert_eq!(
                        material_roles(&tokens).unwrap().surface,
                        Color::from_rgb_u8(0, 0, 0)
                    );
                }
                tokens.insert("--md-sys-color-primary".into(), "#11223344".into());
                let palette = material_roles(&tokens).unwrap();
                assert_eq!(palette.primary, Color::from_argb_u8(0x44, 0x11, 0x22, 0x33));
                if spec == Spec::V2021 {
                    assert_eq!(palette.primary_dim, palette.primary);
                } else {
                    assert_eq!(
                        palette.primary_dim,
                        parse(&tokens["--md-sys-color-primary-dim"]).unwrap()
                    );
                }
                tokens.remove("--md-sys-color-outline-variant");
                assert!(material_roles(&tokens).is_err());
            }
        }
    }
}

#[test]
fn master_tokens_are_present_in_the_native_theme() {
    let css = include_str!("../../../design/src/tokens.css");
    let native = include_str!("../ui/theme.slint");
    for decl in css.lines().map(str::trim) {
        if let Some((key, _)) = decl.split_once(':')
            && let Some(name) = key
                .strip_prefix("--pp-")
                .or_else(|| key.strip_prefix("--md-sys-color-"))
        {
            assert!(
                native.lines().any(|line| {
                    let declaration = line.trim().split([':', ';']).next().unwrap_or("");
                    declaration == name || declaration.ends_with(&format!(" {name}"))
                }),
                "missing native token {key}"
            );
        }
    }
}
