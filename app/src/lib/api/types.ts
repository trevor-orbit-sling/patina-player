/**
 * The contract between the UI and the backend.
 *
 * The UI renders these shapes and sends intents; Rust owns the library, the queue and playback
 * (roadmap principle 2). `mock/` implements this contract today. The Tauri commands that replace it
 * must return the same shapes, so pages do not change when the backend arrives.
 *
 * Conventions: ids are opaque strings. Durations and positions are seconds. Optional facts the
 * server may not have are `null`, never an empty string. Lists are always paged.
 */

export interface BackendFailure {
  code: string;
  message: string;
  fingerprint: string | null;
}

export interface SyncProgress {
  albumsSeen: number;
  albumsFetched: number;
  tracksFetched: number;
  tracksCompared: number;
}

export type SyncStatus =
  | { status: 'idle' }
  | { status: 'running'; progress: SyncProgress }
  | { status: 'complete'; progress: SyncProgress; finishedAt: number }
  | { status: 'error'; error: BackendFailure };

export interface DesktopApi {
  preferences(): Promise<{ notifications: boolean }>;
  setNotifications(enabled: boolean): Promise<void>;
  panelWidths(): Promise<{ sidebar: number; queue: number }>;
  setPanelWidths(sidebar: number, queue: number): Promise<void>;
  subscribeButtonLayout(listener: (layout: string) => void): () => void;
}

export interface PlaybackPosition {
  seekRevision: number;
  queueId: Id | null;
  positionSecs: number;
}

export type Id = string;

/** One window of a longer list. `total` is the size of the whole list, not of `items`. */
export interface Page<T> {
  items: T[];
  offset: number;
  total: number;
}

export interface PageRequest<SortKey extends string = string> {
  offset?: number;
  /** Defaults to everything the mock has; the real backend caps it. */
  limit?: number;
  sort?: { key: SortKey; descending: boolean };
  /** Added for 1.3. Narrows the list before paging; `total` then counts the matches. */
  filter?: ListFilter;
}

/** Every field is optional and they combine with AND. Unknown ids match nothing. */
export interface ListFilter {
  /** Typed into a page's filter bar. Diacritic and case insensitive, matches any shown text. */
  text?: string;
  favourite?: boolean;
  /** FLAC, ALAC, DSD and friends. */
  lossless?: boolean;
  genreId?: Id;
  artistId?: Id;
  albumId?: Id;
  /** Tracks only. With no `sort`, the playlist's own order. */
  playlistId?: Id;
}

export interface Album {
  id: Id;
  title: string;
  artist: string;
  artistId: Id;
  year: number | null;
  /** `null` when the album has no cover art. */
  coverId: Id | null;
  trackCount: number;
  durationSecs: number;
  /** For example "FLAC 24/96". */
  quality: string | null;
  favourite: boolean;
  genre: string | null;
}

export interface Artist {
  id: Id;
  name: string;
  albumCount: number;
  trackCount: number;
  /** Shown round. `null` falls back to the missing-cover tile. */
  coverId: Id | null;
}

export interface Genre {
  id: Id;
  name: string;
  albumCount: number;
  trackCount: number;
}

export interface Track {
  id: Id;
  title: string;
  artist: string;
  artistId: Id;
  album: string;
  albumId: Id;
  coverId: Id | null;
  year: number | null;
  durationSecs: number;
  playCount: number;
  favourite: boolean;
  quality: string | null;
  /** Added for album detail (1.3). Absent or `null` when the tag is missing. */
  trackNumber?: number | null;
  discNumber?: number | null;
}

export interface Playlist {
  id: Id;
  name: string;
  trackCount: number;
  durationSecs: number;
}

/** A track in the queue. The same track can be queued twice, so rows have their own id. */
export interface QueueItem {
  queueId: Id;
  track: Track;
}

export type RepeatMode = 'off' | 'all' | 'one';

