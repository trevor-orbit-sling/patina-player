#![forbid(unsafe_code)]
use pp_styles::*;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::PathBuf};

fn reported(c: &Conversion, path: &str) -> Outcome {
    c.report
        .iter()
        .find(|e| e.key == path)
        .unwrap_or_else(|| panic!("missing report entry {path}"))
        .outcome
}
#[test]
fn modern_desktop_landscape_wins() {
    let c = convert(include_bytes!("fixtures/modern-app.json")).unwrap();
    let Sections::App {
        theme,
        now_playing,
        lists,
    } = &c.style.sections
    else {
        panic!()
    };
    assert_eq!(theme.seed, Some(Color("#010203".into())));
    assert_eq!(now_playing.cover.as_ref().unwrap().no_crop, Some(true));
    assert_eq!(now_playing.background.as_ref().unwrap().blur, Some(17));
    assert_eq!(
        now_playing.rows.as_ref().unwrap()[0].field,
        Some(Field::Year)
    );
    assert_eq!(
        now_playing.icons.as_ref().unwrap()[0].action,
        Some(Action::Next)
    );
    let pages = lists.pages.as_ref().unwrap();
    assert_eq!(pages[&PageId::Artist].top_tracks_count, Some(42));
    assert_eq!(pages[&PageId::Tracks].grid_columns, Some(7));
    assert_eq!(
        reported(&c, "/style/d/songs.list.display.columns"),
        Outcome::Skipped
    );
    assert_eq!(
        reported(
            &c,
            "/style/i/now.playing.page.configuration/portrait/background/blurLevel"
        ),
        Outcome::Skipped
    );
}
#[test]
fn portrait_and_doubly_encoded_style() {
    let c = convert(include_bytes!("fixtures/legacy-player.json")).unwrap();
    let Sections::NowPlaying { now_playing } = &c.style.sections else {
        panic!()
    };
    assert_eq!(
        now_playing.rows.as_ref().unwrap()[0].field,
        Some(Field::Album)
    );
    assert_eq!(
        now_playing.progress.as_ref().unwrap().style,
        Some(ProgressStyle::WaveformSharp)
    );
    assert_eq!(
        reported(
            &c,
            "/style/i/now.playing.page.configuration/portraitConfiguration"
        ),
        Outcome::Approximated
    );
}
#[test]
fn preserves_alpha_and_completes_legacy_roles() {
    let c = convert(include_bytes!("fixtures/colors.json")).unwrap();
    let Sections::Colors { theme } = c.style.sections else {
        panic!()
    };
    let pair = theme.schemes.unwrap();
    for (mode, role, value, css) in [
        (pp_theme::Mode::Light, pair.light, "#870102aB", "#0102aB87"),
        (pp_theme::Mode::Dark, pair.dark, "#01234567", "#23456701"),
    ] {
        assert_eq!(role.outline.0, value);
        assert_eq!(
            pp_theme::fixed_scheme(role.tokens(), mode).unwrap()["--md-sys-color-outline"],
            css
        );
    }
}
#[test]
fn rejects_apk_and_invalid_style_sections() {
    assert!(matches!(
        convert(b"PK\x03\x04android"),
        Err(Error::IconPack)
    ));
    for v in [
        json!({"name":"Bad","type":"nowplaying","style":"{"}),
        json!({"name":"Bad","type":"application","style":{"d":[]}}),
        json!({"name":"Bad","type":"nowplaying","style":{"i":{"now.playing.page.configuration":"["}}}),
        json!({"name":"Bad","schemes":{"light":{"primary":"nothex"}}}),
    ] {
        assert!(convert(&serde_json::to_vec(&v).unwrap()).is_err());
    }
}

#[test]
fn legacy_27_role_schemes_retain_every_supplied_role() {
    let base = convert(include_bytes!("fixtures/colors.json")).unwrap();
    let mut pair = serde_json::to_value(base.style).unwrap()["theme"]["schemes"].clone();
    for key in ["light", "dark"] {
        let roles = pair[key].as_object().unwrap();
        let mut legacy: serde_json::Map<_, _> = roles
            .iter()
            .filter(|(key, _)| key.as_str() != "primary")
            .take(26)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        legacy.insert("primary".into(), roles["primary"].clone());
        pair[key] = legacy.into();
    }
    let doc = json!({"name":"Legacy pigment study","schemes":pair});
    let result = convert(&serde_json::to_vec(&doc).unwrap()).unwrap();
    let output = serde_json::to_value(result.style).unwrap();
    for mode in ["light", "dark"] {
        assert_eq!(pair[mode].as_object().unwrap().len(), 27);
        assert_eq!(
            output["theme"]["schemes"][mode].as_object().unwrap().len(),
            49
        );
        for (k, v) in pair[mode].as_object().unwrap() {
            assert_eq!(v, &output["theme"]["schemes"][mode][k]);
        }
    }
}
#[test]
fn report_identifies_skipped_children_in_encoded_settings() {
    let doc = json!({"name":"Report check","type":"application","style":{
        "d":{"artist.page.configuration":json!({"showTopTracks":false,"future/setting":{"a~b":[true]}}).to_string()}
    }});
    let c = convert(&serde_json::to_vec(&doc).unwrap()).unwrap();
    assert_eq!(
        reported(&c, "/style/d/artist.page.configuration/showTopTracks"),
        Outcome::Converted
    );
    assert_eq!(
        reported(
            &c,
            "/style/d/artist.page.configuration/future~1setting/a~0b/0"
        ),
        Outcome::Skipped
    );
    assert_eq!(
        reported(&c, "/style/d/artist.page.configuration"),
        Outcome::Approximated
    );
}

