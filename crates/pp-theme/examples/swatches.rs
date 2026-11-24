use pp_theme::{Contrast, Extraction, Mode, Spec, Variant, extract, generate};
use std::{env, fs};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args().nth(1).ok_or("usage: swatches <image>")?;
    let seed = extract(&fs::read(path)?, Extraction::Material)?;
    let mut html = String::from(
        "<!doctype html><meta charset=\"utf-8\"><title>Patina swatches</title><style>body{font:16px system-ui;margin:2rem;background:#ddd}main{display:grid;grid-template-columns:repeat(3,1fr);gap:1rem}article{padding:1rem;border-radius:1rem}span{display:inline-block;padding:.6rem;margin:.2rem;border-radius:.4rem}</style><h1>Material schemes</h1><main>",
    );
    for variant in Variant::ALL {
        for mode in [Mode::Light, Mode::Dark, Mode::Black] {
            let t = generate(seed, variant, Spec::V2021, Contrast::Default, mode)?;
            let get = |name: &str| &t[&format!("--md-sys-color-{name}")];
            html.push_str(&format!(
                "<article style='background:{};color:{}'><h2>{variant:?} / {mode:?}</h2>",
                get("surface"),
                get("on-surface")
            ));
            for role in [
                "primary",
                "secondary",
                "tertiary",
                "error",
                "surface-container",
                "surface-container-highest",
            ] {
                let on = match role {
                    "surface-container" | "surface-container-highest" => "on-surface".to_string(),
                    _ => format!("on-{role}"),
                };
                html.push_str(&format!(
                    "<span style='background:{};color:{}'>{role}</span>",
                    get(role),
                    get(&on)
                ));
            }
            html.push_str("</article>");
        }
    }
    html.push_str("</main>");
    fs::write("swatches.html", html)?;
    println!("swatches.html");
    Ok(())
}
