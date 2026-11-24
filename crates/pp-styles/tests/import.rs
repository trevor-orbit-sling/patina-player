#![forbid(unsafe_code)]
use pp_styles::*;
use proptest::prelude::*;
use serde_json::{Value, json};

const NATIVE: &[u8] = include_bytes!("fixtures/native.json");
fn native() -> Value {
    serde_json::from_slice(NATIVE).unwrap()
}
#[test]
fn schema_matches_wire_types() {
    assert_eq!(
        schema().to_value(),
        serde_json::from_str::<Value>(include_str!("../schema/patina-style-v1.json")).unwrap()
    );
}
#[test]
fn unknown_and_clamped_paths_are_actionable() {
    let mut value = native();
    value["theme"]["radius"] = json!(900);
    value["theme"]["newSwitch"] = json!(false);
    value["lists"]["pages"]["artists"]["gridColumns"] = json!(-300);
    value["lists"]["pages"]["future"] = json!({"newSetting":false});
    let result = import(&serde_json::to_vec(&value).unwrap()).unwrap();
    let out = serde_json::to_value(result.style).unwrap();
    assert_eq!(out["theme"]["radius"], 2.0);
    assert_eq!(out["lists"]["pages"]["artists"]["gridColumns"], 1);
    assert_eq!(result.warnings.len(), 4);
    assert!(result.warnings.contains(&Warning::Unknown {
        path: "/theme/newSwitch".into()
    }));
    assert!(out["theme"].get("newSwitch").is_none());
}
#[test]
fn rejects_ambiguous_unsupported_or_oversized_input() {
    for (path, value) in [
        ("/formatVersion", json!(2)),
        ("/theme/seed", json!("#g0g0g0")),
        ("/theme/radius", json!("1")),
        ("/theme", json!([])),
        ("/metadata/name", json!("<script>x</script>")),
        ("/metadata/source", json!("https://example.org")),
        ("/theme/font", json!("url(file:///somewhere)")),
        ("/lists/pages/artists/gridColumns", json!(2.5)),
    ] {
        let mut doc = native();
        let (parent, key) = path.rsplit_once('/').unwrap();
        doc.pointer_mut(parent).unwrap()[key] = value;
        assert!(
            import(&serde_json::to_vec(&doc).unwrap()).is_err(),
            "{path}"
        );
    }
    let duplicate = String::from_utf8(NATIVE.to_vec())
        .unwrap()
        .replace("\"radius\":", "\"radius\":1,\"radius\":");
    assert!(import(duplicate.as_bytes()).is_err());
    assert!(import(&vec![b' '; MAX_BYTES + 1]).is_err());
    let nested = format!(
        "{}0{}",
        "[".repeat(MAX_DEPTH + 1),
        "]".repeat(MAX_DEPTH + 1)
    );
    assert!(
        import(nested.as_bytes())
            .unwrap_err()
            .to_string()
            .contains("nesting limit")
    );
}
proptest! {
    #[test]
    fn round_trip(kind in 0..3usize, radius in 0.0f64..=2.0, columns in 1..25i32, name in "[A-Za-z][a-z0-9 ]{0,48}", color in any::<u32>(), fields in prop::collection::vec(0..4usize,0..16)) {
        let mut d=native();
        d["metadata"]["name"]=json!(name);
        d["theme"]["radius"]=json!(radius);
        d["theme"]["seed"]=json!(format!("#{color:08x}"));
        d["lists"]["pages"]["artists"]["gridColumns"]=json!(columns);
        d["nowPlaying"]["rows"]=json!(fields.iter().map(|i|json!({"field":(["artist","year","bitrate","title"][*i])})).collect::<Vec<_>>());
        match kind {
            0=>{d["kind"]=json!("colors");d.as_object_mut().unwrap().remove("lists");d.as_object_mut().unwrap().remove("nowPlaying");},
            1=>{d["kind"]=json!("nowPlaying");d.as_object_mut().unwrap().remove("lists");d.as_object_mut().unwrap().remove("theme");},
            _=>()
        }
        let first=import(&serde_json::to_vec(&d).unwrap()).unwrap();
        let second=import(&export(&first.style).unwrap()).unwrap();
        prop_assert_eq!(first,second);
    }
}
