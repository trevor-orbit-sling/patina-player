use crate::{
    Error, Result, Sections, Source, Style,
    input::{Budget, child, plain},
};
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Debug, PartialEq, Serialize)]
pub struct Import {
    pub style: Style,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Warning {
    Unknown {
        path: String,
    },
    Clamped {
        path: String,
        from: Value,
        to: Value,
    },
}

static SCHEMA: LazyLock<Value> = LazyLock::new(|| crate::schema().to_value());

pub fn import(bytes: &[u8]) -> Result<Import> {
    let value = Budget::default().parse(bytes, 0)?;
    let result = validated(value)?;
    // JSON floats can grow during canonical serialization. A successful import must fit on export.
    if bytes.len() > crate::MAX_BYTES / 2
        && serde_json::to_vec(&result.style)?.len() > crate::MAX_BYTES
    {
        return Err(Error::invalid("canonical style exceeds size limit"));
    }
    Ok(result)
}
pub(crate) fn validated(mut value: Value) -> Result<Import> {
    if value["formatVersion"].as_u64() != Some(1) {
        return Err(Error::invalid("expected formatVersion 1"));
    }
    check_text(&value)?;
    let branch = SCHEMA["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["properties"]["kind"]["const"] == value["kind"])
        .ok_or_else(|| Error::invalid("unknown or missing style kind"))?;
    let mut warnings = vec![];
    let object = value
        .as_object_mut()
        .ok_or_else(|| Error::invalid("expected a style object"))?;
    for (key, v) in object.iter_mut() {
        let spec = SCHEMA["properties"]
            .get(key)
            .or_else(|| branch["properties"].get(key));
        if let Some(spec) = spec {
            normalize(v, spec, &child("", key), &mut warnings)?;
        } else if matches!(key.as_str(), "theme" | "nowPlaying" | "lists") {
            return Err(Error::invalid("section does not belong to style kind"));
        } else {
            warnings.push(Warning::Unknown {
                path: child("", key),
            });
        }
    }
    let style: Style = serde_json::from_value(value)?;
    if style.metadata.name.trim().is_empty() {
        return Err(Error::invalid("style name is empty"));
    }
    if let Sections::Colors { theme } | Sections::App { theme, .. } = &style.sections {
        if theme.source == Some(Source::Theme) && theme.schemes.is_none() {
            return Err(Error::invalid(
                "custom theme requires light and dark schemes",
            ));
        }
        if let Some(schemes) = &theme.schemes {
            for roles in [&schemes.light, &schemes.dark] {
                if !matches!(roles.tokens().len(), 49 | 53) {
                    return Err(Error::invalid(
                        "provide all four optional dim roles together",
                    ));
                }
            }
        }
    }
    Ok(Import { style, warnings })
}
fn check_text(v: &Value) -> Result<()> {
    match v {
        Value::String(s) if !plain(s) => {
            return Err(Error::invalid(
                "only plain label text and local font names are allowed",
            ));
        }
        Value::Object(o) => {
            for (k, v) in o {
                if !plain(k) {
                    return Err(Error::invalid("invalid setting name"));
                }
                check_text(v)?;
            }
        }
        Value::Array(a) => {
            for v in a {
                check_text(v)?;
            }
        }
        _ => (),
    }
    Ok(())
}
fn normalize(
    value: &mut Value,
    mut spec: &Value,
    path: &str,
    warnings: &mut Vec<Warning>,
) -> Result<()> {
    if value.is_null() {
        return Ok(());
    }
    if let Some(wrapped) = spec["anyOf"].as_array() {
        spec = &wrapped[0];
    }
    if let Some(reference) = spec["$ref"].as_str() {
        spec = SCHEMA.pointer(&reference[1..]).unwrap();
    }
    if spec.get("properties").is_some() && !value.is_object() {
        return Err(Error::invalid(format!("{path}: expected an object")));
    }
    if spec.get("pattern").is_some() && !value.as_str().is_some_and(valid_color) {
        return Err(Error::invalid(format!(
            "{path}: expected #RRGGBB or #AARRGGBB"
        )));
    }
    if let (Some(n), Some(low), Some(high)) = (
        value.as_number(),
        spec["minimum"].as_f64(),
        spec["maximum"].as_f64(),
    ) {
        if spec["format"] == "int32" && n.is_f64() {
            return Err(Error::invalid(format!("{path}: expected integer")));
        }
        let num = n.as_f64().unwrap();
        if num < low || num > high {
            let to = if num < low {
                &spec["minimum"]
            } else {
                &spec["maximum"]
            };
            warnings.push(Warning::Clamped {
                path: path.into(),
                from: value.clone(),
                to: to.clone(),
            });
            *value = to.clone();
        }
    }
    if let (Some(items), Some(item_schema)) = (value.as_array_mut(), spec.get("items")) {
        for (i, v) in items.iter_mut().enumerate() {
            normalize(v, item_schema, &format!("{path}/{i}"), warnings)?;
        }
    }
    if let (Some(fields), Some(properties)) = (value.as_object_mut(), spec.get("properties")) {
        let mut unknown = vec![];
        for (key, v) in fields.iter_mut() {
            let p = child(path, key);
            if let Some(prop) = properties.get(key) {
                normalize(v, prop, &p, warnings)?;
            } else {
                warnings.push(Warning::Unknown { path: p });
                unknown.push(key.clone());
            }
        }
        for key in unknown {
            fields.remove(&key);
        }
    }
    Ok(())
}
pub(crate) fn valid_color(s: &str) -> bool {
    matches!(s.len(), 7 | 9)
        && s.starts_with('#')
        && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}
pub fn export(style: &Style) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(style)?;
    let imported = import(&bytes)?;
    if !imported.warnings.is_empty() || imported.style != *style {
        return Err(Error::invalid("style contains out-of-range values"));
    }
    Ok(bytes)
}
