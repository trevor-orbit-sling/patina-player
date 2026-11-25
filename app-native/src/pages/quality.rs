use crate::{Context, View, model};
use pp_app::{player::PlayerState, prefs::Transcode};
use pp_ui::{MainWindow, Playback, QualityModel};
use slint::ComponentHandle;

const FORMATS: [&str; 3] = ["opus", "mp3", "aac"];
const RATES: [u32; 5] = [96, 128, 192, 256, 320];

fn name(codec: &str) -> String {
    match codec.to_ascii_lowercase().as_str() {
        "opus" => "Opus".into(),
        "m4a" | "mp4" => "AAC".into(),
        "vorbis" => "Vorbis".into(),
        "wv" => "WavPack".into(),
        "dsf" | "dff" => "DSD".into(),
        "pcm" => "PCM".into(),
        _ if codec.starts_with("pcm_") => "PCM".into(),
        _ => codec.to_ascii_uppercase(),
    }
}
fn label(codec: &str, depth: Option<u32>, sample: u32, bitrate: Option<u32>) -> String {
    let lossless = codec.starts_with("pcm")
        || matches!(
            codec.to_ascii_lowercase().as_str(),
            "flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv" | "dsf" | "dff"
        );
    let codec = name(codec);
    if lossless {
        if let Some(depth) = depth.filter(|_| sample > 0) {
            format!("{codec} {depth}/{}", sample as f32 / 1000.)
        } else {
            format!("{codec} · Lossless")
        }
    } else if let Some(rate) = bitrate {
        format!("{codec} {rate}")
    } else {
        codec
    }
}

fn converted(codec: &str, suffix: &str) -> bool {
    if suffix.is_empty() {
        return false;
    }
    let codec = codec.to_ascii_lowercase();
    let suffix = suffix.to_ascii_lowercase();
    if codec.starts_with("pcm") {
        return !matches!(suffix.as_str(), "wav" | "aif" | "aiff");
    }
    if matches!(suffix.as_str(), "m4a" | "mp4") && matches!(codec.as_str(), "aac" | "alac") {
        return false;
    }
    if matches!(suffix.as_str(), "ogg" | "oga")
        && matches!(codec.as_str(), "opus" | "vorbis" | "flac")
    {
        return false;
    }
    codec != suffix
}
fn spoken(
    codec: &str,
    depth: Option<u32>,
    sample: u32,
    bitrate: Option<u32>,
    suffix: &str,
) -> String {
    let mut parts = vec![name(codec)];
    let lossless = codec.starts_with("pcm")
        || matches!(
            codec.to_ascii_lowercase().as_str(),
            "flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv" | "dsf" | "dff"
        );
    if lossless {
        if let Some(depth) = depth {
            parts.push(format!("{depth}-bit"));
        }
        if sample > 0 {
            parts.push(format!("{} kHz", sample as f32 / 1000.));
        }
        parts.push("lossless".into());
    } else if let Some(rate) = bitrate {
        parts.push(format!("{rate} kbps"));
    }
    if converted(codec, suffix) {
        parts.push(format!("converted by the server from {}", name(suffix)));
    } else if suffix.is_empty() {
        parts.push("source not yet known".into());
    } else if !lossless {
        parts.push("original file".into());
    }
    parts.join(", ")
}

fn quality_switch_finished(
    waiting_id: &str,
    current_id: &str,
    expected: u64,
    revision: u64,
    pending: bool,
) -> bool {
    !waiting_id.is_empty() && (waiting_id != current_id || (revision >= expected && !pending))
}

pub fn error(view: &View, error: &pp_app::Failure) {
    if error.code != "seek" && error.code != "quality" {
        return;
    }
    let message = error.message.clone();
    view.update(move |ui| {
        let q = ui.global::<QualityModel>();
        if !q.get_waiting_id().is_empty() {
            q.set_waiting_id("".into());
            q.set_busy(false);
            q.set_status(message.into());
        }
    });
}

pub fn state(view: &View, state: &PlayerState) {
    let id = state
        .current
        .as_ref()
        .map(|q| q.queue_id.clone())
        .unwrap_or_default();
    let revision = state.seek_revision;
    let pending = state.seek_pending;
    let stream = state.stream;

    view.update(move |ui| {
        let q = ui.global::<QualityModel>();
        if q.get_track_id() != id {
            q.set_track_id(id.clone().into());
            q.set_label("…".into());
            q.set_spoken("checking".into());
            q.set_source_format("".into());
            q.set_converted(false);
        }
        q.set_seek_revision(revision.to_string().into());
        q.set_seek_pending(pending);
        let waiting = q.get_waiting_id();
        let expected = q.get_waiting_revision().parse::<u64>().unwrap_or(u64::MAX);
        if quality_switch_finished(&waiting, &id, expected, revision, pending) {
            q.set_waiting_id("".into());
            q.set_busy(false);
            q.set_applied(true);
        }
        if let Some(stream) = stream {
            let source = q.get_source_format();
            q.set_label(
                label(
                    stream.codec,
                    stream.bit_depth,
                    stream.sample_rate,
                    stream.bitrate_kbps,
                )
                .into(),
            );
            q.set_spoken(
                spoken(
                    stream.codec,
                    stream.bit_depth,
                    stream.sample_rate,
                    stream.bitrate_kbps,
                    &source,
                )
                .into(),
            );
            q.set_converted(converted(stream.codec, &source));
        }
    });
}

