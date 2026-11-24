use symphonia::core::meta::{RawTag, RawValue};

#[derive(Debug, PartialEq)]
pub enum EmbeddedLyrics {
    Text(String),
    Synced(Vec<(u64, String)>),
}

pub(crate) fn from_tag(tag: &RawTag, rate: u32) -> Option<EmbeddedLyrics> {
    if tag.key.eq_ignore_ascii_case("SYLT") {
        if let RawValue::Binary(bytes) = &tag.value {
            return parse_sylt(bytes, rate).map(EmbeddedLyrics::Synced);
        }
    } else if ["USLT", "LYRICS", "UNSYNCEDLYRICS"]
        .iter()
        .any(|key| tag.key.eq_ignore_ascii_case(key))
        && let RawValue::String(text) = &tag.value
        && !text.trim().is_empty()
    {
        return Some(EmbeddedLyrics::Text(text.to_string()));
    }
    None
}

fn parse_sylt(bytes: &[u8], rate: u32) -> Option<Vec<(u64, String)>> {
    let &[encoding, _, _, _, units, _, ref rest @ ..] = bytes else {
        return None;
    };
    let mut encoding = Encoding::new(encoding)?;
    let (_, mut rest) = encoding.take_text(rest)?;
    let mut lines = Vec::new();
    while !rest.is_empty() {
        let (line, next) = encoding.take_text(rest)?;
        let (timestamp, tail) = next.split_first_chunk::<4>()?;
        let timestamp = u64::from(u32::from_be_bytes(*timestamp));
        let ms = match units {
            1 if rate != 0 => {
                timestamp * if rate >= 32_000 { 1152 } else { 576 } * 1000 / u64::from(rate)
            }
            2 => timestamp,
            _ => return None,
        };
        lines.push((ms, line));
        rest = tail;
    }
    (!lines.is_empty()).then_some(lines)
}

enum Encoding {
    Latin1,
    Utf8,
    Utf16 { little: bool },
}

impl Encoding {
    fn new(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Latin1),
            1 | 2 => Some(Self::Utf16 { little: false }),
            3 => Some(Self::Utf8),
            _ => None,
        }
    }

    fn take_text<'a>(&mut self, data: &'a [u8]) -> Option<(String, &'a [u8])> {
        match self {
            Self::Latin1 | Self::Utf8 => {
                let end = data.iter().position(|&byte| byte == 0)?;
                let text = if matches!(self, Self::Latin1) {
                    data[..end].iter().copied().map(char::from).collect()
                } else {
                    String::from_utf8_lossy(&data[..end]).into_owned()
                };
                Some((text, &data[end + 1..]))
            }
            Self::Utf16 { little } => {
                let (data, endian) = match data {
                    [0xff, 0xfe, rest @ ..] => (rest, true),
                    [0xfe, 0xff, rest @ ..] => (rest, false),
                    _ => (data, *little),
                };
                *little = endian;
                let chunks = data.as_chunks::<2>().0;
                let end = chunks.iter().position(|pair| *pair == [0, 0])?;
                let units = chunks[..end].iter().copied().map(|pair| {
                    if endian {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                });
                let text = char::decode_utf16(units)
                    .map(|ch| ch.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                Some((text, &data[(end + 1) * 2..]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sylt_milliseconds_and_utf16_with_inherited_byte_order() {
        let frame = [
            b"\x01eng\x02\x01\xff\xfe\0\0".as_slice(),
            b"\xe9\0\0\0",
            &1250_u32.to_be_bytes(),
            b"a\0\0\0",
            &2500_u32.to_be_bytes(),
        ]
        .concat();
        assert_eq!(
            parse_sylt(&frame, 44_100),
            Some(vec![(1250, "é".into()), (2500, "a".into())])
        );
        assert!(parse_sylt(&frame[..frame.len() - 1], 44_100).is_none());
    }

    #[test]
    fn recognises_unsynchronised_tags() {
        for key in ["USLT", "Lyrics", "UNSYNCEDLYRICS"] {
            assert_eq!(
                from_tag(&RawTag::new(key, "Some lyrics"), 48_000),
                Some(EmbeddedLyrics::Text("Some lyrics".into()))
            );
        }
    }
}
