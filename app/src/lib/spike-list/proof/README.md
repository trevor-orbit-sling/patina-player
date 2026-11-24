# Spike A on Fedora 45

The acceptance threshold is p95 below 16.7 ms in each view. The track list and album grid both missed it. The stationary control also measured 17 ms at p95. All raw rAF intervals in the control and scroll samples were whole milliseconds.

## Reproduce

From `app/`, run the production Svelte bundle in a native Tauri development shell on the GNOME Wayland session.

```sh
pnpm install --frozen-lockfile
pnpm build
GDK_BACKEND=wayland pnpm tauri dev --no-watch --config '{
  "build": {
    "beforeDevCommand": "pnpm preview --port 1487 --host 127.0.0.1",
    "devUrl": "http://127.0.0.1:1487"
  },
  "app": {"windows": [{
    "label": "main", "title": "Patina Player · Scroll spike",
    "url": "spike/list", "width": 1280, "height": 800,
    "minWidth": 900, "minHeight": 600, "center": true, "alwaysOnTop": true
  }]}
}'
```

Select Tracks or Albums and press **Run benchmark**. The route also accepts `?bench=list` or `?bench=grid` to run on launch. Each completed pass prints its JSON path in the footer and the Tauri terminal, under the application's data directory in `spike-list/`.

## Workload

On 2026-11-24 the machine used WebKitGTK 4.1 (2.54.2), GTK 3.24.52, GNOME Wayland and AMD Navi 33 graphics. Mutter reported a 3440 × 1440 output at 180 Hz and scale 1. Each pass used the same 1280 px wide native window. The list viewport was 607 px high, and the grid viewport was 642 px high.

Rust supplies 100,000 tracks grouped into 10,000 ten-track albums. Opening the midpoint exercises deep scroll offsets. Each run starts with a fresh cache, waits for populated rows at the midpoint, then scrolls 48 viewport heights down and back over ten seconds. The list travels 29,136 px in each direction and the grid travels 30,816 px. The table uses 36 px rows. The grid has seven approximately 183 px wide tiles per row at this window size. Only the initial fill is excluded from the timer.

Statistics use nearest-rank percentiles over successive rAF timestamps. Missed frames are estimates against a 60 Hz budget, calculated as the sum of `max(0, round(delta / (1000 / 60)) - 1)`. Each JSON also counts intervals over 16.7 ms. The harness inspects mounted elements for visible data, records the actual scroll offsets and aborts a sample if the viewport resizes or the document becomes hidden.

## Measurements

The baseline was built from `120f166`. The optimized renderer batches track-window updates, uses strict containment, promotes the translated window, eliminates a cover element per tile and avoids a synchronous geometry read immediately after each scroll write. Both builds used a production frontend under `pnpm tauri dev`. A second pass on each build shows run-to-run variation on the shared desktop.

| Renderer and pass | View | Frames | p50 ms | p95 ms | p99 ms | Dropped at 60 Hz |
|---|---|---:|---:|---:|---:|---:|
| [Baseline 1](matched-before-list.json) | List | 600 | 17 | 18 | 19 | 0 |
| [Baseline 1](matched-before-grid.json) | Grid | 550 | 17 | 25 | 45 | 64 |
| [Baseline 2](repeat-before-list.json) | List | 600 | 17 | 18 | 20 | 1 |
| [Baseline 2](repeat-before-grid.json) | Grid | 600 | 17 | 17 | 18 | 0 |
| [Optimized 1](optimized-list.json) | List | 600 | 17 | 17 | 18 | 0 |
| [Optimized 1](optimized-grid.json) | Grid | 600 | 17 | 18 | 22 | 1 |
| [Optimized 2](repeat-optimized-list.json) | List | 597 | 17 | 19 | 25 | 6 |
| [Optimized 2](repeat-optimized-grid.json) | Grid | 582 | 17 | 25 | 32 | 34 |

All eight scroll passes had populated data throughout. The first optimized pair fetched seven new pages per view and mounted at most 27 tracks or 42 album tiles. The stationary control sampled the populated baseline list for ten seconds with the window visible and focused, without changing scroll position. Its 600 intervals had p50/p95/p99 of 17/17/18 ms and zero estimated dropped frames.

[Track window](list-window.png) · [Album window](grid-window.png) · [Stationary control](idle-control.json) · [Build and test excerpts](checks.txt) · [Keyboard checks](keyboard.txt)

## Decision before Phase 1

Compare WebKit callback timestamps with native compositor presentation times on the same output. That separates timestamp quantization and frame scheduling from paint cost. If native presentation also misses the budget, benchmark a canvas list and a GTK native list with the same paging, fling and selection workload before choosing a renderer.
