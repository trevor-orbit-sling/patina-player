# Native interaction regression (N.5 and Now Playing plan §§8–9)

Run `just native-interactions` on the Fedora development machine with the seeded local Navidrome available at `127.0.0.1:4533`. If the fixture is missing, use `just navidrome-up` and `just navidrome-seed` first. The default run imports the full development library into a fresh mirror. The build is a debug build under the repository-wide cargo lock.

The walkthrough runs through `tools/proof/headless.sh` with a private Mutter compositor, D-Bus session, keyring, PipeWire null sink and XDG profile. It signs in via the visible onboarding form, restores the three real Sine Suite tracks, and adds a playlist to the proof's SQLite mirror. The test logs and screenshots are written under the `target/native-proof/interaction-pp-headless-*` path printed at launch. The profile and audio output are independent of the operator's desktop session. The server URL is limited to the local development fixture.

`mutter_input.py` sends real pointer moves, button presses, wheel input and drags. Clicks hold the button for 110 ms by default. The walkthrough uses AT-SPI for control geometry and state, the private MPRIS service for playback and seek readback, and the private profile for persisted preferences. Seek checks require a MPRIS `Seeked` signal as well as the resulting position. The walkthrough never invokes an AT-SPI activation method. Assertions fail the command when the expected effect is missing.

The default run covers:

- N.11 custom top bar. `just native-interactions --phase topbar` checks the 40 px header, scroll tint, Now Playing fade and reveal, hover, keyboard, open lyrics menu, window drag and double-click. It edits the seven controls from both entry points, checks button actions, reorders, restarts and resets in light and dark at 1744×921. The four-minute dev track uses a bundled cover in the isolated cache. [Light and dark captures](top-bar/).

- For You shelves from a dated history fixture, tile navigation during playback and while paused, shelf play/shuffle/queue, and the playing equaliser, keyboard focus and neutral multi-selection fill. Run this group with `just native-interactions --phase for-you`.
- The Next up preview plays its displayed track. The server switcher shows recent dev-server traffic and updates as the requests expire. Run `just native-interactions --phase server-activity`.
- Onboarding, the title bar's drag and window menu, maximise and restore, and the navigation history.
- Playback regression on the short Sine Suite and four-minute Shared Voices fixtures. Sidebar, album tile, track row, transport, Now Playing, lyrics cog and Settings clicks run while Shared Voices is playing and again while paused. The checks use 80, 110 and 150 ms holds, verify the visible action and reject unintended seeks or playback restarts. A Settings tab keeps its press while history changes the panel below it.
- A balanced cover view with a compact status and settings button on tracks without lyrics. Now Playing and compact transport playback, shuffle, repeat, mute, volume and seek, popover selection and dismissal, collapse, Escape and the "Next up" action.
- Next up and Next accept clicks, double-clicks and drags off. Replacing or removing the pressed model during the gesture leaves the transport, waveform and navigation interactive. Album and artist actions in the info popover accept the first subsequent track selection, keyboard move, context click and double-click. The album proof compares keyboard and pointer selection pixels and checks the actual cached row art.
- The docked queue alongside an operable waveform, narrow outside dismissal, queue reordering and a track drop into the queue.
- Jump result activation and dismissal, Home, grid and list browsing, filter controls, track table selection and context actions, album, artist, genre and playlist routes.
- The server switcher, the connection editor and confirmation dialog, every Settings tab, style failure feedback and dismissible diagnostic toasts.
- A synced fixture based on the approved mockup. It selects Lyrics left, Over colour and Under cover from Settings, seeks from the waveform and the next lyric cue, opens the floating menu by keyboard and pointer, changes layout, scrolls and resumes follow, adjusts the offset, and exits with Escape and Collapse. It also exercises automatic cue advancement and keyboard seeking, plus a 400-line CJK fixture at 900×600 with reduced motion.

For a local retest after the initial mirror sync, run `just native-interactions --replay <printed-profile-basename>`. Replay is restricted to this proof's directories under `target/native-proof` and verifies the saved server address. For development, `--phase narrow`, `--phase library` and `--phase settings` limit the walk. `just native-interactions --phase lyrics` runs the synced fixtures in the private compositor without syncing the library. The default command uses a fresh profile and runs all phases.

## Listening controls and motion

Run the focused checks with the seeded local library. After building once, use the same debug binaries for the remaining checks. The visual scripts write captures and strips to the proof directory by default.

