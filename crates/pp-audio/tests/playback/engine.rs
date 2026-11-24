use std::path::Path;
use std::time::Duration;

use pp_audio::{
    AudioSpec, LocalFile, Player, PlayerEvent, PlayerState, QueueItem, Repeat, ReplayGain,
    ReplayGainMode, ReplayGainSettings, ScrobbleSettings, Shuffle,
};

use super::{CHANNELS, RATE, WAV_SCALE, ffmpeg, wait_for_buffer, write_wav};

fn item(path: &Path, artist: &str, album: &str) -> QueueItem {
    let mut item = QueueItem::new(LocalFile::new(path));
    item.artist = Some(artist.to_owned());
    item.album = Some(album.to_owned());
    item
}

fn spec() -> AudioSpec {
    AudioSpec {
        rate: RATE,
        channels: CHANNELS,
    }
}

fn fixture(path: &Path, frames: usize, amp: f32) {
    write_wav(
        path,
        RATE,
        &vec![(amp * WAV_SCALE) as i32; frames * CHANNELS],
    );
}

#[test]
fn play_now_next_insert_move_remove_clear_preserve_queue_ids_and_play_next_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.wav");
    fixture(&path, 512, 0.25);
    let (mut player, mut output) = Player::new(spec(), 1024).unwrap();
    let events = player.events();
    let new = || item(&path, "Artist", "Album");

    let old = player.add(new());
    let ids = player.play_now([new(), new()]);
    let next = player.play_next([new(), new()]);
    let another = player.play_next([new(), new()]);
    assert!(player.remove(another[1]));
    let later = player.play_next([new()])[0];
    let tail = player.add(new());
    let inserted = player.insert(2, new());
    assert_eq!(
        player.queue().tracks,
        [
            ids[0], next[0], inserted, next[1], another[0], later, ids[1], tail
        ]
    );
    assert!(player.move_track(2, 7));
    assert!(player.remove(ids[1]));
    assert!(!player.remove(old));
    assert_eq!(
        player.queue().tracks,
        [ids[0], next[0], next[1], another[0], later, tail, inserted]
    );

    wait_for_buffer(&mut player, 1024);
    let mut block = [0.0; 256 * CHANNELS];
    assert_eq!(output.render(&mut block), 256);
    assert_eq!(player.position().unwrap().track, ids[0]);
    assert!(player.remove(ids[0]));
    output.render(&mut block);
    wait_for_buffer(&mut player, 1024);
    assert_eq!(output.render(&mut block), 256);
    assert_eq!(player.position().unwrap().track, next[0]);

    player.clear();
    assert!(player.queue().tracks.is_empty());
    assert_eq!(player.queue().current, None);
    assert_eq!(output.render(&mut block), 0);
    let observed: Vec<_> = events.try_iter().collect();
    assert!(observed.contains(&PlayerEvent::State(PlayerState::Idle)));
    assert!(
        observed.iter().any(
            |event| matches!(event, PlayerEvent::QueueChanged(queue) if queue.tracks.is_empty())
        )
    );
}

#[test]
fn smart_shuffle_avoids_same_artist_and_restores_original_order() {
    let (mut player, _) = Player::new(spec(), 128).unwrap();
    let path = Path::new("only-queue-metadata.wav");
    let artists = ["A", "A", "A", "B", "B", "B", "C", "C"];
    let original = player.play_now(artists.map(|artist| item(path, artist, "album")));
    player.set_shuffle(Shuffle::AvoidSameArtist);
    let shuffled = player.queue();
    assert_eq!(shuffled.current, Some(original[0]));
    assert_eq!(shuffled.tracks[0], original[0]);
    assert!(
        shuffled
            .tracks
            .windows(2)
            .all(|pair| artists[pair[0]] != artists[pair[1]])
    );
    player.set_shuffle(Shuffle::Off);
    assert_eq!(player.queue().tracks, original);
    player.set_shuffle(Shuffle::Random);
    let mut ids = player.queue().tracks;
    ids.sort_unstable();
    assert_eq!(ids, original);
    player.set_shuffle(Shuffle::Off);
    assert_eq!(player.queue().tracks, original);
}

