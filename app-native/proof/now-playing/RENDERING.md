# Spectrum redraw investigation

Tested Slint 1.17.1 under the private headless Mutter session with a 1280×800
fixture and a 64-band artificial spectrum changing every 50 ms. The production
renderer remains femtovg. No CPU or memory timings were taken during these probes:
the machine load was above the required threshold.

- With the existing femtovg renderer and a stable `VecModel`, Wayland received 86
  `damage_buffer(0, 0, 2147483647, 2147483647)` calls. Slint's femtovg renderer
  clears the full surface before rendering its component tree.
- The software renderer with a newly allocated bands model per frame sent 37
  full 1280×800 damage rectangles. This was the production update strategy before
  the stable-model follow-up.
- The software renderer with a stable model and per-row updates sent four full
  initial rectangles, followed by 82 rectangles of `336,413,606,45`, containing
  the changing spectrum only. Production now keeps the model stable, but still uses
  femtovg, so this partial damage has not been shipped.
- The software capture shows a visual regression: the rounded cover clipping seen
  in the femtovg capture becomes square. Its effect on the rest of the shell,
  CPU and memory has not been measured. It is not enabled in production.

`renderer_probe.py` runs the fixture; `renderer-probe.patch` is the temporary
experimental feature/fixture change based on commit 4175f3f. The `renderer-*.log`
files contain the observed damage summaries, and the two renderer screenshots
show the visual difference. These are synthetic damage tests, not a live-audio
60 Hz or performance proof.

A separate Wayland subsurface would isolate drawing, but the current winit window
exposes native handles as raw pointers. Sharing its connection through
`wayland-backend`'s `from_foreign_display` is an unsafe operation, prohibited by
this workspace. A separate client connection cannot directly parent its surface
to winit's surface. Slint's winit backend currently renders its popups within the
parent window, so a Slint popup does not supply the needed separate surface.
A new safe backend abstraction or upstream support would need design and testing;
a free-standing top-level window would also have placement, stacking and input
problems. Neither route was shipped as part of this investigation.

The requested decision after this investigation is to keep the current renderer.
Consequently spectrum-only redraw remains an open requirement.
