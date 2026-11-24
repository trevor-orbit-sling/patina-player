fn main() {
    for (name, args) in [
        (
            "PATINA_GIT_COMMIT",
            vec!["git", "rev-parse", "--short=12", "HEAD"],
        ),
        (
            "PATINA_WEBKIT_VERSION",
            vec!["pkg-config", "--modversion", "webkit2gtk-4.1"],
        ),
        (
            "PATINA_GTK_VERSION",
            vec!["pkg-config", "--modversion", "gtk+-3.0"],
        ),
    ] {
        if let Ok(output) = std::process::Command::new(args[0])
            .args(&args[1..])
            .output()
            && output.status.success()
        {
            println!(
                "cargo:rustc-env={name}={}",
                String::from_utf8_lossy(&output.stdout).trim()
            );
        }
    }
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    tauri_build::build()
}