#[test]
fn repeat_all_and_one_emit_one_start_and_played_per_rendered_occurrence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.wav");
    fixture(&path, 128, 0.25);
    for repeat in [Repeat::Off, Repeat::One, Repeat::All] {
        let (mut player, mut output) = Player::new(spec(), 512).unwrap();
        let events = player.events();
        let ids = player.play_now([item(&path, "A", "X"), item(&path, "B", "Y")]);
        player.set_repeat(repeat);
        wait_for_buffer(&mut player, 512);
        let mut buffer = [0.0; 512 * CHANNELS];
        let count = output.render(&mut buffer);
        player.poll();
        let events: Vec<_> = events.try_iter().collect();
        let starts: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                PlayerEvent::NowPlaying(id) => Some(*id),
                _ => None,
            })
            .collect();
        let played: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                PlayerEvent::Played(id) => Some(*id),
                _ => None,
            })
            .collect();
        let expected = match repeat {
            Repeat::Off => ids.clone(),
            Repeat::One => vec![ids[0]; 4],
            Repeat::All => [ids.clone(), ids].concat(),
        };
        assert_eq!(count, expected.len() * 128);
        assert_eq!(starts, expected);
        assert_eq!(played, expected);
    }
}

#[test]
fn reordered_prefilled_pcm_is_invalidated_at_the_rendered_position() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["first", "second", "third"].map(|name| dir.path().join(format!("{name}.wav")));
    for (i, path) in paths.iter().enumerate() {
        fixture(path, 256, (i + 1) as f32 / 8.0);
    }
    let (mut player, mut output) = Player::new(spec(), 1024).unwrap();
    let ids = player.play_now(
        paths
            .each_ref()
            .map(|path| QueueItem::new(LocalFile::new(path))),
    );
    wait_for_buffer(&mut player, 1024);
    assert_eq!(player.buffered_frames(), 768);
    let mut opening = [0.0; 128 * CHANNELS];
    assert_eq!(output.render(&mut opening), 128);
    assert!(player.move_track(2, 1));
    assert_eq!(player.queue().tracks, [ids[0], ids[2], ids[1]]);
    // The remaining space can hold the next buffer, even though stale frames still occupy the ring.
    player.pump().unwrap();
    let mut first_after_edit = [0.0; 128 * CHANNELS];
    assert_eq!(output.render(&mut first_after_edit), 128);
    assert!(first_after_edit.iter().all(|&value| value == 0.125));
    assert_eq!(player.position().unwrap().frame, 256);
    wait_for_buffer(&mut player, 1024);
    let mut reordered = [0.0; 512 * CHANNELS];
    assert_eq!(output.render(&mut reordered), 512);
    assert!(reordered[..512].iter().all(|&value| value == 0.375));
    assert!(reordered[512..].iter().all(|&value| value == 0.25));
}