pub fn install(ui: &MainWindow, ctx: &Context) {
    let worker = ctx.clone();
    ui.global::<QualityModel>().on_refresh(move |id| {
        let id = id.to_string();
        worker.submit(move |app, view| async move {
            let state = app.player().state();
            let Some(item) = state.current.filter(|row| row.queue_id == id) else {
                return Ok(());
            };
            let account = app
                .server()
                .list()
                .into_iter()
                .find(|s| s.active)
                .map(|s| s.id)
                .unwrap_or_default();
            let source = app.player().quality_source(item.track.id).await?;
            let choice = app
                .prefs()
                .get()
                .transcode
                .get(&account)
                .cloned()
                .unwrap_or_default();
            let format = choice
                .format
                .as_deref()
                .and_then(|v| FORMATS.iter().position(|f| *f == v))
                .unwrap_or(0);
            let rate = choice
                .max_bit_rate
                .and_then(|v| RATES.iter().position(|r| *r == v))
                .unwrap_or(2);
            let mode = i32::from(choice.format.is_some());
            let mut fallback = "…".to_string();
            let mut source_format = String::new();
            let description = if let Some(source) = source {
                if let Some(suffix) = source.suffix {
                    source_format.clone_from(&suffix);
                    fallback = label(
                        &suffix,
                        source.bit_depth.map(|x| x as u32),
                        source.sample_rate.unwrap_or(0) as u32,
                        source.bit_rate_kbps.map(|x| x as u32),
                    );
                    let mut parts = vec![name(&suffix)];
                    if let Some(depth) = source.bit_depth {
                        parts.push(format!("{depth}-bit"));
                    }
                    if let Some(rate) = source.sample_rate {
                        parts.push(format!("{} kHz", rate as f32 / 1000.));
                    }
                    if let Some(rate) = source.bit_rate_kbps {
                        parts.push(format!(
                            "~{rate} kbps · about {} MB per hour",
                            (rate as f32 * 0.45).round()
                        ));
                    }
                    if source.lossless {
                        parts.push("Lossless".into());
                    }
                    parts.join(" · ")
                } else {
                    "Original file details unavailable".into()
                }
            } else {
                "Original file details unavailable".into()
            };
            view.update(move |ui| {
                if ui.global::<Playback>().get_queue_id() != id
                    || ui.global::<pp_ui::Connection>().get_active_id() != account
                {
                    return;
                }
                let q = ui.global::<QualityModel>();
                q.set_source_format(source_format.clone().into());
                if let Some(stream) = state.stream {
                    q.set_converted(converted(stream.codec, &source_format));
                    q.set_spoken(
                        spoken(
                            stream.codec,
                            stream.bit_depth,
                            stream.sample_rate,
                            stream.bitrate_kbps,
                            &source_format,
                        )
                        .into(),
                    );
                }
                q.set_source(description.into());
                q.set_mode(mode);
                q.set_format(format as i32);
                q.set_rate(rate as i32);
                if state.stream.is_none() && q.get_label() == "…" {
                    q.set_label(fallback.clone().into());
                    q.set_spoken(fallback.into());
                }
            });
            Ok(())
        });
    });
    let worker = ctx.clone();
    ui.global::<QualityModel>().on_probe(move || {
        worker.submit(move |app, view| async move {
            let Some(account) = app
                .server()
                .list()
                .into_iter()
                .find(|s| s.active)
                .map(|s| s.id)
            else {
                return Ok(());
            };
            view.update(|ui| {
                let q = ui.global::<QualityModel>();
                q.set_checking(true);
                q.set_probe_failed(false);
                q.set_status("Checking server formats…".into());
            });
            tokio::spawn(async move {
                let result = app.player().quality_formats(account.clone(), false).await;
                if app
                    .server()
                    .list()
                    .into_iter()
                    .find(|s| s.active)
                    .map(|s| s.id)
                    .as_deref()
                    != Some(&account)
                {
                    return;
                }
                view.update(move |ui| {
                    let q = ui.global::<QualityModel>();
                    q.set_checking(false);
                    match result {
                        Ok(Some(offers)) => {
                            let any_available = offers.formats.iter().any(|o| o.available);
                            q.set_available(model(
                                offers.formats.iter().map(|o| o.available).collect(),
                            ));
                            q.set_reasons(model(
                                offers
                                    .formats
                                    .into_iter()
                                    .map(|o| o.reason.unwrap_or_default().into())
                                    .collect(),
                            ));
                            q.set_status(
                                if any_available {
                                    ""
                                } else {
                                    "No conversion formats are set up on this server."
                                }
                                .into(),
                            );
                        }
                        _ => {
                            q.set_probe_failed(true);
                            q.set_status(
                                "Couldn't check which formats this server supports.".into(),
                            );
                        }
                    }
                });
            });
            Ok(())
        });
    });
    let worker = ctx.clone();
    ui.global::<QualityModel>()
        .on_apply(move |mode, format, rate, now| {
            worker.submit(move |app, view| async move {
                let result = async {
                    let server = app
                        .server()
                        .list()
                        .into_iter()
                        .find(|s| s.active)
                        .map(|s| s.id)
                        .ok_or_else(|| {
                            pp_app::Failure::new("quality", "Connect a music server first.")
                        })?;
                    let current = app.player().state().current.map(|q| q.queue_id);
                    let mut prefs = app.prefs().get();
                    let choice = if mode == 0 {
                        Transcode::default()
                    } else {
                        let format = FORMATS.get(format as usize).ok_or_else(|| {
                            pp_app::Failure::new("quality", "Choose an available format.")
                        })?;
                        let rate = RATES
                            .get(rate as usize)
                            .ok_or_else(|| pp_app::Failure::new("quality", "Choose a bitrate."))?;
                        let offers = app.player().quality_formats(server.clone(), false).await?;
                        if !offers.is_some_and(|offers| {
                            offers
                                .formats
                                .iter()
                                .any(|offer| offer.format == *format && offer.available)
                        }) {
                            return Err(pp_app::Failure::new(
                                "quality",
                                "That format is not available on this server.",
                            ));
                        }
                        Transcode {
                            format: Some((*format).into()),
                            max_bit_rate: Some(*rate),
                        }
                    };
                    prefs.transcode.insert(server, choice);
                    app.prefs().set(prefs).await?;
                    if now && let Some(id) = current {
                        let state = app.player().apply_quality(id.clone()).await?;
                        if state.seek_pending {
                            return Ok(Some((id, state.seek_revision)));
                        }
                    }
                    Ok::<Option<(String, u64)>, pp_app::Failure>(None)
                }
                .await;
                view.update(move |ui| {
                    let q = ui.global::<QualityModel>();
                    match result {
                        Ok(None) => {
                            q.set_busy(false);
                            q.set_status("Quality saved".into());
                            q.set_applied(true);
                        }
                        Ok(Some((id, revision))) => {
                            let last = q.get_seek_revision().parse::<u64>().unwrap_or(0);
                            if q.get_track_id() != id || (last >= revision && !q.get_seek_pending())
                            {
                                q.set_busy(false);
                                q.set_applied(true);
                            } else {
                                q.set_busy(true);
                                q.set_waiting_id(id.into());
                                q.set_waiting_revision(revision.to_string().into());
                                q.set_status("Switching this song…".into());
                            }
                        }
                        Err(error) => {
                            q.set_busy(false);
                            q.set_status(error.message.into());
                        }
                    }
                });
                Ok(())
            });
        });
}

