use pp_subsonic::*;
use std::{
    net::TcpListener,
    process::{Command, Stdio},
    time::Duration,
};
fn local(url: &str, value: &str, mode: AuthMode, pin: Option<String>) -> Client {
    Client::new(
        url,
        "admin",
        mode,
        Secret::new(value),
        ConnectionOptions {
            allow_plain_http: true,
            trusted_fingerprint: pin,
            ..Default::default()
        },
    )
    .unwrap()
}
#[tokio::test]
async fn policy_and_authentication() {
    let url = "http://127.0.0.1:1";
    assert!(matches!(
        Client::new(
            url,
            "u",
            AuthMode::SaltedToken,
            Secret::new("secret"),
            Default::default()
        ),
        Err(Error::PlainHttp)
    ));
    let c = local(url, "secret", AuthMode::SaltedToken, None);
    for result in [
        c.star(StarTarget::Album("1")).await,
        c.unstar(StarTarget::Artist("a")).await,
        c.scrobble("a", true, None).await,
        c.save_play_queue(&[], None, 0).await,
    ] {
        assert!(matches!(result, Err(Error::WriteDenied)));
    }
    let a = c.download_url("x");
    let b = c.download_url("x");
    assert_ne!(a.as_url(), b.as_url());
    let query: std::collections::HashMap<_, _> = a.as_url().query_pairs().collect();
    assert!(!a.as_url().as_str().contains("secret"));
    assert!(!query.contains_key("p"));
    assert_eq!(query["t"].len(), 32);
    assert!(matches!(c.ping().await, Err(Error::Unreachable)));
    let traffic = c.activity().snapshot();
    assert_eq!(
        (traffic.requests, traffic.errors, traffic.rows.len()),
        (1, 1, 1)
    );
    assert_eq!(traffic.rows[0].operation, "Check connection");
    assert!(!traffic.rows[0].ok);
    let c = local(url, "issued-key", AuthMode::ApiKey, None);
    let a = c.stream_url("x", Some(320), Some("mp3"));
    let query: std::collections::HashMap<_, _> = a.as_url().query_pairs().collect();
    assert_eq!(query["apiKey"], "issued-key");
    assert!(
        ["p", "s", "t", "u"]
            .iter()
            .all(|key| !query.contains_key(*key))
    );
}
/// Answers every HTTPS request with a short page. `openssl s_server` closes the connection
/// differently between systems, which some HTTP clients report as a failed request.
fn tls_server(cert: Vec<u8>, key: Vec<u8>) -> String {
    use rustls::{ServerConfig, ServerConnection, Stream, pki_types::PrivatePkcs8KeyDer};
    use std::{
        io::{Read, Write},
        sync::Arc,
    };
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.into()], PrivatePkcs8KeyDer::from(key).into())
        .unwrap();
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut socket in listener.incoming().flatten() {
            let mut connection = ServerConnection::new(config.clone()).unwrap();
            let mut tls = Stream::new(&mut connection, &mut socket);
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            // A client that refuses the certificate ends the handshake, which is an error here.
            while let Ok(count @ 1..) = tls.read(&mut buffer) {
                request.extend_from_slice(&buffer[..count]);
                if request.windows(4).any(|end| end == b"\r\n\r\n") {
                    let _ = tls.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi",
                    );
                    tls.conn.send_close_notify();
                    let _ = tls.flush();
                    break;
                }
            }
        }
    });
    url
}

