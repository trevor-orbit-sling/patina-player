//! Exercise a real Shuffle all refill against the private proof profile and local dev server.
use pp_app::{App, BuildInfo};
use std::{collections::HashSet, path::PathBuf, time::Duration};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(std::env::var("PP_HEADLESS").as_deref(), Ok("1"));
    let config = PathBuf::from(std::env::var_os("PATINA_CONFIG_DIR").unwrap());
    let app = App::open(
        &config,
        &config.join("cache"),
        tokio::runtime::Handle::current(),
        BuildInfo::default(),
    )?;
    let servers = app.server().list();
    assert_eq!(servers.len(), 1);
    assert!(servers[0].url.starts_with("http://127.0.0.1:4533"));
    app.activate().await?;
    for _ in 0..180 {
        if app.library().tracks(None).await?.total > 600 {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let total = app.library().tracks(None).await?.total;
    assert!(total > 600, "proof library only has {total} tracks");
    let mut prefs = app.prefs().get();
    prefs.shuffle.avoid_recent_days = 0;
    prefs.shuffle.endless = true;
    prefs.shuffle.skip_duplicates = false;
    app.prefs().set(prefs).await?;
    app.player().shuffle_all().await?;
    let before = app.queue().items().await?;
    assert_eq!(before.len(), 500);
    app.queue().play_item(before[480].queue_id.clone()).await?;
    let mut after = Vec::new();
    for _ in 0..200 {
        after = app.queue().items().await?;
        if after.len() > 500 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(after.len(), 1000, "refill did not append the next batch");
    let ids: HashSet<_> = after.iter().map(|row| &row.track.id).collect();
    assert_eq!(ids.len(), after.len(), "refill repeated a track");
    println!(
        "refill: {} -> {} tracks with 19 remaining; {} unique IDs",
        before.len(),
        after.len(),
        ids.len()
    );
    Ok(())
}
