# Native risk proof — 2026-11-25

The N.3 experiment proves the window protocol and accessibility paths, but **does not meet the 180 Hz spectrum CPU target**. Slint 1.17.1 uses winit Wayland, femtovg and optional Skia Vulkan; there is no server, database or audio. Headless tests use `app/proof/tools/headless.sh` with isolated XDG directories and a private session bus. Trevor's live GNOME check remains outstanding.

| Risk | Result and evidence | Remaining work or workaround |
| --- | --- | --- |
| Drag and eight resize directions | Virtual-pointer input caused `xdg_toplevel.move`; after moving the pointer by 80×55, its local position remained (450,24), demonstrating that the window followed it ([output](proof/double-click.log)). All eight `resize` requests produced changed sizes ([output](proof/pointer.log), [trace](proof/pointer-events.log)). AT-SPI reported an unreliable screen origin, so targeting used actual Wayland pointer-local coordinates. | Trevor checks the feel on GNOME. |
| Double-click maximise/restore | Virtual pointer changed 900×600 → 1920×1200 → 900×600 ([output](proof/double-click.log), [trace](proof/double-click-events.log)). Slint's standard double-click callback failed because Wayland drag consumes the gesture; the harness detects the second press before starting another drag. | Production should respect the desktop double-click interval and verify feel. |
| Window menu | Right click generated `xdg_toplevel.show_window_menu` with the pointer serial ([trace](proof/pointer-events.log)). | Trevor checks visible menu and selection; winit API documentation contradicts its Wayland implementation. |
| Button layout and tiling | Reads portal `org.gnome.desktop.wm.preferences/button-layout`, then GNOME gsettings, then a default; a test override is available. A private mock portal returned `close:minimize,maximize`, and AT-SPI reported those buttons in order; tiling mode removed them ([log](proof/portal.log)). | Real portal availability and change notifications need production integration; tiling detection is explicit. |
| 180 Hz pacing | Mutter reported 180 Hz. Femtovg produced 1,800, 1,801 and 1,800 Slint frame callbacks in 10 seconds for rectangles, paths and image (maximum loads 5.67, 5.36 and 5.55). Median callback interval was 6 ms, rounded to whole milliseconds. Femtovg/EGL did **not** request `wp_presentation` feedback, so callbacks do not prove actual presentation. [Summary](proof/pacing.json) and compressed traces are in `proof/pacing-*.log.gz`. | Capture presentation timestamps for the production renderer; do not equate frame callbacks with presented frames. |
| IBus composition | A private daemon with explicit `IBUS_ADDRESS` loaded m17n Vietnamese Telex; `a`, `a`, space produced preedit `â` and commit `â ` ([log](proof/ibus-composition.log)). | This exercises the engine through a private IBus context, not Slint's field. Standalone Mutter has no GNOME Shell input-method bridge in this setup; a nested shell failed with session busy ([log](proof/nested-shell.log)). Trevor checks field composition on the live desktop. |
| 125% / 150% fractional scale | Mutter read back 1.25 and 1.5 ([log](proof/scaling.log)); the client received preferred scales 150 and 180 (in 120ths) and allocated 1125×750 and 1350×900 buffers for a 900×600 logical viewport ([125% trace](proof/scale-1.25.log), [150% trace](proof/scale-1.5.log)). | Visually inspect sharpness and input at each scale. |
| AT-SPI | Private-session probe found the button, focused and activated it; the app logged activation ([log](proof/a11y.log)). | Retest the production UI with a screen reader. |

## Spectrum CPU and presentation

Each CPU figure is a 15-second process-only mean as a percentage of **one logical CPU**, on the optimised binary with no audio; load is the maximum one-minute system load sampled during that interval. GPU and compositor CPU are excluded. The three variants draw 64 similarly sized animated bands: individual rectangles, individual paths and a Rust-generated RGBA image. Pacing is a separate, intrusive `WAYLAND_DEBUG` run. [CPU data](proof/cpu.json) · [mailbox CPU data](proof/mailbox-cpu.json) · [pacing data](proof/pacing.json) · [mailbox pacing](proof/mailbox-pacing.json).

| Renderer, 180 Hz mode | Rectangles CPU / load | Paths CPU / load | Image CPU / load | Pacing result |
| --- | --- | --- | --- | --- |
| femtovg / EGL | 7.46% / 7.91 | 13.46% / 7.35 | 8.20% / 6.83 | Approximately 1,800 frame callbacks per 10 seconds for each variant; no presentation feedback. |
| Skia / Vulkan, default FIFO | 0.00% / 7.30 | 3.27% / 6.27 | 0.00% / 6.13 | Not valid as a working-animation CPU comparison: independent traces show 0, 335, and 0 presentations in their 10-second windows respectively. The path's 335 observed presentations had a 5.555 ms median interval at load 5.40, but the final stall is not represented by the 100% observed-interval statistic. |
| Skia / Vulkan, forced Mesa mailbox | 8.46% / 5.67 | 10.00% / 5.59 | 12.53% / 5.55 | 1,799, 1,799 and 1,800 callbacks in 10 seconds (loads 7.84, 7.93 and 7.43); no `wp_presentation` feedback in this mode. |

