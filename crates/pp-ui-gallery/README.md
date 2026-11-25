# Native master page

`cargo run -p pp-ui-gallery` starts the native gallery. The four sheets cover controls, inputs, library items and feedback. The mode, seed and font controls update the running window. The specimen columns pin the same state properties used by live inputs. Right-click an album, queue row or track for its context menu. Ctrl+K opens the Inputs sheet and focuses search.

## Review and reproduce

Open [the side-by-side comparison](proof/index.html). Select a mode, seed and sheet. The left image comes from the real native gallery. The right image comes from the component section of the approved HTML master. Click either image to inspect its full resolution. The master has no pinned checkbox, radio or dialog specimen. Those appear on the native sheets.

Run from the repository root on Linux:

```sh
cargo build -p pp-ui-gallery
crates/pp-ui-gallery/tools/native.sh
crates/pp-ui-gallery/tools/master.sh
crates/pp-ui-gallery/tools/master.sh --compare
```

The scripts use the repository's private headless Mutter wrapper. Native captures use FemtoVG after rendering and before swapping buffers. The browser scripts use browser-harness with headless Chrome's Chromium engine and a fresh CDP profile. The reference capture also regenerates the eight stand-in covers from the master's own CSS. All gallery data is local.

The interaction capture drives Slint window events through the live controls. It checks pointer and keyboard theme selection, disabled and busy activation, Ctrl+K input, context-menu navigation, modal dismissal, font selection and minimum sizing. The PNGs in `proof/` document both seeds in all three modes. No performance benchmark is part of N.2.

`python3 crates/pp-ui-gallery/tools/verify.py` checks distinct native frames, image dimensions and sampled surface, panel and primary pixels. Light and dark match the master for those samples. In black, `pp-theme` sets the container to `#101010`. The master fixture preserves its seed-tinted dark container. The native gallery uses the engine output in that case.

Full-resolution side-by-side PNGs are available for [light](proof/comparison-light.png), [dark](proof/comparison-dark.png) and [black](proof/comparison-black.png). Trevor's review of the native implementation is pending.