// Discover keys independently, including inside encoded JSON. No sample content is stored.
fn keys(v: &Value, path: &str, all: &mut BTreeSet<String>) {
    if !path.is_empty() {
        all.insert(path.into());
    }
    match v {
        Value::Object(obj) => {
            for (k, v) in obj {
                keys(
                    v,
                    &format!("{path}/{}", k.replace('~', "~0").replace('/', "~1")),
                    all,
                );
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                keys(v, &format!("{path}/{i}"), all);
            }
        }
        Value::String(s) if s.trim_start().starts_with(['{', '[']) => {
            if let Ok(inner @ (Value::Object(_) | Value::Array(_))) = serde_json::from_str(s) {
                keys(&inner, path, all);
            }
        }
        _ => (),
    }
}
#[test]
fn six_local_samples_and_every_report_key() {
    let Some(dir) = std::env::var_os("PP_SYMFONIUM_SAMPLES") else {
        eprintln!("SKIP six local samples: set PP_SYMFONIUM_SAMPLES to the research directory");
        return;
    };
    let files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    for apk in files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "apk"))
    {
        assert!(matches!(
            convert(&fs::read(apk).unwrap()),
            Err(Error::IconPack)
        ));
    }
    let mut samples: Vec<_> = files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    samples.sort();
    assert_eq!(samples.len(), 6, "expected six local research samples");
    let mut kinds = [0; 3];
    for file in samples {
        let bytes = fs::read(&file).unwrap();
        let src: Value = serde_json::from_slice(&bytes).unwrap();
        let c = convert(&bytes).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let mut expected = BTreeSet::new();
        keys(&src, "", &mut expected);
        let actual: BTreeSet<_> = c.report.iter().map(|e| e.key.clone()).collect();
        assert_eq!(actual.len(), c.report.len());
        assert_eq!(
            expected.len(),
            actual.len(),
            "report count differs for {}",
            file.display()
        );
        assert!(expected.is_subset(&actual), "unreported source setting");
        if let Sections::Colors { theme } = &c.style.sections {
            kinds[0] += 1;
            let schemes = theme.schemes.as_ref().unwrap();
            for (key, scheme, mode) in [
                ("light", &schemes.light, pp_theme::Mode::Light),
                ("dark", &schemes.dark, pp_theme::Mode::Dark),
            ] {
                assert_eq!(serde_json::to_value(scheme).unwrap(), src["schemes"][key]);
                let rendered = pp_theme::fixed_scheme(scheme.tokens(), mode).unwrap();
                for (role, v) in src["schemes"][key].as_object().unwrap() {
                    let mut css = "--md-sys-color-".to_owned();
                    for c in role.chars() {
                        if c.is_ascii_uppercase() {
                            css.push('-');
                        }
                        css.push(c.to_ascii_lowercase());
                    }
                    let argb = v.as_str().unwrap();
                    let expected = if argb.len() == 9 {
                        format!("#{}{}", &argb[3..], &argb[1..3])
                    } else {
                        argb.into()
                    };
                    assert_eq!(rendered[&css], expected);
                }
            }
        }
        if let Some(encoded) = src["style"].as_str() {
            let settings: Value = serde_json::from_str(encoded).unwrap();
            let layout = match &c.style.sections {
                Sections::App {
                    theme,
                    now_playing,
                    lists,
                } => {
                    kinds[2] += 1;
                    let appearance = &settings["a"];
                    let fixed: Value =
                        serde_json::from_str(appearance["custom.material.theme"].as_str().unwrap())
                            .unwrap();
                    assert_eq!(
                        serde_json::to_value(&theme.schemes).unwrap(),
                        fixed["schemes"]
                    );
                    assert_eq!(
                        theme.instant,
                        appearance["disable.color.animations"].as_bool()
                    );
                    assert_eq!(lists.show_count, settings["d"]["show.item.count"].as_bool());
                    now_playing
                }
                Sections::NowPlaying { now_playing } => {
                    kinds[1] += 1;
                    now_playing
                }
                _ => panic!("unexpected colour-only conversion"),
            };
            let cfg: Value = serde_json::from_str(
                settings["i"]["now.playing.page.configuration"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
            let source_cover = cfg
                .pointer("/landscape/expanded/cover/presentation/noCrop")
                .or_else(|| cfg.pointer("/landscapeConfiguration/coverArtNoCrop"))
                .unwrap();
            assert_eq!(
                layout.cover.as_ref().unwrap().no_crop,
                source_cover.as_bool()
            );
            assert!(
                layout
                    .rows
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|row| row.field == Some(Field::Title))
            );
            assert!(
                layout
                    .icons
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|slot| slot.action == Some(Action::PlayPause))
            );
        }
        assert_eq!(c.style, import(&export(&c.style).unwrap()).unwrap().style);
        let counts = [Outcome::Converted, Outcome::Approximated, Outcome::Skipped]
            .map(|o| c.report.iter().filter(|e| e.outcome == o).count());
        println!(
            "{}: converted {} / approximated {} / skipped {} ({} unique keys)",
            file.file_name().unwrap().to_string_lossy(),
            counts[0],
            counts[1],
            counts[2],
            actual.len()
        );
    }
    assert_eq!(kinds, [2, 1, 3]);
}
