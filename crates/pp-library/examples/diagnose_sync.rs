//! Re-run a library sync against a copy of the app's mirror and print the real error.
//! Usage: cargo run -p pp-library --example diagnose_sync -- <copy-of-library.sqlite>
//! Reads only from the server. Credentials come from the system keyring; nothing is printed.
use pp_library::{Library, SyncMode};
use tokio_util::sync::CancellationToken;

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("path to a COPY of library.sqlite");
    let library = Library::open(&path).expect("open mirror copy");
    let server = library
        .reader()
        .unwrap()
        .servers()
        .unwrap()
        .into_iter()
        .next()
        .expect("a saved server");
    let client = tokio::task::spawn_blocking(move || {
        server
            .reconnect(&pp_subsonic::SecretService)
            .map(|c| (server.id, c))
    })
    .await
    .unwrap()
    .expect("reconnect");
    let (id, client) = client;
    let result = library
        .sync(
            &id,
            &client,
            SyncMode::Incremental,
            &CancellationToken::new(),
            |p| eprintln!("{p:?}"),
        )
        .await;
    match result {
        Ok(report) => eprintln!("OK {report:?}"),
        Err(error) => {
            eprintln!("ERROR: {error}\nDEBUG: {error:?}");
            let mut source = std::error::Error::source(&error);
            while let Some(s) = source {
                eprintln!("  caused by: {s}");
                source = s.source();
            }
        }
    }
}
