#![forbid(unsafe_code)]
fn main() {
    let source = if std::env::var_os("CARGO_FEATURE_GALLERY").is_some() {
        "../pp-ui-gallery/ui/gallery.slint"
    } else {
        "ui/patina.slint"
    };
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config(source, config).expect("compile Patina components");
}
