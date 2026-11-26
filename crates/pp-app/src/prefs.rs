//! App preferences that are not about looks: start-up, closing, caches, ReplayGain, transcoding.
//! One JSON document (`prefs.json`) beside the other settings, replaced atomically on every change.
use crate::App;
use crate::{
    covers, player,
    server::{Failure, blocking},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GainMode {
    #[default]
    Off,
    Track,
    Album,
    Auto,
}

/// How a progress bar is drawn: the track's waveform, or a plain bar. Both seek the same way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgressStyle {
    #[default]
    Waveform,
    Bar,
}

/// How one server's audio is fetched. `format: None` is the original file, untouched.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Transcode {
    pub format: Option<String>,
    /// kbit/s. Only meaningful with a format.
    pub max_bit_rate: Option<u32>,
}

/// Preferences captured when a new shuffle starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShuffleFavour {
    #[default]
    Off,
    Starred,
    HighlyRated,
    RarelyPlayed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShuffleSettings {
    pub spread_artists: bool,
    pub spread_albums: bool,
    pub skip_duplicates: bool,
    pub endless: bool,
    /// Zero disables the recent-play filter.
    pub avoid_recent_days: u32,
    pub favour: ShuffleFavour,
    pub exclude_genres: Vec<String>,
    pub album_shuffle: bool,
}

impl Default for ShuffleSettings {
    fn default() -> Self {
        Self {
            spread_artists: true,
            spread_albums: true,
            skip_duplicates: true,
            endless: true,
            avoid_recent_days: 3,
            favour: ShuffleFavour::Off,
            exclude_genres: Vec::new(),
            album_shuffle: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Document {
    /// Put the last queue back, paused where it stopped, on start-up.
    pub restore_queue: bool,
    /// Closing the window while music plays hides it instead of quitting.
    pub close_to_background: bool,
    /// Megabytes of audio kept on disk for replay and seeking.
    pub audio_cache_mb: u32,
    pub gain_mode: GainMode,
    pub gain_preamp_db: f64,
    /// Applied to tracks with no ReplayGain tags, so they are not far louder than the rest.
    pub gain_fallback_db: f64,
    pub gain_prevent_clipping: bool,
    /// Per server id.
    pub transcode: BTreeMap<String, Transcode>,
    /// The transport bar's progress bar.
    pub progress_transport: ProgressStyle,
    pub progress_now_playing: ProgressStyle,
    pub shuffle: ShuffleSettings,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            restore_queue: true,
            close_to_background: false,
            audio_cache_mb: 1024,
            gain_mode: GainMode::Off,
            gain_preamp_db: 0.0,
            gain_fallback_db: 0.0,
            gain_prevent_clipping: true,
            transcode: BTreeMap::new(),
            progress_transport: ProgressStyle::Waveform,
            progress_now_playing: ProgressStyle::Waveform,
            shuffle: ShuffleSettings::default(),
        }
    }
}

const FORMATS: [&str; 4] = ["opus", "mp3", "aac", "flac"];

impl Document {
    fn checked(mut self) -> Result<Self, Failure> {
        if ![0, 1, 3, 7, 30].contains(&self.shuffle.avoid_recent_days) {
            return Err(Failure::new(
                "prefs",
                "Choose an offered recent-play period.",
            ));
        }
        let finite = self.gain_preamp_db.is_finite() && self.gain_fallback_db.is_finite();
        if !finite {
            return Err(Failure::new("prefs", "Gain values must be numbers."));
        }
        self.gain_preamp_db = self.gain_preamp_db.clamp(-15.0, 15.0);
        self.gain_fallback_db = self.gain_fallback_db.clamp(-15.0, 15.0);
        self.audio_cache_mb = self.audio_cache_mb.clamp(64, 65_536);
        for choice in self.transcode.values_mut() {
            match choice.format.as_deref() {
                None => choice.max_bit_rate = None,
                Some(format) if FORMATS.contains(&format) => {
                    choice.max_bit_rate = choice.max_bit_rate.map(|rate| rate.clamp(32, 1_411));
                }
                Some(_) => return Err(Failure::new("prefs", "That audio format is not offered.")),
            }
        }
        self.transcode.retain(|_, choice| choice.format.is_some());
        Ok(self)
    }

    /// Some progress bar shows a waveform, so tracks are analysed. With both plain, none is.
    pub(crate) fn wants_waveform(&self) -> bool {
        self.progress_transport == ProgressStyle::Waveform
            || self.progress_now_playing == ProgressStyle::Waveform
    }

