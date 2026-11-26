//! Per-client request diagnostics. Retain only a known operation label and timing.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct RequestActivity(Arc<Mutex<Window>>);

#[derive(Clone)]
pub struct RecentRequest {
    pub operation: &'static str,
    pub ok: bool,
    pub duration_ms: u64,
    pub age_secs: u64,
}

#[derive(Default)]
pub struct ActivitySnapshot {
    pub rows: Vec<RecentRequest>,
    pub requests: u64,
    pub errors: u64,
    pub average_ms: u64,
}

struct Bucket {
    second: u64,
    count: u64,
    errors: u64,
    total_ms: u64,
}
struct Window {
    start: Instant,
    rows: VecDeque<(u64, RecentRequest)>,
    totals: VecDeque<Bucket>,
}
impl Default for Window {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            rows: VecDeque::new(),
            totals: VecDeque::new(),
        }
    }
}
impl Window {
    fn expire(&mut self, now: u64) {
        while self.totals.front().is_some_and(|b| now - b.second >= 30) {
            self.totals.pop_front();
        }
        while self
            .rows
            .back()
            .is_some_and(|(second, _)| now - second >= 30)
        {
            self.rows.pop_back();
        }
    }
    fn record(&mut self, now: u64, operation: &'static str, ok: bool, ms: u64) {
        self.expire(now);
        if self.totals.back().is_none_or(|b| b.second != now) {
            self.totals.push_back(Bucket {
                second: now,
                count: 0,
                errors: 0,
                total_ms: 0,
            });
        }
        let b = self.totals.back_mut().expect("current second");
        b.count += 1;
        b.errors += u64::from(!ok);
        b.total_ms += ms;
        self.rows.truncate(19);
        self.rows.push_front((
            now,
            RecentRequest {
                operation,
                ok,
                duration_ms: ms,
                age_secs: 0,
            },
        ));
    }
}
impl RequestActivity {
    fn record(&self, operation: &'static str, ok: bool, duration: Duration) {
        let mut w = self.0.lock().unwrap();
        let now = w.start.elapsed().as_secs();
        w.record(now, operation, ok, duration.as_millis() as u64);
    }
    /// Media bytes are fetched by the audio range cache. Only its outcome crosses this boundary.
    pub fn record_stream(&self, ok: bool, duration: Duration) {
        self.record("Stream", ok, duration);
    }
    pub(crate) async fn observe<T>(
        &self,
        method: &'static str,
        request: impl Future<Output = crate::Result<T>>,
    ) -> crate::Result<T> {
        let start = Instant::now();
        let result = request.await;
        self.record(label(method), result.is_ok(), start.elapsed());
        result
    }
    pub fn snapshot(&self) -> ActivitySnapshot {
        let mut w = self.0.lock().unwrap();
        let now = w.start.elapsed().as_secs();
        w.expire(now);
        let requests = w.totals.iter().map(|b| b.count).sum();
        let total_ms: u64 = w.totals.iter().map(|b| b.total_ms).sum();
        ActivitySnapshot {
            requests,
            errors: w.totals.iter().map(|b| b.errors).sum(),
            average_ms: total_ms.checked_div(requests).unwrap_or(0),
            rows: w
                .rows
                .iter()
                .map(|(second, row)| RecentRequest {
                    age_secs: now - second,
                    ..row.clone()
                })
                .collect(),
        }
    }
}
fn label(method: &str) -> &'static str {
    match method {
        "ping" => "Check connection",
        "getOpenSubsonicExtensions" => "Server features",
        "getCoverArt" => "Cover art",
        "getAlbumList2" => "Sync albums",
        "getAlbum" => "Album tracks",
        "getArtist" => "Artist",
        "getArtists" | "getIndexes" => "Sync artists",
        "getSong" => "Track details",
        "getScanStatus" => "Scan status",
        "getLyrics" | "getLyricsBySongId" => "Lyrics",
        "getStarred2" => "Favourites",
        "star" => "Add favourite",
        "unstar" => "Remove favourite",
        "getGenres" => "Genres",
        "search3" => "Search library",
        "getPlaylist" => "Playlist tracks",
        "getPlaylists" => "Sync playlists",
        "getAlbumInfo2" => "Album information",
        "getArtistInfo2" => "Artist information",
        "getTopSongs" => "Top tracks",
        "getSimilarSongs2" => "Similar tracks",
        "getPlayQueue" => "Read queue",
        "savePlayQueue" => "Save queue",
        "scrobble" => "Report play",
        "stream" => "Stream",
        "getTranscodeDecision" => "Check conversion",
        _ => "Server request",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_rows_keep_full_window_totals_and_expire() {
        let activity = RequestActivity::default();
        for i in 0..25 {
            activity.record_stream(i != 24, Duration::from_millis(i));
        }
        let s = activity.snapshot();
        assert_eq!(
            (s.requests, s.errors, s.average_ms, s.rows.len()),
            (25, 1, 12, 20)
        );
        assert!(!s.rows[0].ok);
        assert_eq!(s.rows[0].duration_ms, 24);
        let mut w = activity.0.lock().unwrap();
        let last = w.totals.back().unwrap().second;
        w.expire(last + 30);
        assert!(w.rows.is_empty() && w.totals.is_empty());
        assert_eq!(label("unknown?apiKey=fixture"), "Server request");
    }
}