#[tokio::test]
async fn certificate_failure_reports_leaf_and_accepts_only_exact_pin() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        Command::new("openssl")
            .current_dir(tmp.path())
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=localhost",
                "-keyout",
                "key.pem",
                "-out",
                "cert.pem"
            ])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
    let der = Command::new("openssl")
        .current_dir(tmp.path())
        .args(["x509", "-in", "cert.pem", "-outform", "DER"])
        .output()
        .unwrap()
        .stdout;
    use sha2::{Digest, Sha256};
    let expected = format!("{:x}", Sha256::digest(&der));
    let key = Command::new("openssl")
        .current_dir(tmp.path())
        .args(["pkcs8", "-topk8", "-nocrypt", "-in", "key.pem"])
        .args(["-outform", "DER"])
        .output()
        .unwrap()
        .stdout;
    let url = tls_server(der, key);
    let rejected = local(&url, "unused", AuthMode::SaltedToken, None)
        .ping()
        .await;
    let pinned = local(
        &url,
        "unused",
        AuthMode::SaltedToken,
        Some(expected.clone()),
    )
    .ping()
    .await;
    let changed = local(&url, "unused", AuthMode::SaltedToken, Some("0".repeat(64)))
        .ping()
        .await;
    for result in [rejected, changed] {
        assert!(
            matches!(&result, Err(Error::Certificate{fingerprint}) if fingerprint==&expected),
            "{result:?}"
        );
    }
    assert!(
        matches!(pinned, Err(Error::Protocol("expected JSON"))),
        "{pinned:?}"
    );
}
#[tokio::test]
#[ignore = "requires the loopback Navidrome fixture and PATINA_DEV_PASSWORD"]
async fn navidrome_sign_in_and_reconnect() {
    let addr = "http://127.0.0.1:4533";
    let password = std::env::var("PATINA_DEV_PASSWORD").expect("set PATINA_DEV_PASSWORD");
    let c = local(addr, &password, AuthMode::SaltedToken, None);
    let info = c.verify().await.unwrap();
    assert!(!info.extensions.is_empty());
    let store = MemoryStore::default();
    c.save_credential(&store, "fixture").unwrap();
    let c = Client::new(
        addr,
        "admin",
        info.auth_mode,
        store.load("fixture").unwrap(),
        ConnectionOptions {
            allow_plain_http: true,
            ..Default::default()
        },
    )
    .unwrap();
    println!(
        "server {:?}, {} extensions, reconnected with {:?}",
        c.ping().await.unwrap().server_version,
        info.extensions.len(),
        info.auth_mode
    );
    assert!(matches!(
        local(addr, "invalid-test-login", AuthMode::SaltedToken, None)
            .ping()
            .await,
        Err(Error::Auth(40))
    ));
}

#[tokio::test]
async fn advertised_api_key_requires_an_issued_key() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.server_addr());
    let thread = std::thread::spawn(move || {
        for i in 0..4 {
            let req = server
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .unwrap();
            assert_eq!(req.url().contains("apiKey="), i >= 2);
            let body = if i % 2 == 0 {
                r#"{"subsonic-response":{"status":"ok","version":"1.16.1","openSubsonic":true}}"#
            } else {
                r#"{"subsonic-response":{"status":"ok","openSubsonicExtensions":[{"name":"apiKeyAuthentication","versions":[1]}]}}"#
            };
            req.respond(tiny_http::Response::from_string(body)).unwrap();
        }
    });
    assert!(matches!(
        local(&url, "password", AuthMode::SaltedToken, None)
            .verify()
            .await,
        Err(Error::ApiKeyRequired)
    ));
    assert_eq!(
        local(&url, "issued-key", AuthMode::ApiKey, None)
            .verify()
            .await
            .unwrap()
            .auth_mode,
        AuthMode::ApiKey
    );
    thread.join().unwrap();
}

#[tokio::test]
#[ignore = "requires unlocked Secret Service and PATINA_DEV_PASSWORD"]
async fn secret_service_reconnect() {
    let server = "http://127.0.0.1:4533";
    let options = ConnectionOptions {
        allow_plain_http: true,
        ..Default::default()
    };
    let client = Client::new(
        server,
        "admin",
        AuthMode::SaltedToken,
        Secret::new(std::env::var("PATINA_DEV_PASSWORD").unwrap()),
        options.clone(),
    )
    .unwrap();
    let account = format!("fixture-test-{:032x}", rand::random::<u128>());
    client.save_credential(&SecretService, &account).unwrap();
    drop(client);
    let loaded = SecretService.load(&account);
    SecretService.remove(&account).unwrap();
    let client = Client::new(
        server,
        "admin",
        AuthMode::SaltedToken,
        loaded.unwrap(),
        options,
    )
    .unwrap();
    assert_eq!(
        client.verify().await.unwrap().auth_mode,
        AuthMode::SaltedToken
    );
}

