use pp_library::*;
use std::time::Instant;
fn p95(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[(values.len() * 95).div_ceil(100) - 1]
}

#[test]
#[ignore = "requires PATINA_PROOF_DB from the 100k fixture run"]
fn jump_latency() {
    let db = Library::open(std::env::var_os("PATINA_PROOF_DB").unwrap()).unwrap();
    let r = db.reader().unwrap();
    assert_eq!(r.counts("dev").unwrap().tracks, 100006);
    let queries = queries();
    let mut times = vec![];
    let mut slow = vec![];
    for query in queries {
        let start = Instant::now();
        let results = r.search("dev", &query, 6).unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        if ms >= 30.0 {
            slow.push((query.clone(), ms));
        }
        if query == "cafe au lait" {
            assert_eq!(results.top_hit.as_ref().unwrap().title, "Café au lait");
        }
        if query == "東京の夜" {
            assert_eq!(results.top_hit.as_ref().unwrap().title, "東京の夜");
        }
        times.push(ms);
    }
    let ms = p95(&mut times);
    println!(
        "{} queries, p50 {:.3} ms, p95 {ms:.3} ms, max {:.3} ms; over 30 ms: {:?}",
        times.len(),
        times[99],
        times.last().unwrap(),
        slow
    );
    assert!(ms < 30.0);
}
fn queries() -> Vec<String> {
    let mut queries = Vec::new();
    let text = [
        "s",
        "sy",
        "synt",
        "synthetic",
        "track",
        "synthetic tr",
        "artist",
        "album",
        "jazz",
        "rock",
        "classical",
        "ambient",
        "electronic",
        "test tone",
        "city pop",
        "various artists",
        "shared voices",
        "continuous sine",
        "patina test",
        "sine part",
        "cafe au lait",
        "café",
        "cafe au",
        "cafè au lait",
        "ete a",
        "été",
        "été à 東京",
        "björk",
        "bjork example",
        "zoe",
        "zoë synthetic",
        "東京の夜",
        "の夜",
        "東京",
        "京",
        "東京 synthetic",
        "山下",
        "達郎",
        "bjrok",
        "continous",
        "eletronic",
        "alubm",
        "syntheti",
        "artst",
        "missing title",
        "no results",
        "台北",
        "schön",
        "Sigur Rós",
        "Beyoncé",
    ];
    for (i, phrase) in text.iter().enumerate() {
        queries.push((*phrase).into());
        queries.push(format!("synthetic album {:05}", (i * 137 + 19) % 8000));
        queries.push(format!("artist {:04}", (i * 71 + 3) % 2000));
        queries.push(match i % 3 {
            0 => format!("synthetic track {:02}", i % 13 + 1),
            1 => format!("album {:04}", (i * 13) % 800),
            _ => format!("track {:02} jazz", i % 13 + 1),
        });
    }
    queries
}
