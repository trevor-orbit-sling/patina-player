//! Read-only conversion. Source keys are JSON Pointers into the decoded document.
mod appearance;
mod display;
mod player;
use crate::{
    input::{Budget, MAX_DEPTH, child, plain},
    *,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Converted,
    Approximated,
    Skipped,
}
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub key: String,
    pub outcome: Outcome,
    pub detail: String,
}
#[derive(Debug, Serialize)]
pub struct Conversion {
    pub style: Style,
    pub report: Vec<Entry>,
}

#[derive(Clone)]
struct Node<'a> {
    v: &'a Value,
    path: String,
}
impl<'a> Node<'a> {
    fn at(&self, key: &str) -> Self {
        Self {
            v: &self.v[key],
            path: child(&self.path, key),
        }
    }
    fn sub(&self, keys: &str) -> Self {
        keys.split('/').fold(self.clone(), |n, k| n.at(k))
    }
    fn items(&self) -> impl Iterator<Item = Self> {
        self.v
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, v)| Self {
                v,
                path: format!("{}/{i}", self.path),
            })
    }
    fn read<T>(
        &self,
        r: &mut Report,
        note: &'static str,
        f: impl FnOnce(&Value) -> Option<T>,
    ) -> Option<T> {
        let v = f(self.v)?;
        r.mark(self, Outcome::Converted, note);
        Some(v)
    }
    fn approx<T>(
        &self,
        r: &mut Report,
        note: &'static str,
        f: impl FnOnce(&Value) -> Option<T>,
    ) -> Option<T> {
        let v = f(self.v)?;
        r.mark(self, Outcome::Approximated, note);
        Some(v)
    }
    fn flag(&self, r: &mut Report, note: &'static str) -> Option<bool> {
        self.read(r, note, Value::as_bool)
    }
    fn number(&self, r: &mut Report, note: &'static str, min: i32, max: i32) -> Option<i32> {
        let raw = self.v.as_i64()?;
        let bounded = raw.clamp(min.into(), max.into()) as i32;
        if raw == i64::from(bounded) {
            r.mark(self, Outcome::Converted, note);
        } else {
            r.mark(self, Outcome::Approximated, "clamped to desktop range");
        }
        Some(bounded)
    }
    fn text(&self, r: &mut Report, note: &'static str) -> Option<String> {
        self.read(r, note, |v| {
            v.as_str().filter(|s| plain(s)).map(str::to_owned)
        })
    }
}
#[derive(Default)]
struct Report(BTreeMap<String, (Outcome, &'static str)>);
impl Report {
    fn mark(&mut self, n: &Node, o: Outcome, note: &'static str) {
        self.0.insert(n.path.clone(), (o, note));
    }
    fn finish(&mut self, root: &Node) -> Result<Vec<Entry>> {
        let mut out = vec![];
        self.visit(root, &mut out, &mut 0)?;
        Ok(out)
    }
    fn visit(&mut self, n: &Node, out: &mut Vec<Entry>, size: &mut usize) -> Result<Outcome> {
        *size += n.path.len() + 96;
        if *size > 16 * 1024 * 1024 {
            return Err(Error::invalid("conversion report exceeds size limit"));
        }
        let mut summary = None;
        let mut visit_child = |child: Node| -> Result<()> {
            let status = self.visit(&child, out, size)?;
            summary = Some(match summary {
                None => status,
                Some(previous) if previous == status => status,
                _ => Outcome::Approximated,
            });
            Ok(())
        };
        if let Some(obj) = n.v.as_object() {
            for k in obj.keys() {
                visit_child(n.at(k))?;
            }
        } else {
            for item in n.items() {
                visit_child(item)?;
            }
        }
        let (outcome, detail) = self.0.remove(&n.path).unwrap_or(match summary {
            Some(Outcome::Converted) => (Outcome::Converted, "all child settings mapped"),
            Some(Outcome::Approximated) => (Outcome::Approximated, "see individual child settings"),
            _ => (
                Outcome::Skipped,
                "no desktop mapping for this setting or value",
            ),
        });
        if !n.path.is_empty() {
            out.push(Entry {
                key: n.path.clone(),
                outcome,
                detail: detail.into(),
            });
        }
        Ok(outcome)
    }
}
fn expand(v: &mut Value, b: &mut Budget, level: usize) -> Result<()> {
    if level > MAX_DEPTH {
        return Err(Error::invalid("encoded settings exceed nesting limit"));
    }
    if let Some(s) = v.as_str() {
        let s = s.trim();
        if (s.starts_with('{') && s[1..].trim_start().starts_with(['"', '}'])) || s.starts_with('[')
        {
            match b.parse(s.as_bytes(), level) {
                Ok(inner) => {
                    *v = inner;
                }
                // Decorative labels and old text templates can begin with a bracket.
                Err(Error::Json(e)) if e.is_syntax() || e.is_eof() => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }
    if let Some(obj) = v.as_object_mut() {
        for v in obj.values_mut() {
            expand(v, b, level + 1)?;
        }
    }
    if let Some(arr) = v.as_array_mut() {
        for v in arr {
            expand(v, b, level + 1)?;
        }
    }
    Ok(())
}

pub fn convert(bytes: &[u8]) -> Result<Conversion> {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        return Err(Error::IconPack);
    }
    let mut budget = Budget::default();
    let mut doc = budget.parse(bytes, 0)?;
    expand(&mut doc, &mut budget, 0)?;
    let root = Node {
        v: &doc,
        path: String::new(),
    };
    let mut r = Report::default();
    let name = root
        .at("name")
        .text(&mut r, "style name")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Error::invalid("expected a plain style name"))?;
    let metadata = Metadata {
        name,
        author: root.at("author").text(&mut r, "author"),
        licence: root.at("licence").text(&mut r, "licence"),
        source: Some("Symfonium".into()),
    };
    let sections = if doc.get("schemes").is_some() {
        Sections::Colors {
            theme: Theme {
                source: Some(Source::Theme),
                schemes: Some(Box::new(appearance::schemes(&root.at("schemes"), &mut r)?)),
                ..Theme::default()
            },
        }
    } else {
        let style = root.at("style");
        if !style.v.is_object() {
            return Err(Error::invalid("expected an encoded style object"));
        }
        let kind = root.at("type");
        let config = style.sub("i/now.playing.page.configuration");
        match kind.v.as_str() {
            Some("nowplaying") => Sections::NowPlaying {
                now_playing: player::player(&config, &mut r)?,
            },
            Some("application") => Sections::App {
                theme: appearance::theme(&style.at("a"), &mut r)?,
                now_playing: if config.v.is_null() {
                    NowPlaying::default()
                } else {
                    player::player(&config, &mut r)?
                },
                lists: display::lists(&style.at("d"), &mut r)?,
            },
            _ => {
                return Err(Error::invalid(
                    "expected a Symfonium colour, application or nowplaying style",
                ));
            }
        }
    };
    if doc.get("type").is_some() && doc.get("schemes").is_none() {
        r.mark(&root.at("type"), Outcome::Converted, "style kind");
    }
    let style = Style {
        format_version: 1,
        metadata,
        sections,
    };
    // Keep the converter and native file ingress on the same contract.
    export(&style)?;
    Ok(Conversion {
        style,
        report: r.finish(&root)?,
    })
}
