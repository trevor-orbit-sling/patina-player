//! A mutable protocol fixture covers changes we cannot safely induce in the
//! shared 100k container (album removal, malformed pages and track-only rescans).
use pp_library::*;
use pp_subsonic::{AuthMode, Client, MemoryStore, Secret};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use url::Url;

struct Catalog {
    albums: Vec<Value>,
    scan: u32,
    fail_last_page: bool,
    rescan_on_last_page: bool,
    detail_calls: Vec<String>,
}
fn track(id: &str, title: &str, plays: u32) -> Value {
    json!({"id":id,"albumId":"a","title":title,"playCount":plays,"track":3,"discNumber":2,
        "duration":202,"bitRate":1000,"suffix":"flac","samplingRate":96000,"bitDepth":24,
        "albumArtists":[{"id":"aa","name":"Orchestra"}],"musicBrainzId":"mb-track",
        "artists":[{"id":"x","name":"Björk"},{"id":"y","name":"Guest"}],"genres":[{"name":"Soul"},{"name":"Jazz"}],
        "replayGain":{"trackGain":-4.1,"albumPeak":0.98},"contributors":[{"role":"composer","artist":{"id":"c","name":"Sakamoto"}}]})
}
impl Catalog {
    fn new() -> Self {
        Self {
            albums: vec![
                json!({"id":"a","name":"Été à 東京","artistId":"aa","artist":"Orchestra","songCount":3,"starred":"2020-01-01","played":"2021-01-01","created":"2020-01-01",
            "song":[track("one","Café au lait",1),track("two","Café noir",9),track("three","東京の夜",2)]}),
                json!({"id":"b","name":"Elsewhere","songCount":1,"song":[{"id":"four","title":"Elsewhere","albumId":"b"}]}),
            ],
            scan: 1,
            fail_last_page: false,
            rescan_on_last_page: false,
            detail_calls: vec![],
        }
    }
    fn body(&mut self, url: &Url) -> Value {
        let p: std::collections::HashMap<_, _> = url.query_pairs().collect();
        let offset = |param: &str| {
            p.get(param)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0)
        };
        let mut body =
            json!({"status":"ok","version":"1.16.1","type":"navidrome","openSubsonic":true});
        match url
            .path()
            .trim_start_matches("/rest/")
            .trim_end_matches(".view")
        {
            "ping" => (),
            "getOpenSubsonicExtensions" => body["openSubsonicExtensions"] = json!([]),
            "getIndexes" => body["indexes"] = json!({"lastModified":self.scan}),
            "getScanStatus" => {
                body["scanStatus"] = json!({"scanning":false,"lastScan":self.scan.to_string()})
            }
            "getArtists" => {
                body["artists"] = json!({"index":[{"artist":[{"id":"aa","name":"Orchestra"},{"id":"x","name":"Björk"}]}]})
            }
            "getGenres" => body["genres"] = json!({"genre":[{"value":"Jazz"},{"value":"Soul"}]}),
            "getPlaylists" => {
                body["playlists"] =
                    json!({"playlist":[{"id":"p","name":"Late Night","changed":"2020"}]})
            }
            "getPlaylist" => {
                body["playlist"] = json!({"id":"p","name":"Late Night","songCount":3,"entry":[self.albums[0]["song"][1],self.albums[0]["song"][0],self.albums[0]["song"][1]]})
            }
            "getStarred2" => body["starred2"] = json!({"album":[self.albums[0]]}),
            "search3" => {
                body["searchResult3"] = json!({"song":self.albums.iter().flat_map(|a|a["song"].as_array().unwrap()).skip(offset("songOffset")).take(2).collect::<Vec<_>>()})
            }
            "getAlbumList2" => {
                let offset = offset("offset");
                let page = self
                    .albums
                    .iter()
                    .skip(offset)
                    .take(1)
                    .cloned()
                    .map(|mut a| {
                        a.as_object_mut().unwrap().remove("song");
                        a
                    })
                    .collect::<Vec<_>>();
                if page.is_empty() && std::mem::take(&mut self.rescan_on_last_page) {
                    self.scan += 1;
                }
                if self.fail_last_page && page.is_empty() {
                    body["status"] = json!("failed");
                    body["error"] = json!({"code":70,"message":"scan interrupted"});
                } else {
                    body["albumList2"] = json!({"album":page});
                }
            }
            "getAlbum" => {
                let id = p["id"].to_string();
                self.detail_calls.push(id.clone());
                body["album"] = self.albums.iter().find(|a| a["id"] == id).unwrap().clone();
            }
            _ => panic!("unexpected method"),
        }
        json!({"subsonic-response":body})
    }
}
#[tokio::test]
async fn reconcile_and_read_offline() {
    let catalog = Arc::new(Mutex::new(Catalog::new()));
    let remote = catalog.clone();
    let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let serve = server.clone();
    let address = format!("http://{}", server.server_addr());
    let thread = std::thread::spawn(move || {
        while let Ok(req) = serve.recv() {
            let url = Url::parse("http://localhost")
                .unwrap()
                .join(req.url())
                .unwrap();
            let body = remote.lock().unwrap().body(&url);
            req.respond(tiny_http::Response::from_string(body.to_string()))
                .ok();
        }
    });
    let options = ConnectionOptions {
        allow_plain_http: true,
        ..Default::default()
    };
    let store = MemoryStore::default();
    let client = Client::new(
        &address,
        "test",
        AuthMode::SaltedToken,
        Secret::new("fixture"),
        options.clone(),
    )
    .unwrap();
    let info = client.verify().await.unwrap();
    client.save_credential(&store, "home").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = Library::open(dir.path().join("db")).unwrap();
    db.save_server("home", &client, &info).unwrap();
    drop(client);
    let reader = db.reader().unwrap();
    let client = reader.servers().unwrap()[0].reconnect(&store).unwrap();
    let other = Client::new(
        &address,
        "second",
        AuthMode::SaltedToken,
        Secret::new("another"),
        options,
    )
    .unwrap();
    assert!(db.save_server("home", &other, &info).is_err());
    db.save_server("other", &other, &info).unwrap();
    db.sync(
        "other",
        &other,
        SyncMode::Incremental,
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .unwrap();
    let cancel = CancellationToken::new();
    let sync = || db.sync("home", &client, SyncMode::Incremental, &cancel, |_| {});
    assert_eq!(sync().await.unwrap().progress.albums_fetched, 2);
    assert_eq!(sync().await.unwrap().progress.albums_fetched, 0);
    let album = reader.album("home", "a").unwrap().unwrap();
    assert_eq!(album.song.len(), 3);
    let t = reader.track("home", "one").unwrap().unwrap();
    assert_eq!(t.artists.len(), 2);
    assert_eq!(t.genres.len(), 2);
    assert_eq!(
        (t.disc_number, t.sampling_rate, t.bit_depth),
        (Some(2), Some(96000), Some(24))
    );
    assert_eq!(t.replay_gain.unwrap().track_gain, Some(-4.1));
    assert_eq!(
        reader
            .artist("home", "aa", Page::default())
            .unwrap()
            .unwrap()
            .albums
            .len(),
        1
    );
    let only = Filter {
        album_artists_only: true,
        ..Default::default()
    };
    assert_eq!(
        reader
            .browse(
                "home",
                Kind::Artist,
                Sort::Title,
                false,
                &only,
                Page::default()
            )
            .unwrap()
            .len(),
        1
    );
    let subset = Filter {
        genre: Some("Soul".into()),
        artist_id: Some("y".into()),
        ..Default::default()
    };
    assert_eq!(
        reader
            .browse(
                "home",
                Kind::Track,
                Sort::PlayCount,
                true,
                &subset,
                Page {
                    offset: 1,
                    limit: 1
                }
            )
            .unwrap()[0]
            .id,
        "three"
    );
    assert_eq!(
        reader
            .playlist_entries("home", "p", Page::default())
            .unwrap()
            .iter()
            .map(|i| &i.id)
            .collect::<Vec<_>>(),
        ["two", "one", "two"]
    );
    assert_eq!(
        reader.shelf("home", Shelf::RecentlyPlayed, 5).unwrap()[0].id,
        "a"
    );
    assert_eq!(
        reader.shelf("home", Shelf::Favourites, 5).unwrap()[0].id,
        "a"
    );

    for q in [
        "sakam",
        "jazz",
        "guest",
        "orches",
        "ete a 東京",
        "noirr",
        "の夜",
    ] {
        assert!(
            !reader.search("home", q, 5).unwrap().tracks.is_empty(),
            "query {q}"
        );
    }
    assert_eq!(
        reader.search("home", "cafe", 2).unwrap().tracks[0].id,
        "two"
    );
    assert!(db.record_jump("home", Kind::Track, "one").unwrap());
    assert_eq!(
        reader.search("home", "cafe", 2).unwrap().tracks[0].id,
        "one"
    );
    assert_eq!(
        reader
            .search("home", "cafe noir", 1)
            .unwrap()
            .top_hit
            .unwrap()
            .id,
        "two"
    );
    assert_eq!(reader.search("home", "", 2).unwrap().recent[0].id, "one");
    assert_eq!(
        reader.search("home", "late", 3).unwrap().playlists[0].id,
        "p"
    );

    {
        let mut remote = catalog.lock().unwrap();
        remote.detail_calls.clear();
        remote.albums[0]["song"][0]["title"] = json!("Revised track");
        remote.scan += 1;
    }
    assert_eq!(sync().await.unwrap().progress.albums_fetched, 1);
    assert_eq!(catalog.lock().unwrap().detail_calls, ["a"]);
    assert_eq!(
        reader.track("home", "one").unwrap().unwrap().title,
        "Revised track"
    );

    {
        let mut remote = catalog.lock().unwrap();
        remote.albums.pop();
        remote.fail_last_page = true;
    }
    assert!(sync().await.is_err());
    assert!(reader.album("home", "b").unwrap().is_some());
    catalog.lock().unwrap().fail_last_page = false;
    let interrupt = CancellationToken::new();
    assert!(matches!(
        db.sync("home", &client, SyncMode::Incremental, &interrupt, |p| {
            if p.albums_seen == 1 {
                interrupt.cancel();
            }
        })
        .await,
        Err(Error::Cancelled)
    ));
    assert!(reader.track("home", "four").unwrap().is_some());
    assert!(db.record_jump("home", Kind::Track, "four").unwrap());
    catalog.lock().unwrap().rescan_on_last_page = true;
    assert!(matches!(sync().await, Err(Error::Inconsistent(_))));
    assert!(reader.album("home", "b").unwrap().is_some());
    assert_eq!(sync().await.unwrap().deleted_albums, 1);
    server.unblock();
    thread.join().unwrap();
    assert!(reader.album("home", "b").unwrap().is_none());
    assert!(reader.track("home", "four").unwrap().is_none());
    assert!(
        reader
            .search("home", "elsewhere", 5)
            .unwrap()
            .top_hit
            .is_none()
    );
    assert_eq!(reader.search("home", "", 5).unwrap().recent.len(), 1);
    assert_eq!(reader.counts("other").unwrap().tracks, 4);
    assert!(reader.search("other", "", 5).unwrap().recent.is_empty());
    assert_eq!(
        reader.search("other", "elsewhere", 3).unwrap().tracks.len(),
        1
    );
    assert_eq!(reader.counts("home").unwrap().tracks, 3);
}