```sh
just native-interactions --phase listening
export PP_HEADLESS_SIZE=1744x921 OPENBLAS_NUM_THREADS=1
tools/proof/headless.sh /usr/bin/python3 app-native/proof/interactions.py --phase lyrics
tools/proof/headless.sh /usr/bin/python3 app-native/proof/np3/listening.py
tools/proof/headless.sh /usr/bin/python3 app-native/proof/np3/visual.py wrap
tools/proof/headless.sh /usr/bin/python3 app-native/proof/np3/visual.py changes
```

- The [queue walkthrough](listening/undo.webp) removes one upcoming track, presses Ctrl+Z in the queue, clears the queue and clicks Undo. MPRIS confirms the paused state and saved position. The playback worker tests cover duplicate recordings, removing the current track, preserving the decoder and rejecting stale edits.
- At 900×600 the [compact transport](listening/compact-seek.webp) and [Now Playing](listening/volume.webp) report volume through MPRIS. The pointer moves along the waveform while held. Its time label changes before the first seek signal, which arrives on release.
- The [synced fixture](listening/follow.webp) seeks twice within the same cue and samples the same row during automatic playback. Its height stays constant. The run showed intermediate positions with motion enabled and only the start and end positions with reduced motion. The test does not measure display refresh rate.
- The wrap test checks [Latin and Japanese text](listening/wrapped.webp) at 1744×921 and 1000×700. The transition test follows the play glyph in every captured frame. The waveform stays in place while lyrics load, then the player [folds the empty column](listening/track-change-1.webp) or [restores the reading view](listening/track-change-2.webp) when the result arrives.

## Now Playing v2 captures

