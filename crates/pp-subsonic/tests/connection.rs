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
    let expected = format!("{:x}", Sha256::digest(der));
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut child = Command::new("openssl")
        .current_dir(tmp.path())
        .args([
            "s_server",
            "-accept",
            &addr.to_string(),
            "-cert",
            "cert.pem",
            "-key",
            "key.pem",
            "-www",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let url = format!("https://{addr}");
    for _ in 0..100 {
        if std::net::TcpStream::connect(addr).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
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
    child.kill().ok();
    child.wait().unwrap();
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
