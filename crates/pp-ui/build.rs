#![forbid(unsafe_code)]
use std::{env, fs, path::PathBuf};

fn main() {
    let mut sources = vec![(
        "ui/host.slint",
        "{ PatinaWindow, Theme, ThemeMode, MaterialRoles, MenuAction, MenuNavigation }",
    )];
    if env::var_os("CARGO_FEATURE_GALLERY").is_some() {
        sources.push(("../pp-ui-gallery/ui/gallery.slint", "{ Gallery }"));
    }
    if env::var_os("CARGO_FEATURE_SHELL").is_some() {
        sources.push(("../../app-native/ui/registry.slint", "*"));
    }
    let entry = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("windows.slint");
    let imports: String = sources
        .into_iter()
        .map(|(source, names)| {
            let path = fs::canonicalize(source).expect("locate Slint window");
            format!("export {names} from \"{}\";\n", path.display())
        })
        .collect();
    fs::write(&entry, imports).unwrap();
    let config = slint_build::CompilerConfiguration::new()
        .with_debug_info(env::var_os("CARGO_FEATURE_SHELL").is_some())
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config(entry, config).expect("compile Patina windows");
}
