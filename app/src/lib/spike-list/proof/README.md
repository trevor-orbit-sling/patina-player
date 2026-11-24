# Spike A on Fedora 45

The revised acceptance rule requires at least 99% on-time callbacks and zero frames with missing visible data in every run. A callback is late when its rAF delta is strictly greater than 1.5 times the measured idle interval. The stationary reference delivered 600 callbacks in 10 seconds with a 17 ms p95.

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

Rust supplies 100,000 tracks grouped into 10,000 ten-track albums. Opening the midpoint exercises deep scroll offsets. Each run starts with a fresh cache, waits for populated rows at the midpoint, then scrolls 48 viewport heights down and back over ten seconds. The list travels 29,136 px in each direction and the grid travels 30,816 px. The table uses 36 px rows. The grid has seven approximately 183 px wide tiles per row at this window size. The first run in a mounted page measures an independent ten-second idle control after the initial fill. Later runs reuse that control and start with a new page cache.

Each report includes the raw idle and scroll intervals. The idle interval is the elapsed idle time divided by the number of intervals. The achieved rate is the number of scroll intervals divided by elapsed scroll time. The harness counts late callbacks individually and checks every visible item for loaded data. The former missed-60-Hz-slot estimate remains available as a separate diagnostic. The JSON also retains p50, p95 and p99 using nearest rank.

## Acceptance runs

| Run | View | Frames | Late | On time | Rate | Missing |
|---:|---|---:|---:|---:|---:|---:|
| [1](final/final-1-list.json) | List | 600 | 0 | 100.00% | 60.00 Hz | 0 |
| [1](final/final-1-grid.json) | Grid | 599 | 0 | 100.00% | 59.90 Hz | 0 |
| [2](final/final-2-list.json) | List | 600 | 0 | 100.00% | 60.00 Hz | 0 |
| [2](final/final-2-grid.json) | Grid | 600 | 0 | 100.00% | 60.00 Hz | 0 |
| [3](final/final-3-list.json) | List | 600 | 0 | 100.00% | 60.00 Hz | 0 |
| [3](final/final-3-grid.json) | Grid | 600 | 0 | 100.00% | 59.99 Hz | 0 |

The six consecutive runs alternated tracks and albums in one native window using a production frontend under `pnpm tauri dev`. The session control measured 600 intervals in 10,000 ms, giving a strict 25 ms cutoff. All 3,599 measured callbacks were on time. Every run fetched fresh Rust pages, reached 48 viewport heights from its midpoint and returned to the starting position. The document stayed visible according to WebKit. Focus had changed by screenshot time, so a separate foreground series below explicitly records focus and visibility. [System-wide pressure samples for these six runs](final/host-pressure.csv.gz). These are application callback rates. Physical presentation times were outside the measurement.

[Track screenshot](list-window.png) · [Album screenshot](grid-window.png)

## Foreground verification

| Run | View | Frames | Late | On time | Rate | Missing |
|---:|---|---:|---:|---:|---:|---:|
| [1](foreground/focus-1-list.json) | List | 600 | 1 | 99.83% | 59.93 Hz | 0 |
| [1](foreground/focus-1-grid.json) | Grid | 600 | 0 | 100.00% | 60.00 Hz | 0 |
| [2](foreground/focus-2-list.json) | List | 599 | 1 | 99.83% | 59.88 Hz | 0 |
| [2](foreground/focus-2-grid.json) | Grid | 600 | 2 | 99.67% | 59.96 Hz | 0 |
| [3](foreground/focus-3-list.json) | List | 601 | 0 | 100.00% | 60.03 Hz | 0 |
| [3](foreground/focus-3-grid.json) | Grid | 600 | 0 | 100.00% | 60.00 Hz | 0 |

The same final revision passed all six additional runs with the native window focused and visible from calibration through the last sample. A passive listener recorded focus, blur and visibility changes, with explicit observations at both ends. The inspector disconnected before calibration and reconnected after the sixth run to read the log. The 600 idle intervals averaged 16.670 ms. Both its cutoff of 25.005 ms and the historical cutoff of 25.000 ms classify the same four scroll intervals as late. [Window-state log](foreground/window-state.json) · [Host pressure](foreground/host-pressure.csv.gz)

## Diagnosis

The former grid moved one composited window containing all visible tiles every time its virtual row range advanced. Web Inspector recorded 387 paints in each ten-second gradient replay. The median paint clip was 1,751,040 px, over twice the 1280 × 642 viewport. In an A/B test, replacing only the gradient with a flat token reduced Skia worker CPU from 4.77–5.17% to 1.89–2.39%. Rust generated a page in 39–68 µs in those four traces. The two original-gradient traces had maximum GC pauses of 1.69 and 2.33 ms.

The fix anchors each retained item at its content coordinate. With the gradient restored, the two fixed-grid traces used 0.70% and 0.99% Skia worker CPU. Recorded paint time fell from 231–232 ms to 157–193 ms per fling. Inspector paint clips are bounding rectangles and do not count exact rasterized pixels.

A separate pressure test limited only the Tauri process tree to 30 ms of CPU per 100 ms. It used the same binary, viewport, album artwork, trajectory and local pages. The builds differed in tile positioning. The run order was before, after, after, before. The fixed renderer sustained higher callback rates in both passes. These intentionally constrained runs are diagnostic. The six acceptance runs used the ordinary desktop with the inspector detached and no imposed quota. [Controlled pressure test and raw intervals](quota-control.json.gz)

| Positioning | Frames | Late (>25 ms) | On time | Rate |
|---|---:|---:|---:|---:|
| Moving window | 475 | 61 | 87.16% | 47.42 Hz |
| Fixed tiles | 595 | 8 | 98.66% | 59.47 Hz |
| Fixed tiles | 577 | 24 | 95.84% | 57.69 Hz |
| Moving window | 478 | 68 | 85.77% | 47.72 Hz |

The old 582-frame run contains frame intervals alone. Its 26 late callbacks cannot be individually attributed to paint, GC, IPC or host scheduling. The experiments identify excess gradient repaint work as a reproducible source of pressure-sensitive grid lateness. The fixed renderer still experiences occasional external or unattributed stalls.

After the grid fix, one of the first three track runs missed the rule (7 late out of 527, maximum 481 ms). All three grid runs passed. The final renderer applies fixed content positions to tracks as well. [Intermediate track and grid runs](album-fix-runs/)

[All 13 historical traces rescored](historical.md) · [DisplayLink investigation and 180 Hz control](refresh.md) · [Timeline measurements](grid-timeline.json) · [Inspector event export](inspector-events.json.gz) · [Build and test excerpts](checks.txt) · [Keyboard checks](keyboard.txt)
