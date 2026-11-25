# Native shell

`patina-player-native` runs Slint on the main thread. Tokio opens the profile, subscribes to pp-app, takes snapshots, then activates the saved account. The profile and cache use the same XDG application ID as Tauri. `PATINA_CONFIG_DIR` selects an independent profile including its cache. The desktop service owns single-instance forwarding, MPRIS, portal changes and Omarchy watching.

## Add a page

1. Add `ui/pages/<page>.slint`. Import controls and tokens from `crates/pp-ui/ui/patina.slint`. Declare the page's view model and intent callbacks in its own exported Slint global.
2. Add `src/pages/<page>.rs` with `pub fn install(ui: &pp_ui::MainWindow, ctx: &crate::Context)`. The build script discovers modules in this directory. Install callbacks at startup and request page data when the component mounts. Clone `Context` into callbacks. Use `ctx.submit(|app, view| async move { ... })` to call pp-app, then `view.update(move |ui| { ... })` to install models and pixels on the Slint thread. Intents execute in submission order. For long background reads, spawn from the worker and validate the account and item identity when delivering results.
3. Register the component in **ui/registry.slint**, the only shared page file. Import the component, export its global and model types, and add the route to `PageHost`. Claim its matching fallback there. Navigate with `Shell.navigate(page, id)`. The stack stores both fields. The sidebar reserves routes for Albums, Artists, Album artists, Genres, Tracks, Playlists and Playlist. Album opens with a library ID. Settings uses its second field for the tab.

`ui/main.slint` owns window chrome and the overlay layer. `ui/chrome.slint` composes the sidebar, queue and transport. `src/events.rs` reduces core events and resnapshots on broadcast lag. `src/transport.rs` owns the compact player and its asynchronous art and waveform requests. Page code can read the shared Playback and Shell globals. The core owns the network, library, keyring, persistence, audio and theme decisions.

The pp-ui `shell` feature compiles the registered window alongside the component host, and also the gallery when both features are enabled. All windows share the one generated Slint module in pp-ui. The binary and its build script forbid unsafe code.

Use `just quick patina-player-native` for the inner loop. Launch interactive proofs through `app/proof/tools/headless.sh` with private XDG directories and a private session bus.

Pages can bind to `Shell.library-revision` to refresh after a mirror update and to `Connection.active-id` to discard results from an old account. Native shortcuts and window operations are installed once per window. Wayland supplies the logical size and retains control of absolute placement. On backends which expose a position, the close checkpoint includes it.
