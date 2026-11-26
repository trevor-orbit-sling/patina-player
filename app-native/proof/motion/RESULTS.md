# Native motion proof

The component and album pass was captured at `9ab14b7` against the local Navidrome fixture. The proof used a private Mutter session with a 1744 × 921 virtual monitor set to 180 Hz. The stream delivered fewer frames than the monitor refresh rate. The strips show appearance and ordering without establishing 180 fps.

## Component and album pass

- `just native-interactions --phase playback-clicks --replay <private-profile>` exited 0. The playing and paused checks both reported that the track stayed unchanged through the sidebar, album tile, track row, transport, Now Playing, lyrics options, and settings. [Log](playback-clicks.txt) · [Playing](playback-clicks-playing.png) · [Paused](playback-clicks-paused.png)
- `PP_HEADLESS_SIZE=1744x921@180 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/motion/components.py target/debug/patina-player-native target/motion-integration/frames --replay <private-profile>` exited 0 and produced 27 strips. Load was 5.63–6.29. [Frame samples](component-frames.txt)
- `PP_HEADLESS_SIZE=1744x921@180 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/motion/idle.py <baseline-binary> target/debug/patina-player-native <output-json> --replay <private-profile>` compared the same paused player view after opening and closing the queue. The pre-motion build used 7 scheduler ticks in each 12-second sample at load 6.33–7.90. The component and album build used 8 and 7 ticks at load 7.07–7.72. That is 0.583% of one core before and 0.667% and 0.583% after. [Raw samples and binary hashes](component-idle.json)

| Scene | Light | Dark | Reduced motion |
| --- | --- | --- | --- |
| Press | [Strip](strips/press-light.webp) | [Strip](strips/press-dark.webp) | [Strip](strips/press-reduced.webp) |
| Album hover | [Strip](strips/tile-hover-light.webp) | [Strip](strips/tile-hover-dark.webp) | [Strip](strips/tile-hover-reduced.webp) |
| Favourite | [Strip](strips/heart-light.webp) | [Strip](strips/heart-dark.webp) | [Strip](strips/heart-reduced.webp) |
| Play and pause | [Strip](strips/play-pause-light.webp) | [Strip](strips/play-pause-dark.webp) | [Strip](strips/play-pause-reduced.webp) |
| Context menu | [Strip](strips/context-menu-light.webp) | [Strip](strips/context-menu-dark.webp) | [Strip](strips/context-menu-reduced.webp) |
| Stream quality popover | [Strip](strips/popover-light.webp) | [Strip](strips/popover-dark.webp) | [Strip](strips/popover-reduced.webp) |
| Toast | [Strip](strips/toast-light.webp) | [Strip](strips/toast-dark.webp) | [Strip](strips/toast-reduced.webp) |
| Queue drawer | [Strip](strips/queue-light.webp) | [Strip](strips/queue-dark.webp) | [Strip](strips/queue-reduced.webp) |
| Album cover glide | [Strip](strips/album-glide-light.webp) | [Strip](strips/album-glide-dark.webp) | [Strip](strips/album-glide-reduced.webp) |

Play and Pause use a crossfade and scale between the two glyphs. The paired images preserve the existing Slint button and its hit area.

## Now Playing cover

The cover grows from the transport thumbnail over 250 ms. Pointer Collapse sends it back to the same thumbnail. Reversing direction starts from the cover's current position and size. The destination controls accept input as soon as the route changes. Keyboard navigation switches directly, and reduced motion fades the artwork in place.

- `PP_HEADLESS_SIZE=1744x921@180 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/motion/now_playing.py <final-binary> <output-directory> --replay <private-profile>` captured both directions during playback at `698660d`. The input trace confirms pointer open, collapse, and reopen during the flight. A playback Mute click landed 161.9 ms after the opening click at one-minute load 2.56. [Input results](now-playing-input.txt) · [Capture samples](now-playing-timing.json)
- `PP_HEADLESS_SIZE=1744x921@180 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/motion/idle.py <top-bar-baseline-binary> <final-binary> <output-json> --replay <private-profile>` measured 5 and 6 scheduler ticks per 12-second sample in both builds, or 0.417–0.500% of one core. Load was 2.71–3.39 before and 2.67–3.55 after. [Raw samples and binary hashes](now-playing-idle.json)

| Mode | Grow | Collapse |
| --- | --- | --- |
| Light | [Strip](strips/now-playing-light.webp) | [Strip](strips/now-playing-collapse-light.webp) |
| Dark | [Strip](strips/now-playing-dark.webp) | [Strip](strips/now-playing-collapse-dark.webp) |
| Keyboard | [Strip](strips/now-playing-keyboard.webp) | [Strip](strips/now-playing-collapse-keyboard.webp) |
| Reduced motion | [Strip](strips/now-playing-reduced.webp) | [Strip](strips/now-playing-collapse-reduced.webp) |

[Rapid pointer reversal](strips/now-playing-reversal.webp)
