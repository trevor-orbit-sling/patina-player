use pp_theme::{
    Contrast, Extraction, Mode, Spec, Variant, extract, fixed_scheme, generate, ignore_surfaces,
};
use serde_json::Value;
use std::io::Cursor;

#[test]
fn official_vectors() {
    let vectors: Vec<Value> = serde_json::from_str(include_str!("vectors.json")).unwrap();
    let mut failures = 0;
    let mut first = String::new();
    for v in vectors {
        let variant = Variant::ALL
            .into_iter()
            .find(|x| format!("{x:?}") == v["variant"].as_str().unwrap())
            .unwrap();
        let contrast = match v["contrast"].as_f64().unwrap() {
            -1.0 => Contrast::VeryLow,
            -0.5 => Contrast::Low,
            0.0 => Contrast::Default,
            0.5 => Contrast::High,
            1.0 => Contrast::VeryHigh,
            _ => unreachable!(),
        };
        let mode = if v["dark"].as_bool().unwrap() {
            Mode::Dark
        } else {
            Mode::Light
        };
        let actual = generate(
            v["seed"].as_u64().unwrap() as u32,
            variant,
            Spec::V2021,
            contrast,
            mode,
        )
        .unwrap();
        let expected: pp_theme::Tokens = serde_json::from_value(v["tokens"].clone()).unwrap();
        if actual != expected {
            failures += 1;
            if first.is_empty() {
                let differences: Vec<_> = actual
                    .iter()
                    .filter(|(k, v)| expected.get(*k) != Some(*v))
                    .map(|(k, v)| format!("{k}: {v} vs {}", expected[k]))
                    .collect();
                first = format!(
                    "{variant:?} {contrast:?} {mode:?} seed {}: {}",
                    v["seed"],
                    differences.join(", ")
                );
            }
        }
    }
    assert_eq!(failures, 0, "{failures} vector mismatches; first: {first}");
}
#[test]
fn cover_and_options() {
    let img = image::RgbImage::from_fn(80, 80, |x, _| {
        if x < 60 {
            image::Rgb([190, 30, 30])
        } else {
            image::Rgb([0, 80, 240])
        }
    });
    let mut data = Cursor::new(Vec::new());
    img.write_to(&mut data, image::ImageFormat::Png).unwrap();
    let first: Vec<_> = [
        Extraction::Material,
        Extraction::Dominant,
        Extraction::Vibrant,
    ]
    .into_iter()
    .map(|e| extract(data.get_ref(), e).unwrap())
    .collect();
    assert_eq!(first, vec![0xffbe1e1e, 0xffbe1e1e, 0xffbe1e1e]);
    let base = generate(
        0xff6750a4,
        Variant::Neutral,
        Spec::V2021,
        Contrast::Default,
        Mode::Light,
    )
    .unwrap();
    assert_eq!(fixed_scheme(base.clone(), Mode::Light).unwrap(), base);
    let mut next = generate(
        0xff0050f0,
        Variant::Vibrant,
        Spec::V2021,
        Contrast::Default,
        Mode::Light,
    )
    .unwrap();
    ignore_surfaces(&base, &mut next);
    assert_eq!(
        base["--md-sys-color-surface"],
        next["--md-sys-color-surface"]
    );
    assert_ne!(
        base["--md-sys-color-primary"],
        next["--md-sys-color-primary"]
    );
    assert!(
        generate(
            0,
            Variant::Neutral,
            Spec::V2025,
            Contrast::Default,
            Mode::Dark
        )
        .is_err()
    );
}