export interface PlayerState {
  status: 'stopped' | 'playing' | 'paused';
  /** The playing queue row, or `null` when the queue is empty. */
  current: QueueItem | null;
  /** Index of `current` in the queue, or -1. */
  index: number;
  positionSecs: number;
  /** 0 to 1. */
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: RepeatMode;
  /** Changes whenever the queue's contents or order change, so the UI knows to re-read it. */
  queueRevision: number;
  revision: number;
  seekRevision: number;
  stream: AudioStreamInfo | null;
  seekPending: boolean;
}

export interface AudioStreamInfo {
  codec: string;
  sampleRate: number;
  bitDepth: number | null;
  bitrateKbps: number | null;
}

export interface SearchResults {
  query: string;
  artists: Artist[];
  albums: Album[];
  tracks: Track[];
  playlists: Playlist[];
  genres: Genre[];
  /** Added for Jump (1.4): the single best match across every kind, or `null` when the library has no opinion. */
  top?: SearchHit | null;
}

export type SearchHit =
  | { kind: 'artist'; item: Artist }
  | { kind: 'album'; item: Album }
  | { kind: 'track'; item: Track }
  | { kind: 'playlist'; item: Playlist }
  | { kind: 'genre'; item: Genre };

export interface SearchOptions {
  /** Rows per kind. Jump asks for 5. */
  limit?: number;
}

export interface LibraryCounts {
  albums: number;
  artists: number;
  albumArtists: number;
  genres: number;
  tracks: number;
  playlists: number;
}

export interface HomeShelf {
  id: 'recently-added' | 'recently-played' | 'favourite-albums' | 'random';
  albums: Album[];
}

export type AlbumSort = 'recently-added' | 'title' | 'artist' | 'year';
export type TrackSort = 'title' | 'artist' | 'album' | 'year' | 'playCount' | 'durationSecs';
export type ArtistSort = 'name' | 'albumCount' | 'trackCount';
export type GenreSort = 'name' | 'albumCount' | 'trackCount';
export type PlaylistSort = 'name' | 'trackCount' | 'durationSecs';

export interface AlbumDetail {
  album: Album;
  /** In disc and track order. */
  tracks: Track[];
}

export interface ArtistDetail {
  artist: Artist;
  /** Newest first. */
  albums: Album[];
}

export interface LibraryApi {
  counts(): Promise<LibraryCounts>;
  home(): Promise<HomeShelf[]>;
  albums(request?: PageRequest<AlbumSort>): Promise<Page<Album>>;
  artists(request?: PageRequest<ArtistSort>): Promise<Page<Artist>>;
  albumArtists(request?: PageRequest<ArtistSort>): Promise<Page<Artist>>;
  genres(request?: PageRequest<GenreSort>): Promise<Page<Genre>>;
  tracks(request?: PageRequest<TrackSort>): Promise<Page<Track>>;
  playlists(request?: PageRequest<PlaylistSort>): Promise<Page<Playlist>>;
  /** Each group comes back ranked: exact, prefix, recent use, play count, fuzzy (roadmap 1.4). */
  search(query: string, options?: SearchOptions): Promise<SearchResults>;

  /* Added for 1.3. `null` means the id is not in the library (deleted on the server since the link was made). */
  album(albumId: Id): Promise<AlbumDetail | null>;
  artist(artistId: Id): Promise<ArtistDetail | null>;
  playlist(playlistId: Id): Promise<Playlist | null>;
  genre(genreId: Id): Promise<Genre | null>;
  /**
   * The ids of a window of the same list `tracks(request)` pages through, for acting on a selection
   * the UI has not loaded row by row. `offset` and `limit` mean the same as there.
   */
  trackIds(request?: PageRequest<TrackSort>): Promise<Id[]>;
}

