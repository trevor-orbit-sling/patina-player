# Native browse screens

The Svelte routes and shared components in `app/src` are the reference. Each native route requests the local mirror through `pp-app`. The browse preview uses the same Material roles and components as the native shell.

| Screen | Svelte reference | Native behaviour |
| --- | --- | --- |
| Home | `routes/+page.svelte` | Recently added, recently played, favourites and random picks. Shelf controls, Shuffle all, single-click album navigation, and play/queue actions. Mixes uses the account’s existing playlists. |
| Albums | `routes/albums/+page.svelte`, `Browser.svelte` | Bounded grid and list, async sized covers, size slider, saved sort and view, text and favourites/lossless filters, genre scope, single-click detail and separate playback actions. |
| Artists | `PeoplePage.svelte` | Circular artist artwork, counts, text filter, grid/list, size, sort, open artist and queue actions. |
| Album artists | `PeoplePage.svelte` | The same controls over the core’s album-artist projection. |
| Genres | `routes/genres/+page.svelte` | Grid/list, size, sort by name or counts, filter, genre navigation and playback actions. |
| Tracks | `routes/tracks/+page.svelte`, `TrackTable.svelte` | Bounded table with saved column widths and order, sortable headings, text and favourites/lossless filters, Ctrl/Shift selection, queue actions, album/artist navigation, and pointer drag to an open queue. |
| Playlists | `routes/playlists/+page.svelte` | Grid/list, size, sort, filter, track count and duration, detail and queue actions. |
| Album | `routes/album/+page.svelte` | Cover, facts, artist and genre navigation, native track order, track reveal from Jump, play/shuffle/next/add actions. |
| Artist | `routes/artist/+page.svelte`, `InfoPopover.svelte` | Header, album shelf, sortable tracks, playback actions, and account-scoped `pp-app` biography, similar artists and reference links. |
| Genre | `routes/albums/+page.svelte?genre=…` | Routes to a named, removable genre scope over the album browser, keeping browse controls and album actions. |
| Playlist | `routes/playlist/+page.svelte` | Cover fallback, facts, server track order including duplicates, play/next/add actions. |
| Jump | `Jump.svelte`, `jump.ts` | Immediate Ctrl+K popup, local search with Top hit and typed result groups, recent items and actions, group navigation, modifier actions and Escape focus restore. |
| Queue | `QueuePanel.svelte`, `QueueList.svelte` | Now playing and Next up, virtual next-up rows, pointer and keyboard reorder, play/remove/clear, track drop and item navigation. |

The reusable viewport allocates visible cells plus overscan. The catalogue and track readers retain a bounded page of metadata around that viewport and coalesce superseded scroll reads. Cover work stays off the UI thread and carries the account, item, request and size identity through delivery.

## Remaining parity details

- The Artist album strip shows the first 32 records. The Svelte detail includes the entire album collection.
- The column menu supports sizing, sorting and order. The Svelte menu also has a per-column hide/show preference.
- Upcoming queue rows use the missing-cover glyph. The current row shares the transport’s cover.
- Save as playlist depends on a playlist-write endpoint. The current core only reads playlists.
- Jump includes browser navigation, playback, queue and settings actions. The Open Now Playing action belongs to the Now Playing slice.

## Reproduce

Run only in the private Mutter harness against the local 4533 dev server.

```sh
just quick patina-player-native
cargo build -p patina-player-native
app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/browse/run.py
app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/browse/interaction.py
app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/browse/focus_walk.py
PP_BROWSE_FLING_SMOKE=1 PP_HEADLESS_SIZE=1920x1200@180 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/browse/fling.py
PP_HEADLESS_SIZE=1920x1200@180 app/proof/tools/headless.sh /usr/bin/python3 app-native/proof/browse/fling.py
git merge --no-edit main
just check
```

The proof inserts synthetic long titles, CJK, emoji, artwork and a playlist into its isolated mirror after the real startup sync. The dev server is unchanged. The queue exercises playable tracks from the dev corpus. The frame probe reports Wayland frame callbacks and counts presentation feedback separately.
