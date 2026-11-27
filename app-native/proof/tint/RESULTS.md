# N.13 artwork tint proof

All UI runs used `app/proof/tools/headless.sh`, a private Mutter session and
isolated XDG/profile directories. Captures use the local, disposable art fixture
run by the Navidrome binary copied from the development container (port 14533).
The performance mirror was synced from the development container on 127.0.0.1:4533;
its cover IDs and artwork were changed only in the private proof profile.

`capture.py` checks the switch, slider endpoints, scope persistence, true-colour
Now Playing cover, restoration after disabling, and a live Omarchy palette change
while Albums remains open. The screenshots cover tint off, Material light and dark,
Omarchy, the grid-only scope, and Settings. `fling.py` drives fast drags and releases
through the 8,003-album / 100,006-track mirror with local fixture artwork and logs
per-frame `AfterRendering` intervals with tint off and on. See `fling.json` for
sample counts, timing and load.

Validation:

- `just quick pp-app`: 48 passed, 0 failed, 1 ignored; 1 doc test passed. Includes
  linear Rec. 709 luminance, ramp endpoints and blending, original bytes at zero,
  cache-key revision/strength tests, offline cached-raster revision changes, and the grid-only player scope.
- `just quick patina-player-native`: clippy passed; 11 tests passed, 1 existing
  100k search benchmark ignored. The final run includes the For You
  revision-key and event-recovery adjustments.
- One `just check` invocation passed Rust fmt, clippy, workspace tests and
  `cargo deny` (advisories, bans, licences, sources all OK). It then failed because
  this fresh worktree had no UI dependencies (`svelte-kit: command not found`).
  After `pnpm install --frozen-lockfile`, `pnpm check` reported 0 errors and 0
  warnings, and `pnpm build` completed. The final cover-maths adjustment was made
  during that workspace run and separately checked by `just quick pp-app` above.

The release binary used for the grid timing was compiled before the later
Home/For You image-retention, offline-shelf cache, and event-recovery follow-ups were
added. The Albums grid and its online cover path are the same in both timing
samples; the final source was checked separately with the native and `pp-app`
targeted checks.

A corrected initial release sample is retained as `fling-high-load.json`: p95
18.684 ms off (max sampled load 5.26) and 22.085 ms on (load 7.52). The load
difference limits that comparison. A repeat at closer loads is in `fling.json`:
284 intervals per run; p50 16.706 ms off and 16.644 ms on; p95 18.828 ms off
and 18.624 ms on; maximum 21.340 ms off and 21.847 ms on; neither run had
intervals over 25 ms. Maximum sampled loads were 5.92 off and 5.64 on. The
trace records rendering intervals rather than presentation timestamps; only the
initial idle gap is excluded.

Reproduce the captures after building the native debug binary:

```sh
/usr/bin/python3 app-native/proof/art-server.py --prepare
PP_HEADLESS_SIZE=1280x800 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/tint/capture.py
```

For the fling comparison, first start the local development Navidrome and build
the native release binary once, then run:

```sh
PP_HEADLESS_SIZE=1280x800 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/tint/prepare-performance.py
PP_HEADLESS_SIZE=1280x800 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/tint/fling.py
```

Captures: [Settings](settings-1280x800.png),
[Albums off](albums-off-1280x800.png),
[Albums dark](albums-dark-1280x800.png),
[Albums light](albums-light-1280x800.png),
[Albums Omarchy](albums-omarchy-1280x800.png),
[Albums after live Omarchy change](albums-omarchy-changed-1280x800.png),
[Now Playing off](player-off-1280x800.png),
[Now Playing dark](player-dark-1280x800.png),
[Now Playing light](player-light-1280x800.png),
[Now Playing Omarchy](player-omarchy-1280x800.png), and
[Now Playing with grids-only scope](player-grids-only-1280x800.png).
