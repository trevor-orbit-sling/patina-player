# Phase 1 connection, mirror and Jump backend

## Reproduce

From the workspace root, start the seeded loopback Navidrome fixture and export its development password as `PATINA_DEV_PASSWORD`. The live proof also uses an unlocked Linux Secret Service. The test creates and removes its own uniquely named keyring entry.

```sh
crates/pp-library/tests/prove-navidrome.sh
cargo test --locked -p pp-library --test reconciliation
cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo deny check
(cd app && pnpm check && pnpm build)
```

The script creates a private temporary directory and prints its path. It retains the SQLite mirror, connection log, counting-proxy results and 200-query benchmark there. The proxy forwards exclusively to `127.0.0.1:4533`. The incremental test stars ten previously unstarred albums, verifies the exact set of detail request IDs, then restores the original state. The credential grep scans binary files as well as text and prints only matching filenames.

## Container results, 2026-11-24

- **1.1** Six connection tests passed. Navidrome 0.64.2 advertised seven extensions and reconnected using the Secret Service credential. The loopback TLS test compared the reported fingerprint with an independently calculated SHA-256 digest of the DER certificate. It also exercised an approved pin and a mismatching pin. Separate tests covered a rejected password, an unreachable listener, API-key negotiation and default-deny writes. The fixture password grep found zero matching application or proof files.
- **1.2** Full sync took **80.03 s** for **2,003 artists, 8,003 albums and 100,006 tracks**. A separate reader fetched 48 sorted tracks per request throughout the sync. Across **3,142 reads**, p95 was **0.503 ms** and the maximum was **9.434 ms**.
- **1.2 incremental** The proxy recorded **18 album-list pages and exactly 10 album detail requests** for the 10 changed IDs. This fetched 97 tracks. After restoring the stars, a separate audit compared 100,006 songs in 202 bulk search pages and fetched only the 10 restored album details.
- **1.4 backend** The 200-query benchmark requested six results per group on the actual mirror. It included single-character input, prefixes, catalogue numbers, genres, multi-term searches, misspellings, accented text, CJK and misses. The debug build measured **2.688 ms median, 3.832 ms p95 and 4.313 ms maximum**.
- Workspace format, Clippy, tests, cargo-deny, Svelte checks and the static frontend build passed. Cargo reports the existing unused workspace manifest field `repository`.

## Integration notes

- Create one `pp_subsonic::Client` per account and await `verify()` to obtain the server version, extension list and verified authentication method. A server advertising API-key authentication requires its own issued key. Password authentication generates a new salt for every request. HTTP opt-in, certificate pins and write permission belong to the account.
- Store the credential through `Client::save_credential(&SecretService, account_id)`. Save the verified non-secret settings with `Library::save_server`. Use the same unique account ID for both. On restart, read `Reader::servers()` and use `Server::reconnect` on a blocking worker. Keep authenticated media URLs inside Rust.
- Pass a progress callback and a `CancellationToken` to `Library::sync`. Browsers use independent read-only WAL connections. A failed page or cancelled sync preserves already committed albums and postpones deletion reconciliation and the sync watermark. A rescan during deletion reconciliation triggers a retry.
- Ordinary sync enumerates album summaries and compares their revisions. Navidrome also exposes a scan timestamp. When it changes, a bulk song comparison catches edits confined to tracks. On OpenSubsonic a sync also compares tracks after a day has elapsed since the last audit, or immediately with `SyncMode::AuditTracks`. This matters for track ratings or play counts that change without a visible album update or rescan. Legacy servers support explicit `RefreshAll`.
- `Reader::browse`, `album`, `artist`, `track`, `playlist_entries` and `shelf` operate offline. `Reader::search` groups hits and returns recent jumps for an empty query. Record a selection with `Library::record_jump`. The shell supplies Jump actions, keyboard handling and presentation.

The mutable loopback protocol test covers track-only rescans, pagination capped below the requested page size, duplicate playlist entries, ordered results, account isolation and offline readback. It also checks that a failed page, cancellation or an intervening rescan postpones pruning until the next successful enumeration. After successful reconciliation, a deleted album and its tracks disappear from browse, search and recent jumps.
