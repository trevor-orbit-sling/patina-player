# Patina native components

Import controls and globals from `ui/patina.slint`. The compiler embeds the SVGs and fonts in the executable. Register the window's theme before showing it and install keyboard traversal for its menus.

```rust
let tokens = pp_theme::generate(seed, variant, spec, contrast, mode)?;
pp_ui::apply_theme(&window.global::<pp_ui::Theme>(), &tokens, mode)?;
pp_ui::install_menu_navigation(&window.global::<pp_ui::MenuNavigation>());
```

`Theme.roles` is one complete Material palette. It includes the fixed roles and the 2025 dim roles. In 2021 each dim accent resolves to its base accent. The bridge validates the entire replacement first, including CSS-order alpha from imported schemes. All colour calculations stay in Rust. Shape, density, text scaling, font and reduced motion are independent global settings. The two easing curves live in the Slint-only `Motion` global because Slint has no Rust ABI for easing properties.

Use `Fonts.labels` in the picker and `Fonts.names` to set `Theme.font-ui`. The empty family requests the system default. All 20 Fontsource families use the original Latin and Latin-ext subsets. The import tool decompresses the app's locked WOFF2 files to native sfnt files and splits the approved Lucide sprite into individual SVGs. Refresh after changes with `python3 crates/pp-ui/tools/import-assets.py app/node_modules` (fonttools with WOFF support required). The gallery's `--licenses` option prints the complete bundled asset notices.

The default Rust entry is `ui/host.slint`. The workspace-only `gallery` feature adds the gallery window. Both builds use the same generated-code module in `src/lib.rs`. Additional native windows can be exported with the host so they share these types without a second generated module. Callbacks on components carry user intents. Set the `preview` property to pin a specimen state, or leave it at its default for interactive use.
