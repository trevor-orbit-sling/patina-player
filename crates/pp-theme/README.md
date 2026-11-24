# pp-theme spike

`generate` implements the nine Material 2021 variants and produces all 49 roles in a sorted CSS token map. `fixed_scheme` accepts a complete map (eight-digit input colours use Symfonium's ARGB order). `ignore_surfaces` merges the base surface family into a now-playing scheme. Black mode uses a neutral black surface ramp.

Cover extraction decodes JPEG, PNG and WebP, resizes to at most 64 pixels per side, ignores pixels with alpha below 128, and quantizes using Celebi. Material uses Google's scoring; Dominant selects the largest cluster; Vibrant selects the highest HCT chroma among clusters covering at least 1% of sampled pixels. The latter two are approximations: the research does not specify Symfonium's algorithm.

Known gaps: material-colors 0.4.2 disagrees with the official TypeScript 0.3.0 vectors; the integration test deliberately fails to expose this. The 2025 spec returns `UnsupportedSpec`. material-colors 0.5 supports 2025, but requires Rust 1.97, newer than the current 1.95 toolchain. This spike is not ready for production use until vector parity is resolved.

Generate vectors with `npm ci --prefix crates/pp-theme/tools && node crates/pp-theme/tools/generate-vectors.mjs`. Run `cargo run --release -p pp-theme --example benchmark -- <1000x1000.jpg>` for 30 end-to-end samples, and `cargo run -p pp-theme --example swatches -- <image>` to write `swatches.html` in the current directory.
