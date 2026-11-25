#![forbid(unsafe_code)]
use pp_theme::{Contrast, Mode, Spec, Variant};
use pp_ui::{Gallery, MenuNavigation, Theme, apply_theme, install_menu_navigation};
use slint::ComponentHandle;
use std::error::Error;
use std::path::PathBuf;

mod interaction;
mod proof;

fn palette(ui: &Gallery, mode: i32, seed: i32) -> Result<(), pp_theme::Error> {
    let mode = [Mode::Light, Mode::Dark, Mode::Black][mode as usize];
    let seed = [0xff3e9e8f, 0xffc24a6a][seed as usize];
    let roles = pp_theme::generate(
        seed,
        Variant::TonalSpot,
        Spec::V2021,
        Contrast::Default,
        mode,
    )?;
    apply_theme(&ui.global::<Theme>(), &roles, mode)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let capture = match args.next().as_deref().and_then(|s| s.to_str()) {
        None => None,
        Some("--capture") => {
            if std::env::var("PP_HEADLESS").as_deref() != Ok("1") {
                return Err("Run captures through app/proof/tools/headless.sh".into());
            }
            Some(PathBuf::from(
                args.next().ok_or("missing capture directory")?,
            ))
        }
        Some("--licenses") => {
            print!("{}", pp_ui::ASSET_LICENSES);
            return Ok(());
        }
        _ => return Err("Usage: pp-ui-gallery [--capture DIRECTORY | --licenses]".into()),
    };
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let ui = Gallery::new()?;
    palette(&ui, ui.get_mode_index(), ui.get_seed_index())?;
    install_menu_navigation(&ui.global::<MenuNavigation>());
    let weak = ui.as_weak();
    ui.on_palette_requested(move |mode, seed| {
        if let Some(ui) = weak.upgrade() {
            palette(&ui, mode, seed).expect("valid gallery preset");
        }
    });
    if let Some(out) = capture {
        proof::run(&ui, out)?;
    } else {
        ui.run()?;
    }
    Ok(())
}
