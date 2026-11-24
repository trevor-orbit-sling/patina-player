use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::BufWriter;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::Manager;

const TRACKS: u32 = 100_000;
const TRACKS_PER_ALBUM: u32 = 10;
const ALBUMS: u32 = TRACKS.div_ceil(TRACKS_PER_ALBUM);
const PAGE_LIMIT: u32 = 256;

const MOODS: [&str; 10] = [
    "Amber", "Distant", "Northern", "Open", "Quiet", "Silver", "Slow", "Soft", "Still", "Western",
];
const PLACES: [&str; 10] = [
    "Arc", "Coast", "Field", "Garden", "Harbour", "Inlet", "Line", "Orchard", "Signal", "Valley",
];
const ARTISTS: [&str; 8] = [
    "Juniper Union",
    "Linden Park",
    "Mira Chen",
    "Sable Quartet",
    "North Relay",
    "Ana Vale",
    "Glass Ensemble",
    "The Long Wave",
];

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum View {
    List,
    Grid,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Track {
    number: u32,
    title: String,
    artist: &'static str,
    album: String,
    duration_seconds: u32,
}

fn track(index: u32) -> Track {
    let album = index / TRACKS_PER_ALBUM;
    let word = |seed: u32| MOODS[(seed % 10) as usize];
    let place = |seed: u32| PLACES[(seed % 10) as usize];
    Track {
        number: index + 1,
        title: format!(
            "{} {}",
            word(index * 3 + album),
            place(index * 7 + album / 10)
        ),
        artist: ARTISTS[(album as usize * 3) % ARTISTS.len()],
        album: format!(
            "{} {} · {:04}",
            word(album * 7),
            place(album * 3 + 2),
            album + 1
        ),
        duration_seconds: 105 + (index * 79 % 317),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    items: Vec<Track>,
    total: u32,
    track_count: u32,
    generation_us: u128,
}

#[tauri::command]
pub(crate) fn spike_list_page(view: View, offset: u32, limit: u32) -> Page {
    let (total, stride) = match view {
        View::List => (TRACKS, 1),
        View::Grid => (ALBUMS, TRACKS_PER_ALBUM),
    };
    let end = offset.saturating_add(limit.min(PAGE_LIMIT)).min(total);
    let started = Instant::now();
    let items = (offset..end).map(|i| track(i * stride)).collect();
    Page {
        items,
        generation_us: started.elapsed().as_micros(),
        total,
        track_count: TRACKS,
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sample {
    view: View,
    elapsed_ms: f64,
    started_at_epoch_ms: f64,
    frame_deltas_ms: Vec<f64>,
    idle_deltas_ms: Vec<f64>,
    viewport_width: u32,
    viewport_height: u32,
    device_pixel_ratio: f64,
    columns: u32,
    row_height: u32,
    total_items: u32,
    start_px: u32,
    peak_px: u32,
    end_px: u32,
    peak_mounted_items: u32,
    frames_missing_visible_data: u32,
    pages_fetched: u32,
    user_agent: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
    dropped_frames_at_60hz: u32,
    idle_interval_ms: f64,
    late_above_ms: f64,
    late_frames: usize,
    on_time_percent: f64,
    rate_hz: f64,
    passed: bool,
    frames: usize,
}

fn valid_intervals(deltas: &[f64]) -> bool {
    !deltas.is_empty() && deltas.len() <= 10_000 && deltas.iter().all(|d| d.is_finite() && *d > 0.)
}

fn summarize(deltas: &[f64], idle: &[f64], missing: u32) -> Result<Summary, String> {
    if !valid_intervals(deltas) || !valid_intervals(idle) {
        return Err("Invalid frame intervals".into());
    }
    let mut sorted = deltas.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let percentile = |p: usize| sorted[(sorted.len() * p).div_ceil(100) - 1];
    let idle_interval_ms = idle.iter().sum::<f64>() / idle.len() as f64;
    let late_above_ms = 1.5 * idle_interval_ms;
    let late_frames = deltas.iter().filter(|d| **d > late_above_ms).count();
    Ok(Summary {
        p50_ms: percentile(50),
        p95_ms: percentile(95),
        p99_ms: percentile(99),
        dropped_frames_at_60hz: deltas
            .iter()
            .map(|d| ((d / (1000. / 60.)).round() as u32).saturating_sub(1))
            .sum(),
        idle_interval_ms,
        late_above_ms,
        late_frames,
        on_time_percent: 100.0 * (deltas.len() - late_frames) as f64 / deltas.len() as f64,
        rate_hz: 1000.0 * deltas.len() as f64 / deltas.iter().sum::<f64>(),
        passed: late_frames * 100 <= deltas.len() && missing == 0,
        frames: deltas.len(),
    })
}

#[derive(Serialize)]
pub(crate) struct Saved {
    summary: Summary,
    path: String,
}

#[tauri::command]
pub(crate) async fn spike_list_save(
    app: tauri::AppHandle,
    sample: Sample,
) -> Result<Saved, String> {
    let summary = summarize(
        &sample.frame_deltas_ms,
        &sample.idle_deltas_ms,
        sample.frames_missing_visible_data,
    )?;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("spike-list");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let view = match sample.view {
        View::List => "list",
        View::Grid => "grid",
    };
    let path = dir.join(format!("{view}-{stamp}.json"));
    let report = serde_json::json!({ "schemaVersion": 2, "sample": sample, "summary": summary });
    let file = File::create_new(&path).map_err(|e| e.to_string())?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, &report).map_err(|e| e.to_string())?;
    std::io::Write::flush(&mut writer).map_err(|e| e.to_string())?;
    println!("Spike A saved {}", path.display());
    Ok(Saved {
        summary,
        path: path.display().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_bounded_and_album_representatives_agree() {
        let last = spike_list_page(View::List, TRACKS - 1, 256);
        assert_eq!(last.items.len(), 1);
        assert_eq!(last.items[0].number, TRACKS);
        let grid = spike_list_page(View::Grid, ALBUMS - 1, 2);
        assert_eq!(grid.items[0].album, last.items[0].album);
        assert!(spike_list_page(View::List, u32::MAX, 10).items.is_empty());
        assert_eq!(
            spike_list_page(View::List, 0, u32::MAX).items.len(),
            PAGE_LIMIT as usize
        );
    }

    #[test]
    fn exact_threshold_and_one_percent_are_inclusive() {
        let mut deltas = vec![25.; 100];
        deltas[0] = 26.;
        let idle = [16., 17., 17.];
        let s = summarize(&deltas, &idle, 0).unwrap();
        assert_eq!(
            (s.late_above_ms, s.late_frames, s.on_time_percent),
            (25., 1, 99.)
        );
        assert!(s.passed);
        assert!(!summarize(&deltas, &idle, 1).unwrap().passed);
        deltas[1] = 26.;
        assert!(!summarize(&deltas, &idle, 0).unwrap().passed);
    }

    #[test]
    fn statistics_use_nearest_rank_and_count_missed_sixtieths() {
        let mut deltas = vec![16.; 95];
        deltas.extend([33., 33., 33., 50., 50.]);
        let s = summarize(&deltas, &[16., 17., 17.], 0).unwrap();
        assert_eq!((s.p50_ms, s.p95_ms, s.p99_ms), (16., 16., 50.));
        assert_eq!((s.late_frames, s.dropped_frames_at_60hz), (5, 7));
    }
}