    pub(crate) fn gain(&self) -> pp_audio::ReplayGainSettings {
        pp_audio::ReplayGainSettings {
            mode: match self.gain_mode {
                GainMode::Off => pp_audio::ReplayGainMode::Off,
                GainMode::Track => pp_audio::ReplayGainMode::Track,
                GainMode::Album => pp_audio::ReplayGainMode::Album,
                GainMode::Auto => pp_audio::ReplayGainMode::Auto,
            },
            preamp_db: self.gain_preamp_db,
            fallback_db: self.gain_fallback_db,
            prevent_clipping: self.gain_prevent_clipping,
        }
    }
}

pub(crate) struct Prefs {
    dir: PathBuf,
    document: Mutex<Document>,
    saving: tokio::sync::Mutex<()>,
}

impl Prefs {
    pub fn load(dir: &Path) -> Self {
        let document = std::fs::read(dir.join("prefs.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Document>(&bytes).ok())
            .and_then(|document| document.checked().ok())
            .unwrap_or_default();
        Self {
            dir: dir.to_owned(),
            document: Mutex::new(document),
            saving: tokio::sync::Mutex::new(()),
        }
    }

    pub fn get(&self) -> Document {
        self.document.lock().unwrap().clone()
    }

    pub fn transcode(&self, server: &str) -> Transcode {
        self.document
            .lock()
            .unwrap()
            .transcode
            .get(server)
            .cloned()
            .unwrap_or_default()
    }

    pub fn wants_waveform(&self) -> bool {
        self.document.lock().unwrap().wants_waveform()
    }

    pub fn close_to_background(&self) -> bool {
        self.document.lock().unwrap().close_to_background
    }
}

/// Send the saved ReplayGain settings, and whether waveforms are wanted at all, to the player. Called once at start-up and after each change.
pub(crate) fn apply_gain(app: &App) {
    let prefs = app.core.prefs.get();
    app.core.control.post(player::Intent::Gain(prefs.gain()));
    app.core
        .control
        .post(player::Intent::WaveformAnalysis(prefs.wants_waveform()));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheUsage {
    pub cover_files: u64,
    pub cover_bytes: u64,
    pub audio_bytes: u64,
    pub audio_limit_bytes: u64,
}

impl crate::PrefsApi<'_> {
    pub fn get(&self) -> Document {
        let state = &self.0.core.prefs;
        state.get()
    }

    pub async fn set(&self, document: Document) -> Result<Document, Failure> {
        let app = self.0;
        let next = document.checked()?;
        let state = &app.core.prefs;
        let _saving = state.saving.lock().await;
        let previous = state.get();
        let dir = state.dir.clone();
        let stored = next.clone();
        blocking(move || {
            let save = || -> std::io::Result<()> {
                let mut scratch = tempfile::NamedTempFile::new_in(&dir)?;
                serde_json::to_writer(&mut scratch, &stored)?;
                scratch.flush()?;
                scratch.persist(dir.join("prefs.json"))?;
                Ok(())
            };
            save().map_err(|_| Failure::new("prefs", "Could not save the settings."))
        })
        .await?;
        *state.document.lock().unwrap() = next.clone();
        if next.transcode != previous.transcode {
            let control = &app.core.control;
            for id in previous.transcode.keys().chain(
                next.transcode
                    .keys()
                    .filter(|id| !previous.transcode.contains_key(*id)),
            ) {
                if previous.transcode.get(id) != next.transcode.get(id) {
                    let choice = next.transcode.get(id).cloned().unwrap_or_default();
                    control
                        .request(player::Intent::Quality(id.clone(), choice))
                        .await?;
                }
            }
        }
        if next.gain() != previous.gain() || next.wants_waveform() != previous.wants_waveform() {
            apply_gain(app);
        }
        if next.audio_cache_mb != previous.audio_cache_mb {
            app.core
                .audio_cache
                .set_limit(u64::from(next.audio_cache_mb) * 1024 * 1024)
                .await?;
        }
        Ok(next)
    }

    pub async fn cache_usage(&self) -> Result<CacheUsage, Failure> {
        let app = self.0;
        let dir = app.core.covers.dir().to_owned();
        let (cover_files, cover_bytes) = blocking(move || Ok(covers::usage(&dir))).await?;
        Ok(CacheUsage {
            cover_files,
            cover_bytes,
            audio_bytes: app.core.audio_cache.usage().await?,
            audio_limit_bytes: u64::from(app.core.prefs.get().audio_cache_mb) * 1024 * 1024,
        })
    }

    /// Empty the caches. Covers: only files this app wrote, by their own naming, one folder deep.
    /// Audio: the cache trims itself to nothing through its own index, then gets its limit back.
    pub async fn cache_clear(&self) -> Result<CacheUsage, Failure> {
        let app = self.0;
        let dir = app.core.covers.dir().to_owned();
        blocking(move || {
            covers::clear(&dir);
            Ok(())
        })
        .await?;
        app.core.covers.clear_missing();
        let audio = &app.core.audio_cache;
        audio.set_limit(0).await?;
        audio
            .set_limit(u64::from(app.core.prefs.get().audio_cache_mb) * 1024 * 1024)
            .await?;
        self.cache_usage().await
    }
}

#[cfg(test)]
mod shuffle_tests {
    use super::*;

    #[test]
    fn shuffle_defaults_and_old_preferences_round_trip() {
        let old: Document = serde_json::from_str("{}").unwrap();
        assert_eq!(old.shuffle, ShuffleSettings::default());
        assert!(old.shuffle.spread_artists && old.shuffle.spread_albums);
        assert!(old.shuffle.skip_duplicates && old.shuffle.endless);
        assert_eq!(old.shuffle.avoid_recent_days, 3);
        assert_eq!(old.shuffle.favour, ShuffleFavour::Off);
        assert!(old.shuffle.exclude_genres.is_empty());
        assert!(!old.shuffle.album_shuffle);
        let mut changed = old;
        changed.shuffle.avoid_recent_days = 7;
        changed.shuffle.exclude_genres = vec!["Podcast".into()];
        let restored: Document =
            serde_json::from_slice(&serde_json::to_vec(&changed).unwrap()).unwrap();
        assert_eq!(restored, changed);
        changed.shuffle.avoid_recent_days = 2;
        assert!(changed.checked().is_err());
    }
}
