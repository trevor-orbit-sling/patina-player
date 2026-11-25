#![forbid(unsafe_code)]
fn main() {
    slint_build::compile("ui/main.slint").expect("compile risk UI");
}
