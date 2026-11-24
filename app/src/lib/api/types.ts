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
}

export interface SearchResults {
  query: string;
  artists: Artist[];
  albums: Album[];
  tracks: Track[];
  playlists: Playlist[];
  genres: Genre[];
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
  id: 'recently-added' | 'recently-played' | 'favourite-albums';
  albums: Album[];
}

export type AlbumSort = 'recently-added' | 'title' | 'artist' | 'year';
export type TrackSort = 'title' | 'artist' | 'album' | 'year' | 'playCount' | 'durationSecs';

export interface LibraryApi {
  counts(): Promise<LibraryCounts>;
  home(): Promise<HomeShelf[]>;
  albums(request?: PageRequest<AlbumSort>): Promise<Page<Album>>;
  artists(request?: PageRequest): Promise<Page<Artist>>;
  albumArtists(request?: PageRequest): Promise<Page<Artist>>;
  genres(request?: PageRequest): Promise<Page<Genre>>;
  tracks(request?: PageRequest<TrackSort>): Promise<Page<Track>>;
  playlists(request?: PageRequest): Promise<Page<Playlist>>;
  search(query: string): Promise<SearchResults>;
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
  seek(positionSecs: number): Promise<void>;
  setVolume(volume: number): Promise<void>;
  setMuted(muted: boolean): Promise<void>;
  setShuffle(shuffle: boolean): Promise<void>;
  setRepeat(repeat: RepeatMode): Promise<void>;
  /** Jump to a row already in the queue. */
  playQueueItem(queueId: Id): Promise<void>;
  /** Replace the queue with these tracks and start at `startIndex`. */
  playNow(trackIds: Id[], startIndex?: number): Promise<void>;
  playNext(trackIds: Id[]): Promise<void>;
  addToQueue(trackIds: Id[]): Promise<void>;
  clearQueue(): Promise<void>;
  setFavourite(trackId: Id, favourite: boolean): Promise<void>;
  /** The tracks of an album, in order, for "play this album". */
  albumTrackIds(albumId: Id): Promise<Id[]>;
}

export interface CoverApi {
  /** A URL an `<img>` can load under the app's CSP. */
  url(coverId: Id): string;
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
}