No tested 180 Hz configuration establishes the requested **under 3%** with running animation and presentation proof. For a measured fallback, femtovg rectangles at a **30 Hz virtual monitor** used **1.73%** at load **6.91** ([CPU data](proof/thirty-cpu.json)); a separate run received 300 callbacks in 10 seconds at load 6.48 ([trace and monitor readback](proof/thirty-pacing-run.log)). This changes the monitor refresh for the entire headless session. It does **not** establish the CPU cost of limiting only the spectrum to 30 Hz while the rest of the app remains at 180 Hz. At a 60 Hz virtual monitor, rectangles used 3.27% at load 5.35 ([data](proof/sixty-cpu.json)).

For the real app, start integration experiments with **winit/Wayland + femtovg**, the only tested default that stayed active across all variants, and keep the spectrum optional or investigate a separate lower-rate visualiser. Rectangles were the least expensive active 180 Hz variant in these samples. Do not select Skia/Vulkan on this evidence: default FIFO stalled, and mailbox depends on a Mesa override and still exceeded the CPU target. Verify real-display presentation, GPU use and the combined app/audio workload before settling the renderer. Enable Slint accessibility and the winit accessor needed for window operations; use the project's accepted GPL-3.0-only distribution choice. No new Tauri plugin or capability was added.

## Validation

The root `just check` passed format, clippy, Rust tests and `cargo deny`, then failed at `pnpm check` because `app/node_modules` is absent ([log](proof/just-check.log)). The standalone crate is a separate workspace to avoid changing root files owned by other agents; its equivalent manifest-scoped clippy and tests passed ([clippy](proof/clippy-final.log), [tests](proof/test-final.log); zero Rust unit tests). One optimised build was made for performance measurements ([build log](proof/release-build.log)); its duration was not measured under eligible load and is not a benchmark. The [screenshot](proof/window.png) is a Slint renderer snapshot, not a compositor capture. The one-minute live check and launcher are in [MANUAL.md](MANUAL.md).

Reproduce from the repository root after the optimised build (`CARGO_TARGET_DIR="$PWD/target/native-risk" cargo build --release --manifest-path spikes/native-risk/Cargo.toml --features skia -j 3`):

```sh
app/proof/tools/headless.sh spikes/native-risk/portal-proof.py
PP_DOUBLE_ONLY=1 app/proof/tools/headless.sh spikes/native-risk/pointer-proof.py
PP_HEADLESS_SIZE=1920x1200@180 app/proof/tools/headless.sh spikes/native-risk/measure.py
PP_HEADLESS_SIZE=1920x1200@180 app/proof/tools/headless.sh spikes/native-risk/pacing.py
PP_HEADLESS_SIZE=1920x1200@180 app/proof/tools/headless.sh env MESA_VK_WSI_PRESENT_MODE=mailbox PP_RENDERERS=skia-vulkan PP_RUN_LABEL=mailbox-cpu spikes/native-risk/measure.py
PP_HEADLESS_SIZE=1920x1200@180 app/proof/tools/headless.sh env MESA_VK_WSI_PRESENT_MODE=mailbox PP_RENDERERS=skia-vulkan PP_RUN_LABEL=mailbox-pacing spikes/native-risk/pacing.py
PP_HEADLESS_SIZE=1920x1200@60 app/proof/tools/headless.sh env PP_RENDERERS=femtovg PP_RUN_LABEL=sixty-cpu spikes/native-risk/measure.py
PP_HEADLESS_SIZE=1920x1200@30 app/proof/tools/headless.sh env PP_RENDERERS=femtovg PP_RUN_LABEL=thirty-cpu spikes/native-risk/measure.py
PP_HEADLESS_SIZE=1920x1200@30 app/proof/tools/headless.sh env PP_RENDERERS=femtovg PP_MODES=rect PP_EXPECTED_HZ=30 PP_RUN_LABEL=thirty-pacing spikes/native-risk/pacing.py
```

The measurement scripts wait for load below 8 and retry an interval if the sampled load reaches 8. `pointer-proof.py` without `PP_DOUBLE_ONLY` also exercises all resize directions and the window menu. The screenshots and trace files are proof artifacts, not production UI assets.
