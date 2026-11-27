use crate::{
    player::original_stream,
    server::{Failure, blocking},
};
use pp_audio::EmbeddedLyrics;
use pp_library::local::{SOURCE_ID, read_small};
use pp_subsonic::{LyricLine, Lyrics};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackLyrics {
    pub lines: Vec<LyricLine>,
    pub synced: bool,
    pub offset_ms: i64,
    pub adjustment_ms: i64,
    pub source: &'static str,
}

impl TrackLyrics {
    fn plain(text: &str, source: &'static str) -> Option<Self> {
        Self::from_lines(
            text.lines()
                .map(|value| LyricLine {
                    start: None,
                    value: value.into(),
                })
                .collect(),
            false,
            0,
            source,
        )
    }

    fn from_lines(
        mut lines: Vec<LyricLine>,
        synced: bool,
        offset_ms: i64,
        source: &'static str,
    ) -> Option<Self> {
        if !lines.iter().any(|line| !line.value.trim().is_empty()) {
            return None;
        }
        let synced = synced && lines.iter().all(|line| line.start.is_some());
        if synced {
            lines.sort_by_key(|line| line.start);
        }
        Some(Self {
            lines,
            synced,
            offset_ms,
            adjustment_ms: 0,
            source,
        })
    }

    fn server(list: Vec<Lyrics>) -> Option<Self> {
        list.into_iter()
            .filter_map(|entry| {
                Self::from_lines(
                    entry.line,
                    entry.synced,
                    entry.offset.unwrap_or_default(),
                    "structured",
                )
            })
            .max_by_key(|entry| entry.synced)
    }

    fn embedded(lyrics: EmbeddedLyrics) -> Option<Self> {
        match lyrics {
            EmbeddedLyrics::Text(text) => {
                parse_lrc(&text).or_else(|| Self::plain(&text, "embedded"))
            }
            EmbeddedLyrics::Synced(lines) => Self::from_lines(
                lines
                    .into_iter()
                    .map(|(start, value)| LyricLine {
                        start: Some(start as i64),
                        value,
                    })
                    .collect(),
                true,
                0,
                "embedded",
            ),
        }
    }
}

fn parse_lrc(text: &str) -> Option<TrackLyrics> {
    let mut offset = 0;
    let mut lines = Vec::new();
    for row in text.lines() {
        let mut row = row.trim();
        let mut starts = Vec::new();
        while let Some((tag, tail)) = row.strip_prefix('[').and_then(|row| row.split_once(']')) {
            if let Some(value) = tag
                .strip_prefix("offset:")
                .and_then(|value| value.trim().parse::<i64>().ok())
            {
                offset = value;
            }
            let Some(ms) = lrc_timestamp(tag) else { break };
            starts.push(ms);
            row = tail;
        }
        lines.extend(starts.into_iter().map(|start| LyricLine {
            start: Some(start),
            value: row.trim().into(),
        }));
    }
    TrackLyrics::from_lines(lines, true, offset, "embedded")
}

fn lrc_timestamp(tag: &str) -> Option<i64> {
    let (minutes, rest) = tag.split_once(':')?;
    let (seconds, fraction) = rest.split_once('.').unwrap_or((rest, ""));
    let min = minutes.parse::<u32>().ok()?;
    let sec = seconds.parse::<u32>().ok()?;
    if sec >= 60 || fraction.len() > 3 {
        return None;
    }
    let frac = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u32>().ok()? * 10_u32.pow(3 - fraction.len() as u32)
    };
    Some(i64::from(min) * 60_000 + i64::from(sec) * 1000 + i64::from(frac))
}

fn offset_key(server: &str, track: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(server);
    hash.update([0]);
    hash.update(track);
    format!("lyrics.offset.{:x}", hash.finalize())
}

fn saved_offset(value: Option<&Value>) -> i64 {
    value
        .and_then(Value::as_i64)
        .unwrap_or_default()
        .clamp(-60_000, 60_000)
}