export interface PlayerApi {
  state(): Promise<PlayerState>;
  queue(): Promise<QueueItem[]>;
  /** Called with every new state. Returns the function that stops listening. */
  subscribe(listener: (state: PlayerState) => void): () => void;
  play(): Promise<void>;
  pause(): Promise<void>;
  next(): Promise<void>;
  previous(): Promise<void>;
  seek(positionSecs: number, queueId: Id): Promise<PlayerState>;
  setVolume(volume: number): Promise<void>;
  setMuted(muted: boolean): Promise<void>;
  setShuffle(shuffle: boolean): Promise<void>;
  setRepeat(repeat: RepeatMode): Promise<void>;
  /** Jump to a row already in the queue. */
  playQueueItem(queueId: Id): Promise<void>;
  /** Replace the queue with these tracks and start at `startIndex`. */
  playNow(trackIds: Id[], startIndex?: number): Promise<void>;
  playNext(trackIds: Id[]): Promise<void>;
  /** `beforeQueueId` (added for drag to queue): insert before that row instead of at the end. */
  addToQueue(trackIds: Id[], beforeQueueId?: Id | null): Promise<void>;
  clearQueue(): Promise<void>;
  setFavourite(trackId: Id, favourite: boolean): Promise<void>;
  /** The tracks of an album, in order, for "play this album". */
  albumTrackIds(albumId: Id): Promise<Id[]>;

  /* Added for 1.3 and 1.6. */
  /**
   * Replace the queue with the list `tracks(request)` pages through and start at row `startIndex`
   * of it. The backend decides how much of a 100,000-row list it really queues.
   */
  playList(request: PageRequest<TrackSort>, startIndex: number): Promise<void>;
  /** Replace the queue with a shuffle of the whole library and start playing. */
  shuffleAll(): Promise<void>;
  /** Move a queue row so it sits just before `beforeQueueId`, or at the end when that is `null`. */
  moveQueueItem(queueId: Id, beforeQueueId: Id | null): Promise<void>;
  /** Removing the playing row moves on to the next one. */
  removeQueueItem(queueId: Id): Promise<void>;
  /** Current stream's waveform when its audio has been analysed. */
  waveform(queueId: Id): Promise<Waveform | null>;
  subscribeWaveform(listener: (update: WaveformUpdate) => void): () => void;
  lyrics(queueId: Id): Promise<TrackLyrics | null>;
  adjustLyrics(queueId: Id, deltaMs: number): Promise<number>;
  applyQuality(queueId: Id): Promise<PlayerState>;
  /**
   * Which formats the server really converts to, found by asking it for a few bytes of each.
   * Checked once per server and remembered; `refresh` asks again. `null` for a server that is not
   * the one in use.
   */
  streamFormats(serverId: Id, refresh?: boolean): Promise<FormatOffers | null>;
  /** The file on the server as its tags describe it, or `null` when the track has left the library. */
  trackSource(trackId: Id): Promise<TrackSource | null>;
}

export interface FormatOffer {
  format: 'opus' | 'mp3' | 'aac';
  available: boolean;
  /** Why not, in plain words. `null` when available. */
  reason: string | null;
}

export interface FormatOffers {
  formats: FormatOffer[];
  /** The file type the check was made with, for example "flac". */
  checkedWith: string | null;
}

export interface TrackSource {
  suffix: string | null;
  bitDepth: number | null;
  /** Hz. */
  sampleRate: number | null;
  bitRateKbps: number | null;
  channels: number | null;
  lossless: boolean;
}

export interface TrackLyrics {
  lines: { start?: number; value: string }[];
  synced: boolean;
  offsetMs: number;
  adjustmentMs: number;
  source: 'structured' | 'legacy' | 'embedded';
}

export interface WaveformUpdate {
  queueId: Id;
  waveform: Waveform | null;
}

export interface Waveform {
  /** Peak per slice, 0 to 1, evenly spaced over the track. The UI resamples to its own width. */
  peaks: number[];
}

/* ---------- Server connection (roadmap 1.1) ---------- */

/** One per pp-subsonic `Error` variant the sign-in form can meet. */
export type ConnectionErrorKind =
  | 'unreachable' | 'auth' | 'certificate' | 'tls' | 'plain-http' | 'protocol' | 'server' | 'keyring' | 'api-key-required';

