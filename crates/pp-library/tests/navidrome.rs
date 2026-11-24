//! Run explicitly against the repository's loopback fixture. The counting proxy
//! has a fixed upstream and records only endpoint names and album IDs.
use pp_library::*;
use pp_subsonic::{AuthMode, Client, Secret, StarTarget, WritePolicy};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use url::Url;

#[derive(Default)]
struct Requests {
    counts: BTreeMap<String, usize>,
    albums: Vec<String>,
}
struct Proxy {
    address: String,
    requests: Arc<Mutex<Requests>>,
    server: Arc<tiny_http::Server>,
    stop: Arc<AtomicBool>,
}
impl Proxy {
    fn start() -> Self {
        rustls::crypto::ring::default_provider()
            .install_default()
            .ok();
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
        let address = format!("http://{}", server.server_addr());
        let requests: Arc<Mutex<Requests>> = Default::default();
        let proxy = Self {
            address,
            requests: requests.clone(),
            server: server.clone(),
            stop: Default::default(),
        };
        let stop = proxy.stop.clone();
        let rt = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            let http = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap();
            while !stop.load(Ordering::Relaxed) {
                let Ok(req) = server.recv() else { continue };
                let path = req.url().to_owned();
                assert!(path.starts_with("/rest/"));
                let url = Url::parse(&format!("http://127.0.0.1:4533{path}")).unwrap();
                let method = url
                    .path()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .trim_end_matches(".view");
                {
                    let mut log = requests.lock().unwrap();
                    *log.counts.entry(method.into()).or_default() += 1;
                    if method == "getAlbum" {
                        log.albums.push(
                            url.query_pairs()
                                .find(|(k, _)| k == "id")
                                .unwrap()
                                .1
                                .into_owned(),
                        );
                    }
                }
                let http = http.clone();
                rt.spawn(async move {
                    let reply = http.get(url).send().await.expect("loopback proxy upstream");
                    let status = reply.status().as_u16();
                    let bytes = reply.bytes().await.unwrap();
                    req.respond(
                        tiny_http::Response::from_data(bytes.to_vec()).with_status_code(status),
                    )
                    .ok();
                });
            }
        });
        proxy
    }
    fn take(&self) -> Requests {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }
}
impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.server.unblock();
    }
}
fn p95(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[(values.len() * 95).div_ceil(100) - 1]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
#[ignore = "requires local 100k Navidrome and PATINA_DEV_PASSWORD"]
async fn full_and_incremental() {
    let proxy = Proxy::start();
    let options = ConnectionOptions {
        allow_plain_http: true,
        write_policy: WritePolicy::Allow,
        ..Default::default()
    };
    let secret = Secret::new(std::env::var("PATINA_DEV_PASSWORD").unwrap());
    let client = Client::new(
        &proxy.address,
        "admin",
        AuthMode::SaltedToken,
        secret,
        options.clone(),
    )
    .unwrap();
    let info = client.verify().await.unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = std::env::var_os("PATINA_PROOF_DB")
        .map(std::path::PathBuf::from)
        .unwrap_or(tmp.path().join("library.db"));
    let db = Library::open(&path).unwrap();
    db.save_server("dev", &client, &info).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let running = stop.clone();
    let reader = db.reader().unwrap();
    let sampler = std::thread::spawn(move || {
        let mut times = vec![];
        while !running.load(Ordering::Relaxed) {
            let start = Instant::now();
            reader
                .browse(
                    "dev",
                    Kind::Track,
                    Sort::Title,
                    false,
                    &Filter::default(),
                    Page {
                        offset: 0,
                        limit: 48,
                    },
                )
                .unwrap();
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            std::thread::sleep(Duration::from_millis(25));
        }
        times
    });
    let start = Instant::now();
    let run = db
        .sync(
            "dev",
            &client,
            SyncMode::Incremental,
            &CancellationToken::new(),
            |_| {},
        )
        .await;
    stop.store(true, Ordering::Relaxed);
    let mut samples = sampler.join().unwrap();
    let full = run.unwrap();
    let counts = db.reader().unwrap().counts("dev").unwrap();
    let ms = p95(&mut samples);
    println!(
        "full {:.2}s, {counts:?}, {} concurrent 48-track reads, p95 {ms:.3} ms, max {:.3} ms",
        start.elapsed().as_secs_f64(),
        samples.len(),
        samples.last().unwrap()
    );
    println!("full requests {:?}", proxy.take().counts);
    assert_eq!(
        (counts.artists, counts.albums, counts.tracks),
        (2003, 8003, 100006)
    );
    assert_eq!(full.progress.albums_fetched, 8003);
    assert!(ms < 100.0);
    let albums = client
        .get_album_list2("alphabeticalByName", 50, 0)
        .await
        .unwrap();
    let selected: Vec<_> = albums
        .into_iter()
        .filter(|a| a.starred.is_none())
        .take(10)
        .map(|a| a.id)
        .collect();
    assert_eq!(selected.len(), 10);
    let mut changed = vec![];
    let update = async {
        for id in &selected {
            client.star(StarTarget::Album(id)).await?;
            changed.push(id);
        }
        proxy.take();
        db.sync(
            "dev",
            &client,
            SyncMode::Incremental,
            &CancellationToken::new(),
            |_| {},
        )
        .await
    }
    .await;
    let log = proxy.take();
    for id in changed {
        client.unstar(StarTarget::Album(id)).await.unwrap();
    }
    let incremental = update.unwrap();
    println!("incremental {incremental:?}, requests {:?}", log.counts);
    assert_eq!(log.albums.len(), 10);
    assert_eq!(
        log.albums.iter().collect::<BTreeSet<_>>(),
        selected.iter().collect()
    );
    let reader = db.reader().unwrap();
    for id in selected {
        assert!(reader.album("dev", &id).unwrap().unwrap().starred.is_some());
    }
    // Audit the actual 100k song inventory after restoring the stars. The ten
    // restored summaries change, while the bulk metadata check finds no other edits.
    let audit_start = Instant::now();
    proxy.take();
    let audit = db
        .sync(
            "dev",
            &client,
            SyncMode::AuditTracks,
            &CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();
    let audited = proxy.take();
    println!(
        "audit {:.2}s, {} songs compared, {} album details, {} search3 pages",
        audit_start.elapsed().as_secs_f64(),
        audit.progress.tracks_compared,
        audited.albums.len(),
        audited.counts["search3"]
    );
    assert_eq!(audit.progress.tracks_compared, 100006);
    assert_eq!(audit.progress.albums_fetched, 10);
}
