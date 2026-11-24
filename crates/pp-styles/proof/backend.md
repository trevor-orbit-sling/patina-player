# Style backend verification

2026-11-24, Linux x86-64, Rust 1.100.0.

## Native format and round trip

`PP_SYMFONIUM_SAMPLES=/path/to/research/symfonium-styles cargo test -p pp-styles -- --nocapture` ran seven converter tests and five native format tests. All twelve passed. The round-trip property test generated 512 cases across the three document kinds. Separate tests covered complete schemes with 2025 dim roles, wrong types, duplicate keys, version, size and nesting limits, unsafe text, and warning paths for numeric clamps and ignored keys.

The schema equality test compared the generated schema to the checked-in file. Python's `Draft202012Validator.check_schema` also accepted it and validated the synthetic native app fixture.

## Symfonium samples

The test decoded embedded JSON, enumerated source keys independently of the converter, and compared the sets exactly. Counts include containers and array elements. Both colour themes matched the source text for all 49 light and 49 dark roles, and matched all expected CSS tokens after ARGB alpha reordering. All six outputs round-tripped. The local Android APK produced the icon-pack error.

| Sample | Converted | Approximated | Skipped | Source paths |
| --- | ---: | ---: | ---: | ---: |
| Dusty Wax | 102 | 0 | 2 | 104 |
| Simply RED | 102 | 0 | 2 | 104 |
| Samsung Music | 544 | 236 | 19,618 | 20,398 |
| Stellar Material | 241 | 180 | 2,992 | 3,413 |
| Sync Color | 558 | 246 | 17,907 | 18,711 |
| FULL COMBO | 80 | 167 | 1,378 | 1,625 |

The two skipped colour-theme keys are Symfonium's local ID and import flag. The application and player counts include unused phone orientations, nested Android presentation settings and source metadata. The test checks the embedded application themes, selected landscape cover, text rows and primary playback action against the converted output.

`env -u PP_SYMFONIUM_SAMPLES cargo test -p pp-styles six_local_samples -- --nocapture` printed:

```text
SKIP six local samples: set PP_SYMFONIUM_SAMPLES to the research directory
```

## Workspace checks

- `cargo fmt --check` passed.
- `cargo clippy --workspace --all-targets -- -D warnings` passed. Cargo separately warned about the workspace's unused repository manifest field.
- `cargo deny check` finished with `advisories ok, bans ok, licenses ok, sources ok`.
- `cd app && pnpm check && pnpm build` reported `svelte-check found 0 errors and 0 warnings` and wrote the static build.
- `cargo test --workspace --no-fail-fast` reported one failing test. The existing `pp-desktop` test `omarchy::tests::follows_atomic_theme_replacement` timed out at `omarchy.rs:100`. The isolated rerun, `cargo test -p pp-desktop omarchy::tests::follows_atomic_theme_replacement -- --exact`, passed.

Phone-versus-desktop screenshots are deferred to the UI integration.