#[test]
fn pause_mute_volume_and_scrobble_use_rendered_samples() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.wav");
    fixture(&path, RATE as usize * 2, 0.5);
    let (mut player, mut output) = Player::new(spec(), 2048).unwrap();
    let events = player.events();
    let id = player.enqueue(LocalFile::new(path));
    player.set_scrobble(ScrobbleSettings {
        fraction: 0.5,
        max_time: Duration::from_millis(25),
    });
    wait_for_buffer(&mut player, 2048);
    assert!(
        !events
            .try_iter()
            .any(|event| event == PlayerEvent::NowPlaying(id))
    );
    player.set_volume(0.5);
    let mut pcm = [f32::NAN; 512 * CHANNELS];
    assert_eq!(output.render(&mut pcm), 512);
    assert!(pcm.iter().all(|&sample| sample == 0.0625));
    player.poll();
    player.set_paused(true);
    assert_eq!(output.render(&mut pcm), 0);
    assert_eq!(player.position().unwrap().frame, 512);
    assert!(pcm.iter().all(|&sample| sample == 0.0));
    player.set_paused(false);
    player.seek(Duration::from_secs(1)).unwrap();
    player.set_muted(true);
    // Drain the old epoch (and keep pumping) before counting more audio.
    let mut heard = 0;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while heard < 512 {
        player.pump().unwrap();
        heard += output.render(&mut pcm[..(512 - heard) * CHANNELS]);
        assert!(std::time::Instant::now() < deadline);
    }
    player.poll();
    assert!(pcm.iter().all(|&sample| sample == 0.0));
    let before: Vec<_> = events.try_iter().collect();
    assert_eq!(
        before
            .iter()
            .filter(|&event| *event == PlayerEvent::NowPlaying(id))
            .count(),
        1
    );
    assert!(before.contains(&PlayerEvent::State(PlayerState::Paused)));
    assert!(
        !before.contains(&PlayerEvent::Played(id)),
        "the seek offset must not count as listening"
    );
    player.set_muted(false);
    wait_for_buffer(&mut player, 2048);
    assert_eq!(output.render(&mut pcm), 512);
    player.poll();
    assert!(
        events
            .try_iter()
            .any(|event| event == PlayerEvent::Played(id))
    );
}

#[test]
fn replaygain_reference_and_file_tag_fallback() {
    let metadata = ReplayGain {
        track_gain_db: Some(-6.0),
        track_peak: Some(0.7),
        album_gain_db: Some(9.0),
        album_peak: Some(0.8),
    };
    let mut gain = ReplayGainSettings {
        mode: ReplayGainMode::Track,
        preamp_db: 2.0,
        fallback_db: -5.0,
        prevent_clipping: true,
    };
    let within = |actual: f32, expected: f32| {
        assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}")
    };
    within(gain.multiplier(metadata, false), 0.630_957_37);
    within(gain.multiplier(ReplayGain::default(), false), 0.707_945_76);
    gain.mode = ReplayGainMode::Album;
    within(gain.multiplier(metadata, false), 1.25);
    gain.mode = ReplayGainMode::Auto;
    within(gain.multiplier(metadata, true), 1.25);
    within(gain.multiplier(metadata, false), 0.630_957_37);
    gain.prevent_clipping = false;
    within(gain.multiplier(metadata, true), 3.548_133_9);

    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("note.wav");
    let tagged = dir.path().join("tagged.flac");
    fixture(&wav, 512, 0.5);
    ffmpeg(
        &wav,
        &tagged,
        &[
            "-c:a",
            "flac",
            "-metadata",
            "REPLAYGAIN_TRACK_GAIN=-6.0 dB",
            "-metadata",
            "REPLAYGAIN_TRACK_PEAK=0.9",
            "-metadata",
            "REPLAYGAIN_ALBUM_GAIN=+9.0 dB",
            "-metadata",
            "REPLAYGAIN_ALBUM_PEAK=0.8",
        ],
    );
    let (mut player, mut output) = Player::new(spec(), 2048).unwrap();
    gain.prevent_clipping = true;
    player.set_replay_gain(gain);
    let first = item(&tagged, "A", "same");
    let mut second = first.clone();
    second.replay_gain.album_gain_db = Some(-2.0);
    let unrelated = item(&tagged, "A", "unrelated");
    player.play_now([first, second, unrelated]);
    wait_for_buffer(&mut player, 2048);
    let mut pcm = [0.0; 3 * 512 * CHANNELS];
    assert_eq!(output.render(&mut pcm), 1536);
    let rendered = [pcm[0], pcm[1024], pcm[2048]];
    within(rendered[0], 0.625);
    within(rendered[1], 0.5);
    within(rendered[2], 0.315_478_68);
    println!("ReplayGain PCM with tags, caller override, and unrelated album: {rendered:?}");
}
