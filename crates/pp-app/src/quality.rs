//! What a server can really convert to, and what a track's own file is.
//!
//! The Subsonic API has no list of formats. `stream` takes any `format` and any `maxBitRate`, and a
//! server asked for a format it has no converter for sends something else without saying so. So the
//! app asks once per server for a few bytes in each format and reads what came back.
use crate::{
    library::tracks_for_queue,
    server::{Failure, blocking},
};
use serde::Serialize;
use std::{collections::HashMap, sync::Mutex};

/// In the order the picker shows them.
const FORMATS: [&str; 3] = ["opus", "mp3", "aac"];
pub(crate) const LOSSLESS: [&str; 9] = [
    "flac", "alac", "wav", "aif", "aiff", "dsf", "dff", "ape", "wv",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub format: &'static str,
    pub available: bool,
    /// Why not, in words for the picker. `None` when available.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offers {
    pub formats: Vec<Offer>,
    /// The file type of the track the check was made with, for example "flac".
    pub checked_with: Option<String>,
}

/// Answers kept for the life of the app, by server id.
#[derive(Default)]
pub(crate) struct Probes(Mutex<HashMap<String, Offers>>);

/// The audio format a stream's first bytes belong to.
fn sniff(head: &[u8]) -> Option<&'static str> {
    let has = |needle: &[u8]| head.windows(needle.len()).any(|window| window == needle);
    match head {
        [b'O', b'g', b'g', b'S', ..] if has(b"OpusHead") => Some("opus"),
        [b'O', b'g', b'g', b'S', ..] if has(b"vorbis") => Some("vorbis"),
        [b'O', b'g', b'g', b'S', ..] if has(b"FLAC") => Some("flac"),
        [b'f', b'L', b'a', b'C', ..] => Some("flac"),
        [b'R', b'I', b'F', b'F', ..] => Some("wav"),
        [b'I', b'D', b'3', ..] => Some("mp3"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("aac"),
        // ADTS: twelve sync bits, then a layer field that is always 00. MPEG audio's layer is never 00.
        [0xFF, second, ..] if second & 0xF6 == 0xF0 => Some("aac"),
        [0xFF, second, ..] if second & 0xE0 == 0xE0 => Some("mp3"),
        _ => None,
    }
}

fn display(format: &str) -> &'static str {
    match format {
        "opus" => "Opus",
        "mp3" => "MP3",
        "aac" => "AAC",
        "flac" => "FLAC",
        "vorbis" => "Ogg Vorbis",
        "wav" => "WAV",
        _ => "another format",
    }
}

fn judge(format: &'static str, head: Result<Vec<u8>, pp_subsonic::Error>) -> Offer {
    let reason = match head.as_deref().map(sniff) {
        Ok(Some(sent)) if sent == format => None,
        Ok(Some(sent)) => Some(format!(
            "The server has no {} converter set up. It sent {} instead.",
            display(format),
            display(sent)
        )),
        Ok(None) => Some(format!(
            "The server did not send audio when asked for {}.",
            display(format)
        )),
        Err(_) => Some("The server did not answer the check.".into()),
    };
    Offer {
        format,
        available: reason.is_none(),
        reason,
    }
}

/// The file on the server, as its own tags describe it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub suffix: Option<String>,
    pub bit_depth: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_rate_kbps: Option<i64>,
    pub channels: Option<i64>,
    pub lossless: bool,
}