export interface ConnectionError {
  kind: ConnectionErrorKind;
  /** The field the user should fix, or `null` when no field is at fault. */
  field: 'url' | 'username' | 'password' | null;
  /** The server's own words when it sent any (`server` errors). Shown after ours, never instead. */
  detail: string | null;
  /** `certificate` only: SHA-256 of the certificate the server presented, lowercase hex. */
  fingerprint: string | null;
}

export interface ServerExtension {
  name: string;
  versions: number[];
}

/** What a successful ping told us. */
export interface ServerProbe {
  /** For example "navidrome". */
  serverType: string | null;
  serverVersion: string | null;
  /** The Subsonic API version, for example "1.16.1". */
  apiVersion: string;
  openSubsonic: boolean;
  extensions: ServerExtension[];
  authMode: 'salted-token' | 'api-key';
}

export interface ServerDraft {
  /** Set when editing a saved server. An empty `password` then means "keep the stored one". */
  id?: Id;
  name: string;
  url: string;
  username: string;
  /** Goes to Rust once and from there to the keyring. Never stored or echoed by the UI. */
  password: string;
  allowPlainHttp: boolean;
  /** A fingerprint the user has approved for this address in the trust step. */
  trustedFingerprint: string | null;
}

export type ConnectionResult = { ok: true; probe: ServerProbe } | { ok: false; error: ConnectionError };
export type SaveResult = { ok: true; server: ServerAccount } | { ok: false; error: ConnectionError };

/** A saved server. There is no password field on purpose. */
export interface ServerAccount {
  id: Id;
  name: string;
  url: string;
  username: string;
  probe: ServerProbe;
  allowPlainHttp: boolean;
  /** The one the library and player are using. */
  active: boolean;
  /** ISO 8601, or `null` before the first sync finishes. */
  lastSyncedAt: string | null;
}

export interface ServerApi {
  list(): Promise<ServerAccount[]>;
  /** Pings with these details and saves nothing. */
  test(draft: ServerDraft): Promise<ConnectionResult>;
  /** Tests again, then stores the server and its password. The first saved server becomes active. */
  save(draft: ServerDraft): Promise<SaveResult>;
  remove(serverId: Id): Promise<void>;
  setActive(serverId: Id): Promise<void>;
  /** Rename a saved server. An empty name puts its host name back (music.example.net). Nothing is sent to the server. */
  rename(serverId: Id, name: string): Promise<ServerAccount>;

  /* Added for onboarding and Settings > Server. */
  /** Start syncing the active server's library. Returns at once; progress arrives through `subscribeSync`. */
  sync(): Promise<void>;
  syncStatus(): Promise<SyncStatus>;
  subscribeSync(listener: (status: SyncStatus) => void): () => void;
  /** What Patina may change on that server. All `false` until the user says otherwise. */
  writes(serverId: Id): Promise<ServerWrites>;
  setWrites(serverId: Id, writes: ServerWrites): Promise<void>;
}

export interface ServerWrites {
  /** Report plays to the server (scrobbles, play counts). */
  scrobble: boolean;
  /** Star and unstar on the server when a favourite changes here. */
  favourites: boolean;
  /** Create and change playlists on the server. */
  playlists: boolean;
  /** Save the play queue on the server so other players can pick it up. */
  playQueue: boolean;
}

/* ---------- UI settings that outlive a restart (roadmap 1.3: per-page view settings) ---------- */

/** A small JSON document per key. Rust owns where it lives; the UI owns what is in it. */
export interface SettingsApi {
  get<T>(key: string): Promise<T | null>;
  set(key: string, value: unknown): Promise<void>;
}

export interface CoverApi {
  /**
   * A URL an `<img>` can load under the app's CSP.
   *
   * `sizePx` (added for 1.3) is the edge, in device pixels, the image will be drawn at. A backend
   * that answers with a thumbnail of about that size saves the webview from rescaling a full cover
   * for every tile on every paint, which is the largest cost of flinging the album grid. It is a
   * hint: any size is a correct answer.
   */
  url(coverId: Id, sizePx?: number): string;
  /**
   * The image file itself, for colour extraction. Mock era only: once the Rust player exists it
   * re-themes on track change by itself and the UI stops carrying bytes.
   */
  bytes(coverId: Id): Promise<Uint8Array>;
}

