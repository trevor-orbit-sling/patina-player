# Patina Player application core

Use one cloneable `App` per profile. Pass the existing config and cache directories to
`App::open` to reuse the saved server accounts, library mirror, playback preferences and
view settings. The shell owns the Tokio runtime and the UI event loop. Open the profile
and call the async services on the runtime, then dispatch widget updates through the UI
toolkit's event loop.

Subscribe before reading initial snapshots. Call `activate().await` when the window is
ready to load a saved server. This warms playback and starts an incremental sync.
For MPRIS, notifications, and desktop theme hints, try `StartupCommand::forward()` before
opening the profile, then call `app.desktop().start(startup)` after subscribing. Handle
`Event::ShowWindow` on the UI thread.

```rust,no_run
use std::path::Path;
use pp_app::{App, BuildInfo, Event};
use tokio::{runtime::Handle, sync::broadcast::error::RecvError};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), pp_app::Failure> {
    let app = App::open(
        Path::new("profile"),
        Path::new("cache"),
        Handle::current(),
        BuildInfo::default(),
    )?;
    let mut events = app.subscribe();
    let albums = app.library().albums(None).await?;
    let mut player = app.player().state();
    println!("{} albums, player {:?}", albums.total, player.status);
    app.activate().await?;

    loop {
        match events.recv().await {
            Ok(Event::PlayerState(state)) => player = state.as_ref().clone(),
            Ok(Event::LibrarySync(status)) => println!("Library: {status:?}"),
            Err(RecvError::Lagged(_)) => player = app.player().state(),
            Err(RecvError::Closed) => break,
            _ => {}
        }
        println!("Player: {:?}", player.status);
    }
    Ok(())
}
```

- `server()` tests credentials, manages accounts, and controls permissions for server writes.
- `library()` reads, filters, and searches the local mirror and exposes sync status.
- `player()` controls playback, output, stream quality and waveform data. `queue()` reads
  and edits the queue by queue ID and restores a saved session.
- `theme()` returns a complete scheme with a revision and ARGB role access through
  `ThemePayload::role_argb("on-surface")`.
- `settings()` stores per-view values. `prefs()` manages preferences and caches.
- `info()` serves cached metadata and artist images. `lyrics()` takes a queue ID for
  retrieval and offset edits.
- `covers().bytes(id, size)` returns the cached encoded raster and MIME type.
  `covers().rgba(id, size)` returns row-major, unpremultiplied RGBA8 for
  `slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice`. Pass
  `&image.pixels, image.width, image.height`. Size caps the longest edge from
  1 to 2048 pixels. Images retain their aspect ratio and smaller sources keep
  their dimensions. Artist images from `Info::image` support both forms too.
- `spectrum().subscribe(bands, callback)` delivers frames from a worker, with one active
  subscription per app. Return `false` or pass the subscription ID to `unsubscribe`
  when the view closes.
- `diagnostics()` reads the redacted snapshot and logs and exports the debug bundle.
  `desktop()` owns window and panel persistence and decides whether closing hides the window.

The event channel is bounded. On `Lagged`, reread the snapshots for the views you own
and resume consuming events. Player and theme revisions let the UI discard stale
updates. Scope an asynchronous image result to the item, account, and size that
requested it before handing the result to a reused grid cell.
