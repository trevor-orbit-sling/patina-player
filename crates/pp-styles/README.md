# pp-styles

This crate reads and writes Patina Player style v1 and converts Symfonium JSON exports offline. Call `import(bytes)` for native files or `convert(bytes)` for Symfonium files. Both return a typed `Style`. Use `export(&style)` to get a validated, compact UTF-8 document. The crate has no filesystem, network, UI or Tauri dependency in its public entry points.

## Native documents

The [JSON Schema](schema/patina-style-v1.json) defines the wire names and ranges. See [a synthetic full application style](tests/fixtures/native.json) for an example. Every file has `formatVersion: 1`, a `kind`, and `metadata`. The name is required. Author, licence and a plain-text source credit are optional.

| Kind | Required sections |
| --- | --- |
| `colors` | `theme` |
| `nowPlaying` | `nowPlaying` |
| `app` | `theme`, `nowPlaying`, `lists` |

An omitted setting leaves that choice to the desktop. Arrays preserve display order. Regions select a pane, rows bind to a field or literal label, and slots select a known player action. Artwork comes from the player's current cover. The font is a local family name or a shell font preset. A custom theme carries both light and dark schemes with 49 named Material roles each. A scheme can also supply the full set of four 2025 dim roles. `Roles::tokens()` gives the scheme input for `pp_theme::fixed_scheme`, which puts eight-digit colours into CSS order.

The importer warns about unknown members at JSON Pointer paths and drops their subtrees. It reports each numeric clamp with its original and resulting values. It rejects the wrong kind of section, duplicate members, unknown versions, wrong types, malformed colours and unsafe text. The maximum file size is 2 MiB. The maximum nesting depth is 32. The reader also budgets structural tokens, total decoded bytes and the size of the conversion report. Labels contain up to 512 UTF-8 bytes. V1 has no URL, stylesheet, script, embedded file or template-expression fields.

Run this command from the workspace root to regenerate the schema.

```sh
cargo run -q -p pp-styles --example schema > crates/pp-styles/schema/patina-style-v1.json
```

## Symfonium conversion

`Conversion.report` includes a disposition and explanation for every source member and array element. Keys are JSON Pointers after decoding embedded JSON strings. For example, `/style/a/theme.color.seed` identifies a single dotted Symfonium preference. Entries include the disposition of individual children within a partially supported setting. Read a container's children for the details.

Colour conversion retains the spelling and alpha of each supplied role. Older schemes missing newer Material roles get compatible roles from a palette seeded by their primary colour. The containing scheme records the approximation. Fixed schemes and seeds use Android `#AARRGGBB` order for eight digits.

Application styles carry desktop appearance choices and page/list preferences. The converter prefers landscape grid settings. Now Playing conversion handles both numbered legacy configurations and newer named layouts. Landscape wins when available, with a portrait fallback. The report identifies desktop substitutes for Android display presets, artwork effects, expressions and the newer 2026 colour spec. Complex phone expressions reduce to an inert field binding. Android icon-pack APKs produce a specific error.

## Verification

```sh
cargo test -p pp-styles
PP_SYMFONIUM_SAMPLES=/path/to/local/samples cargo test -p pp-styles six_local_samples -- --nocapture
```

The local test expects six JSON files. It compares both colour themes to the input role by role, checks the CSS tokens, independently enumerates the full source-key set and round-trips every converted style. With the variable unset the test prints a skip message under `--nocapture`. Only original synthetic test inputs belong in this crate.

The standalone cargo-fuzz workspace accepts byte slices at both public entry points. Successful results must survive an export/import cycle. Seed the writable corpus from the synthetic examples before starting the runs.

```sh
d=crates/pp-styles/fuzz
mkdir -p "$d/corpus/import" "$d/corpus/convert"
cp crates/pp-styles/tests/fixtures/native.json "$d/corpus/import/"
cp crates/pp-styles/tests/fixtures/{colors,modern-app,legacy-player}.json "$d/corpus/convert/"
cargo +nightly fuzz run --fuzz-dir "$d" import -- -dict="$d/style.dict" -max_total_time=3600 -print_final_stats=1
cargo +nightly fuzz run --fuzz-dir "$d" convert -- -dict="$d/style.dict" -max_total_time=1200 -print_final_stats=1
```
