#![forbid(unsafe_code)]
fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&pp_styles::schema()).unwrap()
    );
}