export interface Api {
  library: LibraryApi;
  player: PlayerApi;
  covers: CoverApi;
  /** Added for 1.1 and 1.3. */
  server: ServerApi;
  settings: SettingsApi;
  /** Added for Settings > General and Playback. */
  prefs: PrefsApi;
  /** Added for Settings > About & diagnostics and the developer overlay. */
  diagnostics: DiagnosticsApi;
  /** Added for the artist and album info popovers (plan section 7). */
  info: InfoApi;
  /** Added for the live spectrum in Now Playing (plan section 4). */
  spectrum: SpectrumApi;
}

/* ---------- Live spectrum (plan section 4) ---------- */

export interface SpectrumFrame {
  sequence: number;
  audibleAtMs: number;
  /** Low to high, 0 to 255: -60 dBFS to 0 dBFS. Tapped after ReplayGain and EQ, before the volume. */
  bands: number[];
}

export interface SpectrumSubscription {
  ready: Promise<unknown>;
  /** Stop the frames. Safe to call twice. */
  close(): Promise<void>;
}

export interface SpectrumApi {
  /**
   * Frames of what is being heard, about 60 a second, while the subscription is open. `bands` is
   * 48 to 64. A new subscription replaces the last one. Keep it open through a pause: the bars
   * fall to the floor, then the frames stop.
   */
  subscribe(bands: number, onFrame: (frame: SpectrumFrame) => void): SpectrumSubscription;
}

/* ---------- Artist and album info (plan section 7) ---------- */

export interface InfoLink { label: string; url: string }
export interface SimilarArtist {
  /** `null` when the artist is not in this library. */
  id: Id | null;
  name: string;
}

/** What is known about an artist or an album: local facts at once, the server's text when it arrives. */
export interface EntityInfo {
  id: Id;
  name: string;
  albumCount: number;
  trackCount: number;
  year: number | null;
  firstYear: number | null;
  lastYear: number | null;
  durationSecs: number;
  formats: string[];
  coverId: Id | null;
  /** Biography or album notes, as plain paragraphs. Empty when the server has none. */
  paragraphs: string[];
  links: InfoLink[];
  musicBrainzId: string | null;
  /** An image URL under the app's own cover scheme, or `null`. */
  imageUrl: string | null;
  similarArtists: SimilarArtist[];
  /** The server's text is still being fetched: an `info-updated` event follows. */
  loading: boolean;
  stale: boolean;
}

export interface InfoEvent {
  kind: 'artist' | 'album';
  id: Id;
  serverId: Id;
  error: { code: string; message: string; fingerprint: string | null } | null;
}

export interface InfoApi {
  artist(artistId: Id): Promise<EntityInfo>;
  album(albumId: Id): Promise<EntityInfo>;
  /** Tracks from this library, most played on the server's source first. Empty when the server has none. */
  topSongs(artistId: Id, count: number): Promise<Track[]>;
  similarSongs(trackId: Id, count: number): Promise<Track[]>;
  /** Opens a link in the system browser. The backend only allows last.fm, musicbrainz.org, wikipedia.org and discogs.com. */
  openExternal(url: string): Promise<void>;
  /** Fires when the server's text for an artist or album has arrived, or failed. */
  subscribe(listener: (event: InfoEvent) => void): () => void;
}

/* ---------- Diagnostics (Settings > About & diagnostics, the developer overlay) ---------- */

/**
 * What the app knows about itself, for a bug report. The backend fills in what it can: every group
 * is optional and the UI says "Not reported" for the rest. Nothing in here is a credential: no
 * password, token, salt or API key, and no server address.
 */
