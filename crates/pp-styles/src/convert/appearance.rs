use super::*;
use crate::import::valid_color;
use serde_json::Map;
use std::sync::LazyLock;

static ROLES: LazyLock<Value> = LazyLock::new(|| schema().to_value()["$defs"]["Roles"].clone());
pub(super) fn schemes(n: &Node, r: &mut Report) -> Result<Schemes> {
    Ok(Schemes {
        light: roles(&n.at("light"), r, pp_theme::Mode::Light)?,
        dark: roles(&n.at("dark"), r, pp_theme::Mode::Dark)?,
    })
}
fn roles(n: &Node, r: &mut Report, mode: pp_theme::Mode) -> Result<Roles> {
    let obj =
        n.v.as_object()
            .ok_or_else(|| Error::invalid(format!("{}: expected a colour scheme", n.path)))?;
    let mut values = Map::new();
    for (key, value) in obj {
        if ROLES["properties"].get(key).is_none() {
            continue;
        }
        let field = n.at(key);
        let color = value
            .as_str()
            .filter(|s| valid_color(s))
            .ok_or_else(|| Error::invalid(format!("{}: invalid colour", field.path)))?;
        values.insert(key.clone(), color.into());
        r.mark(&field, Outcome::Converted, "exact fixed Material role");
    }
    if !ROLES["required"]
        .as_array()
        .unwrap()
        .iter()
        .all(|k| values.contains_key(k.as_str().unwrap()))
    {
        let primary = values
            .get("primary")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::invalid("incomplete colour scheme requires primary"))?;
        let rgb = u32::from_str_radix(&primary[primary.len() - 6..], 16).unwrap() | 0xff000000;
        let fallback = pp_theme::generate(
            rgb,
            pp_theme::Variant::TonalSpot,
            pp_theme::Spec::V2021,
            pp_theme::Contrast::Default,
            mode,
        )
        .map_err(|_| Error::invalid("could not complete legacy Material scheme"))?;
        for (key, color) in fallback {
            let mut parts = key.trim_start_matches("--md-sys-color-").split('-');
            let mut role = parts.next().unwrap().to_owned();
            for part in parts {
                let mut letters = part.chars();
                role.extend(letters.next().unwrap().to_uppercase());
                role.push_str(letters.as_str());
            }
            values.entry(role).or_insert(color.into());
        }
        r.mark(
            n,
            Outcome::Approximated,
            "missing newer roles generated from primary; supplied roles preserved",
        );
    }
    Ok(serde_json::from_value(Value::Object(values))?)
}
pub(super) fn seed(v: &Value) -> Option<Color> {
    let value = if let Some(s) = v.as_str() {
        if valid_color(s) {
            return Some(Color(s.into()));
        }
        s.parse::<i64>().ok()?
    } else {
        v.as_i64()?
    };
    if !(i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(&value) {
        return None;
    }
    let argb = value as u32;
    Some(Color(if argb >> 24 == 255 {
        format!("#{:06x}", argb & 0xffffff)
    } else {
        format!("#{argb:08x}")
    }))
}

fn bundled_font(name: &str) -> Option<&'static str> {
    let normalized: String = name
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    Some(match normalized.as_str() {
        "inter" => "inter",
        "robotoflex" | "roboto" | "sans" | "sansserif" => "roboto-flex",
        "opensans" => "open-sans",
        "lato" => "lato",
        "montserrat" => "montserrat",
        "poppins" => "poppins",
        "sourcesans" | "sourcesans3" => "source-sans-3",
        "notosans" => "noto-sans",
        "ibmplexsans" => "ibm-plex-sans",
        "manrope" => "manrope",
        "dmsans" => "dm-sans",
        "worksans" => "work-sans",
        "nunito" => "nunito",
        "figtree" => "figtree",
        "outfit" => "outfit",
        "plusjakartasans" => "plus-jakarta-sans",
        "lexend" => "lexend",
        "lora" | "serif" => "lora",
        "merriweather" => "merriweather",
        "jetbrainsmono" | "monospace" | "mono" => "jetbrains-mono",
        "system" | "default" | "systemdefault" => "system",
        _ => return None,
    })
}

