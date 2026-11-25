# N.5 native browse verification

The isolated dev Navidrome sync returned 8,003 albums and 100,006 tracks. The proof added one long-title album, artist, genre, playlist and track to the private mirror only. The largest native views reported 8,004 albums and 100,007 tracks.

## Screen and focus captures

Each screen has Light, Dark and Black captures at 1280×800 and 1744×921. The links below select Dark at the larger size. The other captures use the same filename pattern in [screens](screens/).

| Screen | Normal capture | Keyboard focus |
| --- | --- | --- |
| Home | [Home](screens/home-dark-1744x921.png) | [Album tile and play badge](screens/home-keyboard.png) |
| Albums | [Albums](screens/albums-dark-1744x921.png) | [Browser controls](screens/albums-keyboard.png) |
| Artists | [Artists](screens/artists-dark-1744x921.png) | [Browser controls](screens/artists-keyboard.png) |
| Album artists | [Album artists](screens/album-artists-dark-1744x921.png) | [Browser controls](screens/album-artists-keyboard.png) |
| Genres | [Genres](screens/genres-dark-1744x921.png) | [Genre row](screens/genres-keyboard.png) |
| Tracks | [Tracks](screens/tracks-dark-1744x921.png) | [Range selection](screens/tracks-keyboard-selection.png) |
| Playlists | [Playlists](screens/playlists-dark-1744x921.png) | [Playlist row](screens/playlists-keyboard.png) |
| Album detail | [Album](screens/album-dark-1744x921.png) | [Play album](screens/album-keyboard.png) |
| Artist detail | [Artist](screens/artist-dark-1744x921.png) | [Artist information](screens/artist-keyboard.png) |
| Genre detail | [Genre](screens/genre-dark-1744x921.png) | [Filter albums](screens/genre-keyboard.png) |
| Playlist detail | [Playlist](screens/playlist-dark-1744x921.png) | [Play playlist](screens/playlist-keyboard.png) |
| Jump | [Jump](screens/jump-dark-1744x921.png) | [Tab between groups](screens/jump-tab-focus.png) |
| Queue | [Queue](screens/queue-dark-1744x921.png) | [Next up](screens/queue-keyboard.png) |

## Behaviours checked

- Jump changed groups with Tab, opened an album at the chosen track with Enter, remembered the jump, and returned visible focus to the filter after Escape. Shift+Enter played the hit, Ctrl+Enter added it next, and Alt+Enter added it to the end.
- The track table selected a two-row range using Shift+Down. End loaded the final virtual row at position 100,007.
- A pointer drag changed the Next up order. Dragging a filtered table row into the queue added the track. Clearing the queue produced the [empty state](screens/queue-empty.png).
- Each catalogue showed its no-match state. Tracks showed [No tracks match](screens/tracks-no-match.png) with both text and favourites filters. Clearing the favourites filter restored the list.
- The [album error banner](screens/albums-read-error.png) appeared while the isolated mirror was unavailable and the catalogue recovered via Try again.
- The [artist information capture](screens/artist-information.png) shows the identity and loading state during a server lookup.
- The suite captured long CJK and emoji titles in the list, grid, table, detail and Jump. The full matrix uses loaded states. Independent loading, empty and error captures for every screen remain incomplete.

## Scroll and memory

A pointer fling in the private 180 Hz Mutter session advanced the Albums grid and loaded a new window of cards. See the [post-fling capture](screens/albums-after-fling.png).

Two pacing probes confirmed the virtual monitor’s 180 Hz mode. Host load stayed at or above 8 for both waits, so the probes obtained no qualifying frame-interval or post-fling PSS sample. The [probe result](pacing.json) records the gating outcome. Release-mode pacing and memory remain unverified.

## Commands

`git merge --no-edit main` returned `Already up to date.`

`just check` exited 0. Workspace formatting and Clippy completed, and workspace tests reported 94 passed, 0 failed and 12 ignored. Cargo Deny reported `advisories ok, bans ok, licenses ok, sources ok`. Svelte Check reported `0 errors and 0 warnings`, and the static production build completed.

`just quick patina-player-native` passed after the browse refinements. The native navigation test reported `1 passed; 0 failed`. A debug `cargo build -p patina-player-native` completed for the final proof runs.

See [PARITY.md](PARITY.md) for the route-by-route checklist, remaining differences and proof commands.
