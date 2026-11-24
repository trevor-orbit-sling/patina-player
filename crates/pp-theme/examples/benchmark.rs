use pp_theme::{Contrast, Extraction, Mode, Spec, Variant, extract, generate};
use std::{env, fs, time::Instant};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = fs::read(
        env::args()
            .nth(1)
            .ok_or("usage: benchmark <1000x1000.jpg>")?,
    )?;
    let mut times = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        let seed = extract(&data, Extraction::Material)?;
        let _ = generate(
            seed,
            Variant::TonalSpot,
            Spec::V2021,
            Contrast::Default,
            Mode::Dark,
        )?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "30 runs: median {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        times[15], times[28], times[29]
    );
    Ok(())
}
