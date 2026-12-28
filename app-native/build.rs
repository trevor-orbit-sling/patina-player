#![forbid(unsafe_code)]
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src/pages");
    let mut paths: Vec<_> = fs::read_dir("src/pages")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .collect();
    paths.sort();
    let mut modules = String::new();
    let mut installs = String::new();
    for path in paths {
        let name = path.file_stem().unwrap().to_str().unwrap();
        modules.push_str(&format!(
            "#[path = {:?}] pub mod {name};\n",
            path.canonicalize().unwrap()
        ));
        installs.push_str(&format!("{name}::install(ui, ctx);\n"));
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("pages.rs"),
        format!(
            "{modules}pub fn install(ui: &pp_ui::MainWindow, ctx: &crate::Context) {{ {installs} }}"
        ),
    )
    .unwrap();
    #[cfg(windows)]
    windows_resources();
}

/// Icon, version details and manifest for the Windows executable. Only runs when building on Windows, so the
/// cross type check in scripts/check-windows.sh needs no resource compiler.
#[cfg(windows)]
fn windows_resources() {
    const ICON: &str = "../packaging/icons/icon.ico";
    const MANIFEST: &str = "../packaging/windows/app.manifest";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed={MANIFEST}");
    winresource::WindowsResource::new()
        .set_icon(ICON)
        .set_manifest_file(MANIFEST)
        .set("ProductName", "Patina Player")
        .set("FileDescription", "Patina Player")
        .set("CompanyName", "Patina Player contributors")
        .set(
            "LegalCopyright",
            "2026, Patina Player contributors. GPL-3.0-only.",
        )
        .set("OriginalFilename", "patina-player-native.exe")
        .compile()
        .expect("compile Windows resources");
    // Slint's desktop guide: the 1 MB default main-thread stack on Windows can overflow. Match Linux's 8 MB.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