pub(super) fn theme(n: &Node, r: &mut Report) -> Result<Theme> {
    if !n.v.is_null() && !n.v.is_object() {
        return Err(Error::invalid("expected appearance settings object"));
    }
    let mut t = Theme {
        mode: n.at("dark.mode").read(r, "theme mode", |v| {
            Some(match v.as_str()? {
                "auto" => Mode::SystemLightDark,
                "on" | "dark" => Mode::Dark,
                "off" | "light" => Mode::Light,
                "black" => Mode::Black,
                "auto_black" => Mode::SystemLightBlack,
                _ => return None,
            })
        }),
        source: n.at("theme.color.source").read(r, "colour source", |v| {
            Some(match v.as_str()? {
                "system" => Source::System,
                "custom" => Source::Custom,
                "theme" | "custom.theme" => Source::Theme,
                _ => return None,
            })
        }),
        seed: n.at("theme.color.seed").read(r, "ARGB seed", seed),
        palette: n
            .at("theme.color.palette")
            .read(r, "Material palette", |v| {
                Some(match v.as_str()? {
                    "TonalSpot" => Palette::TonalSpot,
                    "Neutral" => Palette::Neutral,
                    "Vibrant" => Palette::Vibrant,
                    "Expressive" => Palette::Expressive,
                    "Rainbow" => Palette::Rainbow,
                    "FruitSalad" => Palette::FruitSalad,
                    "Monochrome" => Palette::Monochrome,
                    "Fidelity" => Palette::Fidelity,
                    "Content" => Palette::Content,
                    _ => return None,
                })
            }),
        contrast: n.at("theme.color.contrast").read(r, "contrast", |v| {
            Some(match v.as_str()? {
                "very.low" => Contrast::VeryLow,
                "low" => Contrast::Low,
                "normal" | "default" => Contrast::Default,
                "high" => Contrast::High,
                "very.high" => Contrast::VeryHigh,
                _ => return None,
            })
        }),
        instant: n
            .at("disable.color.animations")
            .flag(r, "instant colour updates"),
        ignore_surfaces: n
            .at("theme.color.np.surface")
            .flag(r, "ignore background and surfaces"),
        ..Default::default()
    };
    let spec = n.at("theme.color.spec");
    t.spec = match spec.v.as_str() {
        Some("SPEC_2026") => spec.approx(
            r,
            "2026 spec uses the nearest supported spec (2025)",
            |_| Some(Spec::V2025),
        ),
        _ => spec.read(r, "Material spec", |v| match v.as_str()? {
            "SPEC_2021" => Some(Spec::V2021),
            "SPEC_2025" => Some(Spec::V2025),
            _ => None,
        }),
    };
    let playing = n.at("theme.color.now.playing.style");
    t.now_playing = if playing.v == "automatic" {
        playing.approx(
            r,
            "automatic artwork colour uses Material extraction",
            |_| Some(PlayingSource::Material),
        )
    } else {
        playing.read(r, "now playing colour source", |v| {
            Some(match v.as_str()? {
                "disabled" => PlayingSource::Disabled,
                "material" => PlayingSource::Material,
                "theme" | "theme_mode" => PlayingSource::ThemeMode,
                "dominant" => PlayingSource::Dominant,
                "vibrant" => PlayingSource::Vibrant,
                _ => return None,
            })
        })
    };
    let custom = n.at("custom.material.theme");
    if custom.v.is_object() {
        t.schemes = Some(Box::new(schemes(&custom.at("schemes"), r)?));
    }
    let typography = n.at("typography");
    let family = n.at("typography.custom");
    if typography.v == "Custom" {
        t.font = family.text(r, "local font family");
        if t.font.is_some() {
            if let Some(font) = t.font.as_deref().and_then(bundled_font) {
                t.font = Some(font.into());
                r.mark(
                    &typography,
                    Outcome::Converted,
                    "custom font matched to a bundled family",
                );
                r.mark(
                    &family,
                    Outcome::Converted,
                    "matched the closest bundled local font",
                );
            } else {
                r.mark(&typography, Outcome::Converted, "custom system font family");
            }
        }
    } else if typography.v.is_string() {
        t.font = typography.approx(
            r,
            "Android font preset mapped to the closest bundled font",
            |v| Some(bundled_font(v.as_str()?).unwrap_or("system").into()),
        );
        if family.v.is_string() {
            r.mark(&family, Outcome::Skipped, "inactive custom font");
        }
    }
    let radius = n.at("theme.corner.size.custom");
    if !radius.v.is_null() {
        t.radius = radius.approx(
            r,
            "corner size in dp relative to a 16dp desktop corner",
            |v| Some((v.as_f64()? / 16.).clamp(0., 2.)),
        );
    } else {
        t.radius = n.at("theme.corner.size").approx(
            r,
            "Android radius preset scaled to desktop multiplier",
            |v| Some((v.as_f64()? / 3.).clamp(0., 2.)),
        );
    }
    let eink = n.at("theme.color.eink.inverted");
    if eink.v.is_boolean() {
        r.mark(
            &eink,
            Outcome::Skipped,
            "desktop has no e-ink inversion mode",
        );
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::bundled_font;

    #[test]
    fn maps_typography_names_to_bundled_families() {
        assert_eq!(bundled_font("Roboto"), Some("roboto-flex"));
        assert_eq!(bundled_font("Source Sans 3"), Some("source-sans-3"));
        assert_eq!(bundled_font("Monospace"), Some("jetbrains-mono"));
        assert_eq!(bundled_font("Some Local Family"), None);
    }
}
