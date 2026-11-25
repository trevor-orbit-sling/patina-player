# Native risk proof — incomplete

This standalone experiment is not a production UI. It uses Slint 1.17.1, the winit Wayland backend, femtovg and accessibility. It has no network, database or audio. The single generated module has the explicitly authorised unsafe lint exception; hand-written app and build code forbid unsafe.

| N.3 risk | Evidence / status | Next step or workaround |
| --- | --- | --- |
| Drag, double-click, eight resize directions | Implemented; unverified. Slint's 8px resize border routes to winit's resize implementation. Drag is initiated on pointer down. | Run `MANUAL.md`; if drag consumes the second click, adjust the gesture before shipping. |
| Window menu | Right-click requests winit's window menu; unverified. winit 0.30.13's API docs say Wayland is unsupported, although its Wayland implementation calls `show_window_menu`. | Verify on GNOME; provide an accessible app menu if unavailable. |
| Button layout and tiling WM | `PP_WINDOW_BUTTON_LAYOUT` accepts left:right comma lists; `PP_TILING_WM=1` removes buttons. The manual launcher reads GNOME gsettings. | Production must read and watch the desktop portal setting; no automatic tiling detection is claimed. |
| 180 Hz presentation pacing | Mutter reports 1920×1200 at 180 Hz; the [Wayland trace](proof/wayland.log) shows frame requests. No presentation feedback was captured, and load exceeded 8, so pacing is not proven. Slint animation clock is not a presentation timestamp. | Capture Wayland presentation-time feedback and frame callbacks under Mutter configured to 180 Hz; report dropped/late frames. |
| 64 bands below 3% CPU | Rectangles implemented, not measured. Path and software buffer, Skia comparison not implemented. | Compare all three at verified presentation rate under load < 8; optimise or reduce updates if needed. |
| IBus composition | Text field present; composition not tested. An isolated IBus daemon attempt reported “Can’t connect to IBus” and no engine ([log](proof/ibus.log)); the cause remains undiagnosed. winit source contains preedit/commit handling, which does not prove interoperability. | Manual checklist and isolated IBus test; retain IME-safe Enter handling in app. |
| 125% / 150% fractional scale | Mutter read back 1.25 and 1.5 ([log](proof/scaling.log)); the client received preferred scales 150 and 180 (in 120ths) and allocated 1125×750 and 1350×900 buffers for a 900×600 logical viewport ([125% trace](proof/scale-1.25.log), [150% trace](proof/scale-1.5.log)). | Visually inspect sharpness and test input/resize at each scale. |
| AT-SPI focus/activation | [Private-session probe](proof/a11y.log) found the button, `grab_focus: True`, and `activate: True`; the application logged the activation. | Retest with the real application and screen reader. |

Renderer/backend recommendation remains provisional: use winit/Wayland + femtovg for this experiment only; do not choose the production renderer or assert the CPU target until comparable presentation and CPU evidence exists. The previous bake-off recorded 11.23% of one logical CPU for a larger spectrum screen (load max 3.23), not this harness and not proof of the 3% target. No timing or CPU numbers from this run are claimed.

The requested live GNOME check is intentionally left for Trevor; see [MANUAL.md](MANUAL.md). No live desktop was used by this agent.

Standalone debug `cargo build`, clippy (`-D warnings`) and `cargo test` completed; there are no Rust unit tests yet. See [clippy](proof/clippy.log) and [test](proof/test.log). This crate is intentionally its own workspace to avoid changing the root workspace owned by parallel agents, so `just quick patina-native-risk` cannot address it; equivalent manifest-scoped commands were used. `just check` covers the root workspace only.