impl crate::LyricsApi<'_> {
    pub async fn get(&self, queue_id: String) -> Result<Option<TrackLyrics>, Failure> {
        let app = self.0;
        let state = app.core.control.view().borrow().state.clone();
        let Some(row) = state.current.filter(|row| row.queue_id == queue_id) else {
            return Ok(None);
        };
        self.for_track(&row.track).await
    }

    pub(crate) async fn for_track(
        &self,
        track: &crate::library::Track,
    ) -> Result<Option<TrackLyrics>, Failure> {
        let app = self.0;
        let accounts = &app.core.accounts;
        if accounts.is_local() {
            let mirror = accounts.library.clone();
            let id = track.id.clone();
            let mut result = blocking(move || {
                let Some(file) = mirror.reader()?.local_file(&id)? else {
                    return Ok(None);
                };
                let source = pp_audio::LocalFile::new(&file.path);
                let embedded = pp_audio::embedded_lyrics(&source)
                    .ok()
                    .flatten()
                    .and_then(TrackLyrics::embedded);
                if embedded.is_some() {
                    return Ok(embedded);
                }
                let result = read_small(&file.path.with_extension("lrc"), 1024 * 1024)?
                    .and_then(|data| String::from_utf8(data).ok())
                    .and_then(|text| {
                        let text = text.trim_start_matches('\u{feff}');
                        parse_lrc(text).or_else(|| TrackLyrics::plain(text, "lrc"))
                    })
                    .map(|mut lyrics| {
                        lyrics.source = "lrc";
                        lyrics
                    });
                Ok(result)
            })
            .await?;
            if let Some(lyrics) = &mut result {
                lyrics.adjustment_ms = saved_offset(
                    app.core
                        .settings
                        .get(&offset_key(SOURCE_ID, &track.id))
                        .as_ref(),
                );
            }
            return Ok(result);
        }
        let (server, client) = accounts.client().await?;
        let mut result = None;
        if accounts.supports(&server, "songLyrics")
            && let Ok(list) = client.get_lyrics_by_song_id(&track.id).await
        {
            result = TrackLyrics::server(list);
        }
        if result.as_ref().is_none_or(|lyrics| !lyrics.synced)
            && let Ok(Some(text)) = client.get_lyrics(&track.artist, &track.title).await
        {
            result = TrackLyrics::plain(&text, "legacy").or(result);
        }
        if result.is_none() {
            let original = client.get_song(&track.id).await?;
            let cache = &app.core.audio_cache;
            let activity = client.activity();
            let source = cache
                .get()
                .await?
                .source(original_stream(&server, &client, &original))
                .observe_requests(move |ok, elapsed| activity.record_stream(ok, elapsed));
            result = blocking(move || {
                let lyrics = pp_audio::embedded_lyrics(&source).map_err(|_| {
                    Failure::new("lyrics", "Could not read the original file’s lyrics.")
                })?;
                Ok(lyrics.and_then(TrackLyrics::embedded))
            })
            .await?;
        }
        if let Some(lyrics) = &mut result {
            lyrics.adjustment_ms = saved_offset(
                app.core
                    .settings
                    .get(&offset_key(&server, &track.id))
                    .as_ref(),
            );
        }
        Ok(result)
    }

    pub async fn adjust(&self, queue_id: String, delta_ms: i64) -> Result<i64, Failure> {
        let app = self.0;
        if !matches!(delta_ms, -500 | 500) {
            return Err(Failure::new("lyrics", "Choose a half-second adjustment."));
        }
        let server = app
            .core
            .accounts
            .id()
            .ok_or_else(|| Failure::new("lyrics", "The server is unavailable."))?;
        let state = app.core.control.view().borrow().state.clone();
        let row = state
            .current
            .filter(|row| row.queue_id == queue_id)
            .ok_or_else(|| Failure::new("lyrics", "The playing track has changed."))?;
        let settings = app.core.settings.clone();
        blocking(move || {
            let key = offset_key(&server, &row.track.id);
            let offset = settings.update(key, |value| {
                Value::from((saved_offset(value) + delta_ms).clamp(-60_000, 60_000))
            })?;
            Ok(saved_offset(Some(&offset)))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_lrc_sorts_repeated_cues_and_keeps_the_source_offset() {
        let lyrics =
            parse_lrc("[offset:+150]\n[00:02.5][00:01.25]Second\n[00:00.001]First").unwrap();
        assert_eq!(lyrics.offset_ms, 150);
        assert_eq!(
            lyrics
                .lines
                .iter()
                .map(|line| line.start.unwrap())
                .collect::<Vec<_>>(),
            [1, 1250, 2500]
        );
        assert!(parse_lrc("Plain text").is_none());
    }
}