export interface DiagnosticsSnapshot {
  app?: { version?: string | null; commit?: string | null; debugBuild?: boolean };
  runtime?: { webkitGtk?: string | null; gtk?: string | null };
  server?: {
    name?: string | null; serverType?: string | null; serverVersion?: string | null; apiVersion?: string | null;
    openSubsonic?: boolean; extensions?: { name: string; versions: number[] }[];
  } | null;
  /** The last sync. `error` is the real error text, not a summary. `finishedAt` is ISO 8601. */
  sync?: {
    status?: 'idle' | 'running' | 'complete' | 'error'; finishedAt?: string | null; error?: string | null;
    /** What that sync fetched and how long it took, when the backend recorded it. */
    albums?: number | null; tracks?: number | null; durationMs?: number | null;
  } | null;
  cache?: Partial<CacheUsage> | null;
  /** The app's own process and its WebKit processes. PSS shares shared pages out fairly, so the total is honest. */
  memory?: { totalPssBytes?: number; processes?: { pid: number; name: string; pssBytes: number; rssBytes?: number | null }[] } | null;
  audio?: {
    output?: string | null;
    /** `null` while nothing is playing. */
    stream?: { codec?: string | null; sampleRate?: number | null; bitDepth?: number | null; channels?: number | null; bitRateKbps?: number | null } | null;
  } | null;
  logDir?: string | null;
}

export interface DiagnosticsApi {
  snapshot(): Promise<DiagnosticsSnapshot>;
  /** The newest `lines` lines of the log, oldest first, already redacted by the backend. */
  logTail(lines: number): Promise<string[]>;
  openLogFolder(): Promise<void>;
  /** Write a zip of the logs and the redacted diagnostics to `path`. */
  exportBundle(path: string): Promise<void>;
  /** Where "Export a debug bundle" offers to save: the Downloads folder, with a dated file name. */
  defaultBundlePath(): Promise<string>;
}


/* ---------- App preferences (Settings > General, Settings > Playback) ---------- */

export type ReplayGainMode = 'off' | 'track' | 'album' | 'auto';

/** How one server's audio is fetched. No entry for a server means the original file. */
export interface Transcode {
  /** `null` is the original file. */
  format: 'opus' | 'mp3' | 'aac' | 'flac' | null;
  /** kbit/s, or `null` to let the server choose. Ignored without a format. */
  maxBitRate: number | null;
}

export interface AppPrefs {
  /** Put the last queue back, paused where it stopped, on start-up. */
  restoreQueue: boolean;
  /** Closing the window while music plays hides it instead of quitting. */
  closeToBackground: boolean;
  /** Megabytes of audio kept on disk. The backend clamps it to 64 to 65,536. */
  audioCacheMb: number;
  gainMode: ReplayGainMode;
  /** dB, -15 to 15. */
  gainPreampDb: number;
  /** dB applied to tracks with no ReplayGain tags, -15 to 15. */
  gainFallbackDb: number;
  gainPreventClipping: boolean;
  /** By server id. */
  transcode: Record<Id, Transcode>;
  /** The transport bar's progress bar, and the mini-player's. With both set to `bar` no track is analysed. */
  progressTransport: ProgressStyle;
  progressNowPlaying: ProgressStyle;
}

/** A progress bar drawn as the track's waveform, or plainly. The same slider either way. */
export type ProgressStyle = 'waveform' | 'bar';

export interface CacheUsage {
  coverFiles: number;
  coverBytes: number;
  audioBytes: number;
  audioLimitBytes: number;
}

export interface OutputDevice {
  /** `null` is the system default. */
  id: Id | null;
  name: string;
}

export interface PrefsApi {
  get(): Promise<AppPrefs>;
  /** Saves and applies. Answers with what was stored, which may be clamped. */
  set(prefs: AppPrefs): Promise<AppPrefs>;
  cacheUsage(): Promise<CacheUsage>;
  /** Empties the cover and audio caches: only files the app itself wrote. */
  clearCache(): Promise<CacheUsage>;
  notifications(): Promise<boolean>;
  setNotifications(enabled: boolean): Promise<void>;
  outputDevices(): Promise<OutputDevice[]>;
  setOutputDevice(deviceId: Id | null): Promise<void>;
  /** Put a saved queue back without starting playback. Tracks no longer in the library are skipped. */
  restoreQueue(trackIds: Id[], index: number, positionSecs: number): Promise<void>;
}