#[tokio::test]
async fn typed_media_lyrics_queue_and_allowed_writes() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.server_addr());
    let peer = std::thread::spawn(move || {
        for method in [
            "getCoverArt",
            "getLyricsBySongId",
            "getPlayQueue",
            "savePlayQueue",
            "star",
            "unstar",
            "scrobble",
        ] {
            let req = server
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap();
            let url = url::Url::parse("http://localhost")
                .unwrap()
                .join(req.url())
                .unwrap();
            assert_eq!(url.path(), format!("/rest/{method}.view"));
            let pairs: Vec<_> = url.query_pairs().collect();
            let values = |key: &str| {
                pairs
                    .iter()
                    .filter(|(k, _)| k == key)
                    .map(|(_, v)| v.as_ref())
                    .collect::<Vec<_>>()
            };
            if method == "getCoverArt" {
                assert_eq!(values("size"), ["256"]);
                req.respond(tiny_http::Response::from_data(vec![137, 80, 78, 71]))
                    .unwrap();
                continue;
            }
            let mut body = serde_json::json!({"status":"ok"});
            match method {
                "getLyricsBySongId" => {
                    body["lyricsList"] = serde_json::json!({"structuredLyrics":[{"lang":"ja","synced":true,"line":[{"start":1200,"value":"東京"}]}]})
                }
                "getPlayQueue" => {
                    body["playQueue"] = serde_json::json!({"current":"x","position":1234,"entry":[{"id":"x","title":"Song"}]})
                }
                "savePlayQueue" => {
                    assert_eq!(values("id"), ["x", "y", "x"]);
                    assert_eq!(values("current"), ["x"]);
                    assert_eq!(values("position"), ["1234"]);
                }
                "star" => assert_eq!(values("artistId"), ["artist"]),
                "unstar" => assert_eq!(values("albumId"), ["album"]),
                "scrobble" => {
                    assert_eq!(values("submission"), ["false"]);
                    assert_eq!(values("time"), ["123"]);
                }
                _ => unreachable!(),
            }
            req.respond(tiny_http::Response::from_string(
                serde_json::json!({"subsonic-response":body}).to_string(),
            ))
            .unwrap();
        }
    });
    let client = Client::new(
        &url,
        "user",
        AuthMode::ApiKey,
        Secret::new("issued-key"),
        ConnectionOptions {
            allow_plain_http: true,
            write_policy: WritePolicy::Allow,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        client.get_cover_art("x", 256).await.unwrap(),
        [137, 80, 78, 71]
    );
    let lyrics = client.get_lyrics_by_song_id("x").await.unwrap();
    assert_eq!(lyrics[0].line[0].start, Some(1200));
    let queue = client.get_play_queue().await.unwrap();
    assert_eq!(queue.entry[0].id, "x");
    client
        .save_play_queue(&["x", "y", "x"], Some("x"), 1234)
        .await
        .unwrap();
    client.star(StarTarget::Artist("artist")).await.unwrap();
    client.unstar(StarTarget::Album("album")).await.unwrap();
    client.scrobble("x", false, Some(123)).await.unwrap();
    peer.join().unwrap();
}

#[tokio::test]
async fn info_endpoints_decode_optional_metadata_and_parameters() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.server_addr());
    let worker = std::thread::spawn(move || {
        for request in server.incoming_requests().take(4) {
            let url = request.url().to_owned();
            let body = if url.starts_with("/rest/getArtistInfo2.view?") {
                assert!(url.contains("id=artist"));
                r#"{"artistInfo2":{"biography":"Hello &amp; goodbye","similarArtist":[{"id":"b","name":"B"}]}}"#
            } else if url.starts_with("/rest/getAlbumInfo2.view?") {
                assert!(url.contains("id=album"));
                r#"{"albumInfo":{"notes":null}}"#
            } else if url.starts_with("/rest/getTopSongs.view?") {
                assert!(url.contains("artist=A+B") && url.contains("count=3"));
                r#"{"topSongs":{"song":[{"id":"t","title":"Track"}]}}"#
            } else {
                assert!(
                    url.starts_with("/rest/getSimilarSongs2.view?")
                        && url.contains("id=t")
                        && url.contains("count=2")
                );
                r#"{"similarSongs2":{}}"#
            };
            let body = format!(
                "{{\"subsonic-response\":{{\"status\":\"ok\",{}}}}}",
                &body[1..body.len() - 1]
            );
            request
                .respond(tiny_http::Response::from_string(body))
                .unwrap();
        }
    });
    let client = local(&address, "test", AuthMode::SaltedToken, None);
    let artist = client.get_artist_info2("artist").await.unwrap();
    assert_eq!(artist.biography, "Hello &amp; goodbye");
    assert_eq!(artist.similar_artist[0].id, "b");
    assert_eq!(client.get_album_info2("album").await.unwrap().notes, "");
    assert_eq!(client.get_top_songs("A B", 3).await.unwrap()[0].id, "t");
    assert!(client.get_similar_songs2("t", 2).await.unwrap().is_empty());
    worker.join().unwrap();
}

#[tokio::test]
async fn info_image_download_resizes_and_rejects_non_images() {
    let image = image::DynamicImage::new_rgb8(640, 480);
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let bytes = png.into_inner();
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.server_addr());
    let worker = std::thread::spawn(move || {
        for (i, request) in server.incoming_requests().take(2).enumerate() {
            let body = if i == 0 {
                bytes.clone()
            } else {
                b"<svg onload=evil>".to_vec()
            };
            request
                .respond(tiny_http::Response::from_data(body))
                .unwrap();
        }
    });
    let client = local(&address, "test", AuthMode::SaltedToken, None);
    let resized = client
        .info_image(&format!("{address}/image"))
        .await
        .unwrap();
    let decoded = image::load_from_memory(&resized).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (320, 240));
    assert!(client.info_image(&format!("{address}/bad")).await.is_err());
    worker.join().unwrap();
}
