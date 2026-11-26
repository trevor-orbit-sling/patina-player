# Native Now Playing v3 proof

All captures and input came from isolated Mutter, D-Bus, PipeWire and XDG sessions on Fedora. The pointer walkthrough used the local Navidrome library at `127.0.0.1:4533`. The visual fixture loads the two Still Weather covers and synced cues from the approved mockup.

## Screenshots

| Theme | Bright cover | Dark cover |
| --- | --- | --- |
| Light | [Warm](light-warm.png) | [Cool](light-cool.png) |
| Dark | [Warm](dark-warm.png) | [Cool](dark-cool.png) |
| Black | [Warm](black-warm.png) | [Cool](black-cool.png) |

Each theme capture is 1744×921. The floating [lyrics options](lyrics-options.png) appear over the bright cover. The matrix proof compares the cog pixels before hover, during hover and keyboard focus, and after focus and pointer leave. The contrast bound against a white cover across five colour seeds was 6.57:1 in light and 5.00:1 in dark and black.

| Window | Active Latin line | Active CJK line | Measured active row height |
| --- | --- | --- | --- |
| 1744×921 | [Latin](wrap-1744x921-latin.png) | [CJK](wrap-1744x921-cjk.png) | 196 px |
| 1000×700 | [Latin](wrap-1000x700-latin.png) | [CJK](wrap-1000x700-cjk.png) | 120 px |

The wrap proof measures the accessible bounds against the column, then checks the painted ink on the active cue and both neighbours. It checks the gap between rows, repeats after selecting the CJK cue and exercises keyboard browsing and resuming follow.

The 30 fps recordings checked the lyrics header in every frame. [Synced to empty](track-change-1.webp) retained the header in 50 frames, including six intermediate cover frames. [Empty to synced](track-change-2.webp) retained it in 49 frames, including five intermediate cover frames. Both transitions were initiated by clicking Next up. The [drift strip](drift.webp) covers 44 seconds and magnifies the same background detail beneath every frame. The mean absolute colour change in that detail was 2.83 on a 0–255 scale. Pausing, disabling Moving background and enabling reduced motion each produced identical background pixels in successive captures.

The [pointer selection](album-pointer.png) and [keyboard selection](album-keyboard.png) captures show the same album row. The walkthrough compares pixels along the row perimeter and compares the thumbnail with its album artwork. It also presses and holds Next up and Next while the private MPRIS service changes or removes the pressed queue item.

## Release CPU

The native release player ran maximized at 1744×921 with the spectrum disabled, playing cached 90-second pink noise through a private PipeWire null sink. Each trial started a fresh process and profile session state. CPU is the sum of user and system process ticks divided by elapsed time and expressed as a percentage of one core. Each trial also compared a background crop across the sample interval. The crop changed during both moving trials and was pixel-identical during both static trials.

| Trial | Moving background | Elapsed | CPU, one core | One-minute load range |
| --- | --- | ---: | ---: | ---: |
| 1 | On | 12.001 s | 4.083% | 7.25–7.57 |
| 2 | Off | 12.001 s | 1.583% | 7.28–7.56 |
| 3 | Off | 12.001 s | 1.500% | 7.17–7.65 |
| 4 | On | 12.001 s | 4.333% | 7.00–7.40 |

Mean CPU was **4.21% on** and **1.54% off**, a difference of **2.67 percentage points of one core**. Each accepted observation was below load 8. The [raw samples](cpu.json) include per-second load, background pixel differences and the release executable SHA-256.

## Integrated verification

`just native-interactions --replay interaction-pp-headless-np3-final` exited 0 with [43 passing groups](interactions.txt). This reused a previously onboarded isolated dev account. The minimum-size cue test resized the actual client to 900×600 and observed its live active-line counter.

`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 just check` exited 0. Workspace formatting, Clippy and 120 Rust tests passed. Cargo deny passed its advisory, ban, licence and source checks. Svelte reported zero errors and zero warnings, and the production web build completed.

## Reproduction

Use the machine-wide build lock. After the interaction walk has exited, copy its isolated profile data into the CPU proof directory. The CPU script verifies the database's server address before starting the player.

```sh
just native-interactions
for part in matrix wrap changes drift; do
    PP_HEADLESS_SIZE=1744x921 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/np3/visual.py "$part"
done
python3 app-native/proof/np3/contrast.py
just cargo build --release -p patina-player-native --bin patina-player-native
mkdir -p target/native-proof/np3-cpu
: "${PROOF_PROFILE:?Set PROOF_PROFILE to the private interaction directory printed by the completed walk}"
cp -a --reflink=auto "$PROOF_PROFILE"/{config,data} target/native-proof/np3-cpu/
PP_HEADLESS_SIZE=1744x921 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/np3/cpu.py
```