#[cfg(test)]
mod tests {
    use super::{converted, label, quality_switch_finished, spoken};
    #[test]
    fn waits_for_the_requested_seek_or_a_track_change() {
        assert!(!quality_switch_finished("q", "q", 12, 11, false));
        assert!(!quality_switch_finished("q", "q", 12, 12, true));
        assert!(quality_switch_finished("q", "q", 12, 12, false));
        assert!(quality_switch_finished("q", "other", 12, 11, true));
        assert!(!quality_switch_finished("", "q", 12, 12, false));
    }

    #[test]
    fn describes_lossless_and_lossy_streams() {
        assert_eq!(label("flac", Some(16), 44100, Some(900)), "FLAC 16/44.1");
        assert_eq!(label("opus", None, 48000, Some(192)), "Opus 192");
        assert_eq!(label("flac", None, 44100, None), "FLAC · Lossless");
        assert!(converted("opus", "flac"));
        assert!(!converted("pcm_s16le", "wav"));
        assert!(!converted("aac", "m4a"));
        assert_eq!(label("dsf", None, 2_822_400, None), "DSD · Lossless");
        assert_eq!(
            spoken("flac", Some(16), 44100, None, "flac"),
            "FLAC, 16-bit, 44.1 kHz, lossless"
        );
    }
}
