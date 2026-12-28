//! Async Subsonic client. Create one client per server and user. Keep authenticated
//! media URLs inside Rust: both a token/salt pair and an API key are credentials.
#![forbid(unsafe_code)]
mod activity;
pub use activity::{ActivitySnapshot, RequestActivity};
mod credentials;
mod info;
mod models;
pub use info::*;
mod redaction;
pub use redaction::redact_text;
mod tls;
pub use credentials::*;
use md5::{Digest, Md5};
pub use models::*;
use reqwest::{StatusCode, header::CONTENT_TYPE};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    error::Error as _,
    time::{Duration, Instant},
};
use url::Url;

pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Sign-in failed. Check the account credentials (code {0}).")]
    Auth(u16),
    #[error("Cannot reach the music server. Check the address and connection.")]
    Unreachable,
    #[error(
        "The server certificate is untrusted or has changed. SHA-256 fingerprint {fingerprint}"
    )]
    Certificate { fingerprint: String },
    #[error("Could not establish a secure TLS connection.")]
    Tls,
    #[error("The server returned error {code}: {message}")]
    Server { code: u16, message: String },
    #[error("Invalid Subsonic response or address: {0}")]
    Protocol(&'static str),
    #[error(
        "HTTP sends credentials over an unencrypted connection. Enable plain HTTP for this server to continue."
    )]
    PlainHttp,
    #[error("Server writes are disabled for this account.")]
    WriteDenied,
    #[error("Could not access the account in the system's password store.")]
    Keyring,
    #[error("Enter an API key issued by this server.")]
    ApiKeyRequired,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WritePolicy {
    #[default]
    Deny,
    Allow,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthMode {
    SaltedToken,
    ApiKey,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionOptions {
    pub allow_plain_http: bool,
    /// Lowercase hex SHA-256, approved for this configured origin by the user.
    pub trusted_fingerprint: Option<String>,
    pub write_policy: WritePolicy,
}
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    activity: RequestActivity,
    base: Url,
    username: String,
    mode: AuthMode,
    secret: Secret,
    options: ConnectionOptions,
}
/// Intentionally has no Display, Debug or Serialize implementation.
pub struct MediaUrl(Url);
impl MediaUrl {
    pub fn as_url(&self) -> &Url {
        &self.0
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerInfo {
    pub ping: Ping,
    pub extensions: Vec<Extension>,
    pub auth_mode: AuthMode,
}
pub enum StarTarget<'a> {
    Track(&'a str),
    Album(&'a str),
    Artist(&'a str),
}

fn transport(error: reqwest::Error) -> Error {
    // Never propagate reqwest's URL (or format the top-level error).
    let mut cause = error.source();
    while let Some(e) = cause {
        let text = e.to_string();
        if let Some((_, tail)) = text.split_once("patina-certificate-") {
            let fingerprint: String = tail
                .chars()
                .take_while(char::is_ascii_hexdigit)
                .take(64)
                .collect();
            if fingerprint.len() == 64 {
                return Error::Certificate { fingerprint };
            }
        }
        if e.is::<rustls::Error>()
            || e.downcast_ref::<std::io::Error>()
                .and_then(std::io::Error::get_ref)
                .is_some_and(|cause| cause.is::<rustls::Error>())
        {
            return Error::Tls;
        }
        cause = e.source();
    }
    if error.is_connect() || error.is_timeout() || error.is_body() {
        Error::Unreachable
    } else {
        Error::Protocol("HTTP transport")
    }
}
impl Client {
    pub fn new(
        address: &str,
        username: &str,
        mode: AuthMode,
        secret: Secret,
        options: ConnectionOptions,
    ) -> Result<Self> {
        let mut base = Url::parse(address).map_err(|_| Error::Protocol("invalid URL"))?;
        if !base.has_host()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(Error::Protocol(
                "use a server URL without credentials, query or fragment",
            ));
        }
        match base.scheme() {
            "https" => (),
            "http" if options.allow_plain_http => (),
            "http" => return Err(Error::PlainHttp),
            _ => return Err(Error::Protocol("expected HTTPS or HTTP")),
        }
        base.path_segments_mut()
            .map_err(|_| Error::Protocol("invalid URL path"))?
            .pop_if_empty()
            .push("rest")
            .push("");
        if options.trusted_fingerprint.as_deref().is_some_and(|p| {
            p.len() != 64
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        }) {
            return Err(Error::Protocol(
                "expected a lowercase SHA-256 certificate fingerprint",
            ));
        }
        let http = reqwest::Client::builder()
            .use_preconfigured_tls(tls::config(options.trusted_fingerprint.clone())?)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(transport)?;
        Ok(Self {
            http,
            activity: RequestActivity::default(),
            base,
            username: username.into(),
            mode,
            secret,
            options,
        })
    }
    /// Canonical server root and username for the non-secret mirror configuration.
    pub fn server_address(&self) -> String {
        let mut root = self.base.clone();
        root.path_segments_mut()
            .expect("hierarchical server URL")
            .pop_if_empty()
            .pop()
            .push("");
        root.to_string()
    }
    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn activity(&self) -> RequestActivity {
        self.activity.clone()
    }
    pub fn with_activity(mut self, activity: RequestActivity) -> Self {
        self.activity = activity;
        self
    }

    pub fn options(&self) -> &ConnectionOptions {
        &self.options
    }
    pub fn auth_mode(&self) -> AuthMode {
        self.mode
    }
    /// Ping and discover supported authentication before storing credentials.
    /// Key generation is server-specific. Ask for an issued key on ApiKeyRequired.
    pub async fn verify(&self) -> Result<ServerInfo> {
        let ping = match self.ping().await {
            Err(Error::Auth(41 | 42)) if self.mode == AuthMode::SaltedToken => {
                return Err(Error::ApiKeyRequired);
            }
            result => result?,
        };
        let extensions = match self.get_open_subsonic_extensions().await {
            Ok(ext) => ext,
            Err(Error::Server { code: 0 | 404, .. }) if ping.open_subsonic != Some(true) => {
                Vec::new()
            }
            Err(e) => return Err(e),
        };
        if self.mode == AuthMode::SaltedToken
            && extensions
                .iter()
                .any(|ext| ext.name == "apiKeyAuthentication" && ext.versions.contains(&1))
        {
            return Err(Error::ApiKeyRequired);
        }
        Ok(ServerInfo {
            ping,
            extensions,
            auth_mode: self.mode,
        })
    }
    pub fn save_credential(&self, store: &dyn CredentialStore, account: &str) -> Result<()> {
        store.save(account, &self.secret)
    }
    fn url(&self, method: &str, params: &[(&str, &str)]) -> Url {
        let mut url = self
            .base
            .join(&format!("{method}.view"))
            .expect("static endpoint path");
        let mut q = url.query_pairs_mut();
        q.extend_pairs([("v", "1.16.1"), ("c", "patina-player"), ("f", "json")]);
        match self.mode {
            AuthMode::ApiKey => {
                q.append_pair("apiKey", &self.secret.0);
            }
            AuthMode::SaltedToken => {
                let salt = format!("{:032x}", rand::random::<u128>());
                let token = Md5::new()
                    .chain_update(self.secret.0.as_bytes())
                    .chain_update(&salt)
                    .finalize();
                q.extend_pairs([
                    ("u", self.username.as_str()),
                    ("t", &format!("{token:x}")),
                    ("s", &salt),
                ]);
            }
        }
        q.extend_pairs(params.iter().copied());
        drop(q);
        url
    }
    async fn response(
        &self,
        method: &str,
        params: &[(&str, &str)],
    ) -> Result<(reqwest::header::HeaderMap, Vec<u8>)> {
        let started = Instant::now();
        let res = match self.http.get(self.url(method, params)).send().await {
            Ok(res) => res,
            Err(error) => {
                tracing::warn!(
                    http_method = "GET",
                    endpoint = method,
                    status = tracing::field::Empty,
                    duration_ms = started.elapsed().as_millis(),
                    bytes = 0,
                    "Subsonic HTTP request failed"
                );
                return Err(transport(error));
            }
        };
        let status = res.status();
        let headers = res.headers().clone();
        let body = match res.bytes().await {
            Ok(body) => body,
            Err(error) => {
                tracing::warn!(
                    http_method = "GET",
                    endpoint = method,
                    status = status.as_u16(),
                    duration_ms = started.elapsed().as_millis(),
                    bytes = 0,
                    "Subsonic HTTP body failed"
                );
                return Err(transport(error));
            }
        };
        tracing::info!(
            http_method = "GET",
            endpoint = method,
            status = status.as_u16(),
            duration_ms = started.elapsed().as_millis(),
            bytes = body.len(),
            "Subsonic HTTP request"
        );
        match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Error::Auth(status.as_u16())),
            status if !status.is_success() => Err(Error::Server {
                code: status.as_u16(),
                message: "HTTP request failed".into(),
            }),
            _ => Ok((headers, body.to_vec())),
        }
    }
    fn envelope(&self, data: &[u8]) -> Result<Value> {
        let mut doc: Value =
            serde_json::from_slice(data).map_err(|_| Error::Protocol("expected JSON"))?;
        let body = doc
            .get_mut("subsonic-response")
            .ok_or(Error::Protocol("missing envelope"))?
            .take();
        match body["status"].as_str() {
            Some("ok") => Ok(body),
            Some("failed") => {
                let code = body["error"]["code"]
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .ok_or(Error::Protocol("missing error code"))?;
                if (40..=44).contains(&code) || code == 50 {
                    return Err(Error::Auth(code));
                }
                // Servers may echo request parameters. Never surface server-supplied text containing credentials.
                let text = body["error"]["message"]
                    .as_str()
                    .unwrap_or("Subsonic request failed");
                let message = if text.contains(self.secret.0.as_str())
                    || text.contains("apiKey=")
                    || text.contains("t=")
                {
                    "Subsonic request failed"
                } else {
                    text
                };
                Err(Error::Server {
                    code,
                    message: message.chars().take(256).collect(),
                })
            }
            _ => Err(Error::Protocol("unknown response status")),
        }
    }
    async fn body(&self, method: &'static str, params: &[(&str, &str)]) -> Result<Value> {
        self.activity
            .observe(method, async {
                let (_, data) = self.response(method, params).await?;
                self.envelope(&data)
            })
            .await
    }
    async fn field<T: DeserializeOwned>(
        &self,
        method: &'static str,
        key: &str,
        params: &[(&str, &str)],
    ) -> Result<T> {
        let mut body = self.body(method, params).await?;
        serde_json::from_value(
            body.get_mut(key)
                .ok_or(Error::Protocol("missing response field"))?
                .take(),
        )
        .map_err(|_| Error::Protocol("invalid response field"))
    }
    async fn list<T: DeserializeOwned>(
        &self,
        method: &'static str,
        key: &str,
        items: &str,
        params: &[(&str, &str)],
    ) -> Result<Vec<T>> {
        let mut data: Value = self.field(method, key, params).await?;
        if !data.is_object() {
            return Err(Error::Protocol("expected list container"));
        }
        match data.get_mut(items) {
            None => Ok(Vec::new()),
            Some(v) => {
                serde_json::from_value(v.take()).map_err(|_| Error::Protocol("invalid list"))
            }
        }
    }
    pub async fn ping(&self) -> Result<Ping> {
        serde_json::from_value(self.body("ping", &[]).await?)
            .map_err(|_| Error::Protocol("invalid ping"))
    }
    pub async fn get_open_subsonic_extensions(&self) -> Result<Vec<Extension>> {
        self.field("getOpenSubsonicExtensions", "openSubsonicExtensions", &[])
            .await
    }
    pub async fn get_scan_status(&self) -> Result<ScanStatus> {
        self.field("getScanStatus", "scanStatus", &[]).await
    }
    pub async fn get_indexes(&self, since: i64) -> Result<Indexes> {
        let mut body = self
            .body("getIndexes", &[("ifModifiedSince", &since.to_string())])
            .await?;
        match body.get_mut("indexes") {
            None => Ok(Indexes::default()),
            Some(v) => {
                serde_json::from_value(v.take()).map_err(|_| Error::Protocol("invalid indexes"))
            }
        }
    }
    pub async fn get_artists(&self) -> Result<Vec<Artist>> {
        let groups: Vec<ArtistIndex> = self.list("getArtists", "artists", "index", &[]).await?;
        Ok(groups.into_iter().flat_map(|g| g.artist).collect())
    }
    pub async fn get_artist(&self, id: &str) -> Result<Artist> {
        self.field("getArtist", "artist", &[("id", id)]).await
    }
    pub async fn get_artist_info2(&self, id: &str) -> Result<ArtistInfo> {
        let mut body = self.body("getArtistInfo2", &[("id", id)]).await?;
        match body.get_mut("artistInfo2") {
            None => Ok(ArtistInfo::default()),
            Some(value) => serde_json::from_value(value.take())
                .map_err(|_| Error::Protocol("invalid artist info")),
        }
    }
    pub async fn get_album_info2(&self, id: &str) -> Result<AlbumInfo> {
        let mut body = self.body("getAlbumInfo2", &[("id", id)]).await?;
        match body.get_mut("albumInfo") {
            None => Ok(AlbumInfo::default()),
            Some(value) => serde_json::from_value(value.take())
                .map_err(|_| Error::Protocol("invalid album info")),
        }
    }
    pub async fn get_top_songs(&self, artist: &str, count: u32) -> Result<Vec<Track>> {
        self.list(
            "getTopSongs",
            "topSongs",
            "song",
            &[("artist", artist), ("count", &count.to_string())],
        )
        .await
    }
    pub async fn get_similar_songs2(&self, id: &str, count: u32) -> Result<Vec<Track>> {
        self.list(
            "getSimilarSongs2",
            "similarSongs2",
            "song",
            &[("id", id), ("count", &count.to_string())],
        )
        .await
    }
    pub async fn get_album_list2(&self, order: &str, size: u32, offset: u32) -> Result<Vec<Album>> {
        self.list(
            "getAlbumList2",
            "albumList2",
            "album",
            &[
                ("type", order),
                ("size", &size.to_string()),
                ("offset", &offset.to_string()),
            ],
        )
        .await
    }
    pub async fn get_album(&self, id: &str) -> Result<Album> {
        self.field("getAlbum", "album", &[("id", id)]).await
    }
    pub async fn get_song(&self, id: &str) -> Result<Track> {
        self.field("getSong", "song", &[("id", id)]).await
    }
    pub async fn get_playlists(&self) -> Result<Vec<Playlist>> {
        self.list("getPlaylists", "playlists", "playlist", &[])
            .await
    }
    pub async fn get_playlist(&self, id: &str) -> Result<Playlist> {
        self.field("getPlaylist", "playlist", &[("id", id)]).await
    }
    pub async fn get_starred2(&self) -> Result<SearchResult> {
        self.field("getStarred2", "starred2", &[]).await
    }
    pub async fn get_genres(&self) -> Result<Vec<Genre>> {
        self.list("getGenres", "genres", "genre", &[]).await
    }
    pub async fn search3(
        &self,
        q: &str,
        counts: [u32; 3],
        offsets: [u32; 3],
    ) -> Result<SearchResult> {
        self.field(
            "search3",
            "searchResult3",
            &[
                ("query", q),
                ("artistCount", &counts[0].to_string()),
                ("albumCount", &counts[1].to_string()),
                ("songCount", &counts[2].to_string()),
                ("artistOffset", &offsets[0].to_string()),
                ("albumOffset", &offsets[1].to_string()),
                ("songOffset", &offsets[2].to_string()),
            ],
        )
        .await
    }
    pub async fn get_cover_art(&self, id: &str, size: u32) -> Result<Vec<u8>> {
        self.activity
            .observe("getCoverArt", async {
                let (headers, data) = self
                    .response("getCoverArt", &[("id", id), ("size", &size.to_string())])
                    .await?;
                let json = headers
                    .get(CONTENT_TYPE)
                    .and_then(|s| s.to_str().ok())
                    .is_some_and(|s| s.contains("json"));
                if json || data.first() == Some(&b'{') {
                    self.envelope(&data)?;
                    return Err(Error::Protocol("expected cover art"));
                }
                Ok(data.to_vec())
            })
            .await
    }
    /// Authenticated image URL for a receiver selected by the user.
    pub fn cover_art_url(&self, id: &str, size: u32) -> MediaUrl {
        MediaUrl(self.url("getCoverArt", &[("id", id), ("size", &size.to_string())]))
    }

    pub fn stream_url(
        &self,
        id: &str,
        max_bit_rate: Option<u32>,
        format: Option<&str>,
    ) -> MediaUrl {
        let rate = max_bit_rate.map(|i| i.to_string());
        let mut params = vec![("id", id)];
        if let Some(s) = rate.as_deref() {
            params.push(("maxBitRate", s));
        }
        if let Some(s) = format {
            params.push(("format", s));
        }
        MediaUrl(self.url("stream", &params))
    }
    /// The first bytes of a converted stream, enough to tell what the server really sends when
    /// asked for `format`. The Subsonic API has no list of formats, and a server asked for one it
    /// cannot make answers with something else, so the bytes are the only honest answer.
    pub async fn stream_head(&self, id: &str, format: &str, max_bit_rate: u32) -> Result<Vec<u8>> {
        self.activity
            .observe("stream", async {
                let url = self.stream_url(id, Some(max_bit_rate), Some(format));
                let mut response = self
                    .http
                    .get(url.as_url().clone())
                    .timeout(Duration::from_secs(8))
                    .send()
                    .await
                    .map_err(transport)?;
                let status = response.status();
                if !status.is_success() {
                    return Err(Error::Server {
                        code: status.as_u16(),
                        message: "HTTP request failed".into(),
                    });
                }
                let mut head = Vec::new();
                while head.len() < 256
                    && let Some(chunk) = response.chunk().await.map_err(transport)?
                {
                    head.extend_from_slice(&chunk);
                }
                head.truncate(4096);
                Ok(head)
            })
            .await
    }
    /// Check a format through the optional OpenSubsonic transcoding extension.
    pub async fn supports_transcode(&self, id: &str, format: &str) -> Result<bool> {
        self.activity
            .observe("getTranscodeDecision", async {
                let container = if format == "opus" { "ogg" } else { format };
                let profile = serde_json::json!({
                    "name": "Patina Player",
                    "platform": match std::env::consts::OS {
                        "windows" => "Windows",
                        "macos" => "macOS",
                        _ => "Linux",
                    },
                    "maxAudioBitrate": 192000,
                    "maxTranscodingAudioBitrate": 192000,
                    "directPlayProfiles": [],
                    "transcodingProfiles": [{
                        "container": container, "audioCodec": format,
                        "protocol": "http", "maxAudioChannels": 2
                    }]
                });
                let result = self
                    .http
                    .post(self.url(
                        "getTranscodeDecision",
                        &[("mediaId", id), ("mediaType", "song")],
                    ))
                    .timeout(Duration::from_secs(4))
                    .header(CONTENT_TYPE, "application/json")
                    .body(profile.to_string())
                    .send()
                    .await
                    .map_err(transport)?;
                if !result.status().is_success() {
                    return Err(Error::Protocol("transcoding discovery failed"));
                }
                let data = result.bytes().await.map_err(transport)?;
                let response = self.envelope(&data)?;
                let decision = &response["transcodeDecision"];
                Ok(decision["canTranscode"].as_bool() == Some(true)
                    && decision["transcodeStream"]["codec"].as_str() == Some(format))
            })
            .await
    }

    pub fn download_url(&self, id: &str) -> MediaUrl {
        MediaUrl(self.url("download", &[("id", id)]))
    }
    pub async fn get_lyrics_by_song_id(&self, id: &str) -> Result<Vec<Lyrics>> {
        self.list(
            "getLyricsBySongId",
            "lyricsList",
            "structuredLyrics",
            &[("id", id)],
        )
        .await
    }
    pub async fn get_lyrics(&self, artist: &str, title: &str) -> Result<Option<String>> {
        let response = self
            .body("getLyrics", &[("artist", artist), ("title", title)])
            .await?;
        Ok(response["lyrics"]["value"]
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned))
    }

    pub async fn get_play_queue(&self) -> Result<PlayQueue> {
        let mut response = self.body("getPlayQueue", &[]).await?;
        match response.get_mut("playQueue") {
            None => Ok(PlayQueue::default()),
            Some(queue) => serde_json::from_value(queue.take())
                .map_err(|_| Error::Protocol("invalid play queue")),
        }
    }
    async fn write(&self, method: &'static str, params: &[(&str, &str)]) -> Result<()> {
        if self.options.write_policy == WritePolicy::Deny {
            return Err(Error::WriteDenied);
        }
        self.body(method, params).await.map(|_| ())
    }
    pub async fn scrobble(&self, id: &str, submission: bool, time_ms: Option<i64>) -> Result<()> {
        let time = time_ms.map(|i| i.to_string());
        let mut params = vec![
            ("id", id),
            ("submission", if submission { "true" } else { "false" }),
        ];
        if let Some(t) = time.as_deref() {
            params.push(("time", t));
        }
        self.write("scrobble", &params).await
    }
    async fn update_star(&self, method: &'static str, target: StarTarget<'_>) -> Result<()> {
        let pair = match target {
            StarTarget::Track(id) => ("id", id),
            StarTarget::Album(id) => ("albumId", id),
            StarTarget::Artist(id) => ("artistId", id),
        };
        self.write(method, &[pair]).await
    }
    pub async fn star(&self, target: StarTarget<'_>) -> Result<()> {
        self.update_star("star", target).await
    }
    pub async fn unstar(&self, target: StarTarget<'_>) -> Result<()> {
        self.update_star("unstar", target).await
    }
    pub async fn save_play_queue(
        &self,
        ids: &[&str],
        current: Option<&str>,
        position_ms: u64,
    ) -> Result<()> {
        let position = position_ms.to_string();
        let mut params: Vec<_> = ids.iter().map(|id| ("id", *id)).collect();
        if let Some(id) = current {
            params.push(("current", id));
        }
        params.push(("position", &position));
        self.write("savePlayQueue", &params).await
    }
}