impl crate::PlayerApi<'_> {
    /// Which formats the active server really converts to. Checked once per server, then remembered
    /// until the app closes or `refresh` asks again. `None` for a server that is not the one in use:
    /// only the active server has a connection to ask.
    pub async fn quality_formats(
        &self,
        server_id: String,
        refresh: bool,
    ) -> Result<Option<Offers>, Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        if accounts.is_local() || accounts.id().as_deref() != Some(&server_id) {
            return Ok(None);
        }
        let probes = &app.core.probes;
        if !refresh && let Some(known) = probes.0.lock().unwrap().get(&server_id) {
            return Ok(Some(known.clone()));
        }
        let (id, client) = accounts.client().await?;
        let search = app.clone();
        let account = id.clone();
        // A lossless file if there is one: asking for MP3 from an MP3 proves nothing.
        let sample = blocking(move || {
            let db = search.core.mirror.open()?;
            let mut stmt = db.prepare(&format!(
                "SELECT i.id, lower(json_extract(i.data,'$.suffix')) FROM items i
             WHERE i.server=?1 AND i.kind='track'
             ORDER BY lower(json_extract(i.data,'$.suffix')) IN ({}) DESC LIMIT 1",
                LOSSLESS.map(|suffix| format!("'{suffix}'")).join(",")
            ))?;
            let mut rows = stmt.query([&account])?;
            Ok(match rows.next()? {
                Some(row) => Some((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
                None => None,
            })
        })
        .await?;
        let Some((track, suffix)) = sample else {
            return Err(Failure::new(
                "quality",
                "There is no track to check with yet. Sync the library first.",
            ));
        };
        let (opus, mp3, aac) = tokio::join!(
            client.stream_head(&track, "opus", 64),
            client.stream_head(&track, "mp3", 64),
            client.stream_head(&track, "aac", 64),
        );
        let formats: Vec<Offer> = FORMATS
            .into_iter()
            .zip([opus, mp3, aac])
            .map(|(format, head)| judge(format, head))
            .collect();
        let offers = Offers {
            formats,
            checked_with: suffix,
        };
        // A check that reached nothing is not an answer worth keeping.
        if offers.formats.iter().any(|offer| offer.available) {
            probes.0.lock().unwrap().insert(id, offers.clone());
        }
        Ok(Some(offers))
    }

    pub async fn quality_source(&self, track_id: String) -> Result<Option<Source>, Failure> {
        let app = self.0;
        let Some(server) = app.core.accounts.id() else {
            return Ok(None);
        };
        let app = app.clone();
        blocking(move || {
            let db = app.core.mirror.open()?;
            let found = tracks_for_queue(&db, &server, vec![track_id])?
                .pop()
                .flatten();
            Ok(found.map(|(_, raw)| {
                let suffix = raw
                    .suffix
                    .map(|suffix| suffix.to_lowercase())
                    .filter(|suffix| !suffix.is_empty());
                let positive = |value: Option<i64>| value.filter(|value| *value > 0);
                Source {
                    lossless: suffix
                        .as_deref()
                        .is_some_and(|suffix| LOSSLESS.contains(&suffix)),
                    suffix,
                    bit_depth: positive(raw.bit_depth),
                    sample_rate: positive(raw.sampling_rate),
                    bit_rate_kbps: positive(raw.bit_rate),
                    channels: positive(raw.channel_count),
                }
            }))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_the_formats_a_server_sends() {
        let mut opus = b"OggS\0\x02\0\0\0\0\0\0\0\0".to_vec();
        opus.extend_from_slice(b"..............OpusHead");
        assert_eq!(sniff(&opus), Some("opus"));
        assert_eq!(sniff(b"ID3\x04\0\0\0\0\x01\x5b"), Some("mp3"));
        assert_eq!(sniff(&[0xFF, 0xFB, 0x90, 0x64]), Some("mp3"));
        assert_eq!(sniff(&[0xFF, 0xF1, 0x50, 0x40]), Some("aac"));
        assert_eq!(sniff(&[0xFF, 0xF9, 0x50, 0x40]), Some("aac"));
        assert_eq!(sniff(b"\0\0\0\x20ftypM4A "), Some("aac"));
        assert_eq!(sniff(b"fLaC\0\0\0\x22"), Some("flac"));
        assert_eq!(sniff(b"<?xml version"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn a_different_format_is_reported_with_its_name() {
        let mut opus = b"OggS".to_vec();
        opus.extend_from_slice(b"OpusHead");
        let offer = judge("aac", Ok(opus.clone()));
        assert!(!offer.available);
        assert_eq!(
            offer.reason.as_deref(),
            Some("The server has no AAC converter set up. It sent Opus instead.")
        );
        assert_eq!(judge("opus", Ok(opus)).reason, None);
        assert!(!judge("mp3", Ok(b"{\"subsonic-response\"".to_vec())).available);
        assert!(!judge("mp3", Err(pp_subsonic::Error::Unreachable)).available);
    }
}