The [mockup proof directory](../../design/mockups/proof) contains warm-cover PNGs for the native A/B/C layouts in light and dark at 1744×921. The native fixture uses the approved mockup's track, cover and timed cues with the app's Slint components and theme engine.

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 just cargo build -p patina-player-native --example np_fixture
PP_HEADLESS_SIZE=1744x921 tools/proof/headless.sh /usr/bin/python3 app-native/proof/now-playing/v2_matrix.py
```

The v2 walkthrough checks the persisted migration from Immersive to Over colour. The native migration unit test also covers Split, which maps to Lyrics left. The synced fixture covers cue playback, waveform click and drag, cue click, lyric visibility, full-list scrolling, offset and exit for all three layouts.

## Original interaction audit

- A desktop-width Now Playing drawer was painted over the control column. At 1280×800 the exposed waveform accepted a click at 42% and moved to 2.52 s. With the queue open, a click at 82% should have sought to 4.92 s and left the position at 2.52 s. The dock now reserves its own width.
- At 900×600, a diagonal drag ending at 76% took the position to 1.99 s, short of the 4.56 s destination. The outer Flickable took over for vertical panning. The player keeps wheel scrolling at this size and leaves button and seek drags with their controls.
- The same panning conflict in Playback settings stopped a ReplayGain preamp drag at −3.21 dB before its 9 dB destination. Settings retains wheel and scrollbar scrolling and leaves the drag to the slider.
- In the long-title Split fixture, the progress target occupied y=391–423 and the lyrics pane started above it. A click intended to seek to 496 s reached a lyric cue and sought to 94 s. Split now measures the controls' height before placing the spectrum and lyrics. The title has a bounded region and a tooltip with the full text.
- The waveform expanded from a short loading bar as peak data arrived, moving nearby targets. It now reserves its height from the initial layout. Slider and scrollbar intents also preserve their bindings to app state. Playback sliders preview a scrub locally and commit a single seek on release.
- An outside click on an open Slint popover is consumed by dismissal. Quality and Now Playing info popovers now provide explicit close controls with focus return. Escape dismisses the top layer. After dismissal, collapse takes the listener back to the library.

## Verification

The complete replay on the audited build exited 0 with 19 passing interaction groups. Fresh-profile onboarding also reached Home using the same pointer driver and the local Navidrome account.

```text
PASS seek while queue is open
PASS queue menu/clear, compact transport, seek and playback
PASS server switcher, server editor and confirmation, settings tabs, toggles, style error and toast
PASS diagonal seek at minimum size
PASS narrow queue outside dismissal and collapse
PASS synced-lyric wheel, cue seek, offset and dismiss
```

The long-title fixture recorded `FIXTURE_SEEK 496.0` for the waveform click and then `FIXTURE_SEEK 104.0` for the lyric cue. Its baseline recorded `FIXTURE_SEEK 94.0` for the waveform click.

- Split lyrics and playback controls [before](interaction-audit/split-overlap-before.webp) and [after](interaction-audit/split-controls-after.webp)
- [Docked queue and waveform at 1280×800](interaction-audit/now-playing-queue.webp)
- [Seek at 900×600](interaction-audit/narrow-seek.webp)

The walk uses one local account and exercises the controls available on that fixture. Alternate server capabilities, destructive confirmations and every settings permutation remain outside the automated coverage.

## Returning from Now Playing

`just native-interactions --phase now-playing-exit` enters through the transport cover and Ctrl+N. It opens both kinds of popover and seeks before leaving via Collapse, Escape and Back. After each exit, it checks the first sidebar click, an album tile, a compact transport seek and Settings. It also exercises Jump navigation while a quality popover is open and collapse with the queue open at 900×600. The `lyrics` phase covers showing and hiding synced lyrics and leaving Now Playing with each layout active. The default run includes both phases.

At 900×600 the old route carried the open queue into Albums, and its outside-dismiss surface consumed the first tile click. The regression expects that click to open the album. Navigation now closes the overlay queue, clears the player’s transient state and dismisses outstanding window popups before changing routes. A docked queue keeps its reserved space.

The same first tile click in the isolated 900×600 session [before the fix](interaction-audit/now-playing-exit-before.webp) and [after the fix](interaction-audit/now-playing-exit-after.webp).

## Input tracing and click fuzz

Run `just native-interactions --phase input` to exercise both trace controls, the developer Input panel, hit-area outlines and the About recording. The proof verifies that tracing starts off, checks the ZIP contents and permissions, then reads the trace again after turning it off. The captures show the [live input panel](input-audit/input-overlay.png) and the [window image extracted from the ZIP](input-audit/bug-report-window.png).

`just native-interactions --phase playback-clicks` checks the regression on its own. It verifies that `PATINA_DEBUG_INPUT=1` records trace events under the standard proof log filter. The saved broken release dropped six of six album clicks while playing and accepted six of six while paused. Slint replaced the virtual delegates when the layout recalculated the same integer repeater count. Publishing that count only when it changes preserves the press. See the [before and after trace](playback-clicks/results.txt) and the lyrics cog open [while playing](playback-clicks/playing.png) and [while paused](playback-clicks/paused.png).

`just native-interactions --phase input-fuzz` uses seed `20261126` to shuffle the visible AT-SPI control centres from the library pages, detail pages, Settings tabs, Now Playing, Quality, Queue and Jump. It drives Mutter with 80–150 ms holds during real playback and checks the next known control by opening and closing Jump through the pointer. `--paused` runs the same sweep with playback paused. `--phase input-replacement` holds a Jump result while keyboard input replaces the model. `--phase input-badge` isolates the cold and hovered album-tile presses. All phases can reuse a synced local proof profile with `--replay`.

`just native-interactions --phase refocus` runs during local Navidrome playback and is included in the default walk. A second GTK Wayland client takes focus inside the private compositor. The proof returns to Patina by clicking and by Alt+Tab, with and without motion after keyboard return. It repeats the stationary case while paused. For normal, maximised and edge-resized windows, it compares the last compositor coordinates before the first press with the Slint input trace and verifies the clicked sidebar page.

Two reproduced click paths are covered by dedicated checks. The developer panel formerly let a background click reach **Record a bug** underneath it. Shared floating surfaces now consume input within their face. The album tile's transparent play badge formerly started playback as soon as the pointer entered its corner. The badge keeps ownership of the gesture and forwards it to the tile when it was still hidden at press time.

During fuzzing, opening Jump after an album-to-artist click stopped the app at `winitwindowadapter.rs:1593` with `RefCell already borrowed`. Slint can mount popup items while AccessKit reads its tree. Menus, dialogs, Jump, Quality and credit popovers now defer their initial focus, and the window shortcut opens Jump after the Winit event filter returns. `--phase input-focus` replays the path four times with AT-SPI active.

`--phase input-cover` injects a missing cover ID into the private mirror, visits the album repeatedly through Jump and counts the matching 185-byte response from local Navidrome. The normal credit-exit proof also checks that track rows can reuse a cached larger thumbnail while the network source returns missing art.

The shuffled sweep and `--fuzz-surface Playlist` replay sent 422 presses/releases across 24 named surfaces. The trace acknowledged 385 of those gestures, and every surface passed its follow-up Jump click. The sweep checks the points visible at the start of each surface. A prior action can remove, disable or move a control before its point is sampled. Separate phases verify the trace toggle and the server removal confirmation.

The server switcher replay traced the visible **Close server switcher** click to the popover background. The fallback is now explicitly below forwarded children, so nested anchors keep their visible controls above it.

The Now Playing v3 lyrics fixture exercises keyboard and pointer access to the floating cog, layout and timing changes in its quick menu, outside dismissal and full-list scrolling. It also checks that track changes preserve the reading layout and that cues advance in the narrow CJK fixture.
