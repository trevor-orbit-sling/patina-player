//! Bound allocations before deserialization, including documents encoded inside JSON strings.
use crate::{Error, Result};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_DEPTH: usize = 32;
const MAX_NODES: usize = 100_000;

#[derive(Default)]
pub(crate) struct Budget {
    bytes: usize,
    separators: usize,
}
impl Budget {
    pub fn parse(&mut self, bytes: &[u8], level: usize) -> Result<Value> {
        self.bytes += bytes.len();
        if bytes.len() > MAX_BYTES || self.bytes > MAX_BYTES * 4 {
            return Err(Error::invalid("style exceeds size limit"));
        }
        let mut depth = level;
        let mut quoted = false;
        let mut escaped = false;
        for &byte in bytes {
            if quoted {
                if escaped {
                    escaped = false;
                } else if byte == b'\\' {
                    escaped = true;
                } else if byte == b'"' {
                    quoted = false;
                }
            } else {
                match byte {
                    b'"' => quoted = true,
                    b'{' | b'[' => {
                        depth += 1;
                        if depth > MAX_DEPTH {
                            return Err(Error::invalid("style exceeds nesting limit"));
                        }
                        self.separators += 1;
                    }
                    b'}' | b']' => depth = depth.saturating_sub(1),
                    b',' => self.separators += 1,
                    _ => {}
                }
            }
        }
        if self.separators > MAX_NODES {
            return Err(Error::invalid("style exceeds item limit"));
        }
        Ok(serde_json::from_slice::<Unique>(bytes)?.0)
    }
}

// serde_json::Value normally discards earlier duplicate members. Reject ambiguous imports.
struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        de.deserialize_any(JsonVisitor).map(Self)
    }
}
struct JsonVisitor;
impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Value;
    fn expecting(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, v: bool) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_str<E>(self, v: &str) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E>(self, v: i64) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E>(self, v: f64) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(Unique(v)) = seq.next_element()? {
            items.push(v);
        }
        Ok(Value::Array(items))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
        let mut items = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if key.len() > 160 || key.chars().any(char::is_control) {
                return Err(de::Error::custom("invalid setting name"));
            }
            if items.contains_key(&key) {
                return Err(de::Error::custom("duplicate setting name"));
            }
            items.insert(key, map.next_value::<Unique>()?.0);
        }
        Ok(Value::Object(items))
    }
}

pub(crate) fn child(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

/// Text is an inert label. URI syntax, template expressions, CSS and markup are outside v1.
pub(crate) fn plain(s: &str) -> bool {
    s.len() <= 512
        && !s.to_ascii_lowercase().contains("www.")
        && s.chars().all(|c| {
            c.is_alphanumeric()
                || " -_.,!?'’&+#♡".contains(c)
                || (!c.is_ascii()
                    && !c.is_control()
                    && !c.is_whitespace()
                    && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        })
}
