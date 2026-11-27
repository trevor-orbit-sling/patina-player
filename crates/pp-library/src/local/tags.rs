use super::{Stamp, identity};
use lofty::{
    config::ParseOptions,
    file::{AudioFile, TaggedFile, TaggedFileExt},
    picture::{Picture, PictureType},
    probe::Probe,
    tag::{Accessor, ItemKey},
};
use pp_subsonic::{ArtistRef, Named, ReplayGain, Track};
use serde::{Deserialize, Serialize};
use std::{fs::Metadata, path::Path};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(super) fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "flac" | "mp3" | "opus" | "ogg" | "oga" | "wav" | "aiff" | "aif" | "m4a" | "aac"
            )
        })
}

pub(super) fn is_cover(path: &Path) -> bool {
    path.file_stem()
        .and_then(|part| part.to_str())
        .is_some_and(|stem| {
            ["cover", "folder", "front"]
                .iter()
                .any(|name| stem.eq_ignore_ascii_case(name))
        })
        && path
            .extension()
            .and_then(|part| part.to_str())
            .is_some_and(|ext| {
                ["jpg", "png", "webp"]
                    .iter()
                    .any(|name| ext.eq_ignore_ascii_case(name))
            })
}

pub(super) fn read(path: &Path, properties: bool) -> Option<TaggedFile> {
    Probe::open(path)
        .ok()?
        .guess_file_type()
        .ok()?
        .options(ParseOptions::new().read_properties(properties))
        .read()
        .ok()
}

pub(super) fn picture(tags: &TaggedFile) -> Option<&Picture> {
    let pictures = || {
        tags.primary_tag()
            .into_iter()
            .chain(tags.tags())
            .flat_map(|tag| tag.pictures())
    };
    pictures()
        .find(|art| art.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures().next())
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct TaggedTrack {
    pub track: Track,
    pub release_id: Option<String>,
    pub artist_mbid: Option<String>,
    pub album_artist_mbid: Option<String>,
}

pub(super) fn track(
    path: &Path,
    tagged: &TaggedFile,
    metadata: &Metadata,
    stamp: Stamp,
) -> TaggedTrack {
    let string = |key| {
        tagged
            .primary_tag()
            .into_iter()
            .chain(tagged.tags())
            .filter_map(|tag| tag.get_string(key))
            .map(str::trim)
            .find(|value| !value.is_empty())
    };
    let owned = |key| string(key).map(str::to_owned);
    let title = owned(ItemKey::TrackTitle)
        .or_else(|| {
            path.file_stem()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Untitled track".into());
    let performer = string(ItemKey::TrackArtist).unwrap_or("Unknown artist");
    let album_artist = string(ItemKey::AlbumArtist).unwrap_or(performer);
    let artist_ref = |name: &str| ArtistRef {
        id: identity("artist", &[crate::fold(name).as_bytes()]),
        name: name.into(),
    };
    let artist = artist_ref(performer);
    let album_ref = artist_ref(album_artist);
    let release_id = owned(ItemKey::MusicBrainzReleaseId);
    let album_name = string(ItemKey::AlbumTitle);
    let album_id = match album_name {
        Some(name) => identity(
            "album",
            &[album_ref.id.as_bytes(), crate::fold(name).as_bytes()],
        ),
        None => identity(
            "untitled",
            &[
                album_ref.id.as_bytes(),
                path.parent().unwrap_or(path).as_os_str().as_encoded_bytes(),
            ],
        ),
    };
    let number = |disc| {
        tagged
            .primary_tag()
            .into_iter()
            .chain(tagged.tags())
            .find_map(|tag| if disc { tag.disk() } else { tag.track() })
            .map(i64::from)
    };
    let year = [ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate]
        .into_iter()
        .find_map(|key| string(key)?.get(..4)?.parse::<i64>().ok());
    let gain = |key| {
        string(key)?
            .split_whitespace()
            .next()?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
    };
    let replay_gain = ReplayGain {
        track_gain: gain(ItemKey::ReplayGainTrackGain),
        track_peak: gain(ItemKey::ReplayGainTrackPeak),
        album_gain: gain(ItemKey::ReplayGainAlbumGain),
        album_peak: gain(ItemKey::ReplayGainAlbumPeak),
        ..ReplayGain::default()
    };
    let props = tagged.properties();
    let genre = owned(ItemKey::Genre);
    let created = metadata
        .created()
        .or_else(|_| metadata.modified())
        .ok()
        .and_then(|value| OffsetDateTime::from(value).format(&Rfc3339).ok());
    TaggedTrack {
        track: Track {
            id: identity("track", &[path.as_os_str().as_encoded_bytes()]),
            title,
            artist: Some(artist.name.clone()),
            artist_id: Some(artist.id.clone()),
            artists: vec![artist],
            album: Some(album_name.unwrap_or("Unknown album").into()),
            album_id: Some(album_id),
            display_album_artist: Some(album_ref.name.clone()),
            album_artists: vec![album_ref],
            display_composer: owned(ItemKey::Composer),
            track: number(false),
            disc_number: number(true),
            year,
            genres: genre
                .clone()
                .map(|name| vec![Named { name }])
                .unwrap_or_default(),
            genre,
            duration: Some(props.duration().as_millis().div_ceil(1000).max(1) as i64),
            bit_rate: props.audio_bitrate().map(i64::from),
            sampling_rate: props.sample_rate().map(i64::from),
            bit_depth: props.bit_depth().map(i64::from),
            channel_count: props.channels().map(i64::from),
            suffix: path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase),
            size: Some(stamp.size),
            replay_gain: (replay_gain != ReplayGain::default()).then_some(replay_gain),
            music_brainz_id: owned(ItemKey::MusicBrainzRecordingId)
                .or_else(|| owned(ItemKey::MusicBrainzTrackId)),
            created,
            ..Track::default()
        },
        release_id,
        artist_mbid: owned(ItemKey::MusicBrainzArtistId),
        album_artist_mbid: owned(ItemKey::MusicBrainzReleaseArtistId),
    }
}
