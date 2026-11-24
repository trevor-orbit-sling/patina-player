import { invoke } from '$lib/debug/ipc';
import { Channel } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { createSubscriber } from 'svelte/reactivity';
import type {
  Album, Api, Artist, BackendFailure, DesktopApi, DiagnosticsSnapshot, Genre, Id, LibraryApi, PageRequest, PlaybackPosition,
  PlayerApi, PlayerState, Playlist, SearchResults, ServerWrites, SpectrumFrame, SyncStatus, Track, TrackSort,
} from './types';

type ConnectionErrorKind =
  | 'unreachable' | 'auth' | 'certificate' | 'tls' | 'plain-http' | 'protocol' | 'server' | 'keyring' | 'api-key-required';

interface ConnectionError {
  kind: ConnectionErrorKind;
  field: 'url' | 'username' | 'password' | null;
  detail: string | null;
  fingerprint: string | null;
}

interface ServerProbe {
  serverType: string | null;
  serverVersion: string | null;
  apiVersion: string;
  openSubsonic: boolean;
  extensions: { name: string; versions: number[] }[];
  authMode: 'salted-token' | 'api-key';
}

interface ServerDraft {
  id?: Id;
  name: string;
  url: string;
  username: string;
  password: string;
  allowPlainHttp: boolean;
  trustedFingerprint: string | null;
  useApiKey?: boolean;
}

interface ServerAccount {
  id: Id;
  name: string;
  url: string;
  username: string;
  probe: ServerProbe;
  allowPlainHttp: boolean;
  active: boolean;
  lastSyncedAt: string | null;
}

type ConnectionResult = { ok: true; probe: ServerProbe } | { ok: false; error: ConnectionError };
type SaveResult = { ok: true; server: ServerAccount } | { ok: false; error: ConnectionError };

type SearchHit =
  | { kind: 'artist'; item: Artist }
  | { kind: 'album'; item: Album }
  | { kind: 'track'; item: Track }
  | { kind: 'genre'; item: Genre }
  | { kind: 'playlist'; item: Playlist };

export interface TauriApi extends Api {
  library: LibraryApi & {
    search(query: string, options?: { limit?: number }): Promise<SearchResults & { top?: SearchHit | null; recent?: SearchHit[] }>;
    recordJump(kind: SearchHit['kind'], id: Id): Promise<void>;
    album(id: Id): Promise<{ album: Album; tracks: Track[] } | null>;
    artist(id: Id): Promise<{ artist: Artist; albums: Album[] } | null>;
    genre(id: Id): Promise<Genre | null>;
    playlist(id: Id): Promise<Playlist | null>;
    trackIds(request?: PageRequest<TrackSort>): Promise<Id[]>;
  };
  player: PlayerApi & {
    addToQueue(trackIds: Id[], beforeQueueId?: Id | null): Promise<void>;
    moveQueueItem(queueId: Id, beforeQueueId: Id | null): Promise<void>;
    removeQueueItem(queueId: Id): Promise<void>;
    playList(request: PageRequest<TrackSort>, startIndex: number): Promise<void>;
    shuffleAll(): Promise<void>;
    outputDevices(): Promise<{ id: Id | null; name: string }[]>;
    setOutputDevice(deviceId: Id | null): Promise<void>;
    subscribePosition(listener: (position: PlaybackPosition) => void): () => void;
    subscribeQueue(listener: (revision: number) => void): () => void;
    subscribeError(listener: (error: BackendFailure) => void): () => void;
  };
  server: {
    list(): Promise<ServerAccount[]>;
    test(draft: ServerDraft): Promise<ConnectionResult>;
    save(draft: ServerDraft): Promise<SaveResult>;
    remove(id: Id): Promise<void>;
    setActive(id: Id): Promise<void>;
    rename(id: Id, name: string): Promise<ServerAccount>;
    sync(): Promise<void>;
    syncStatus(): Promise<SyncStatus>;
    subscribeSync(listener: (status: SyncStatus) => void): () => void;
    writes(id: Id): Promise<ServerWrites>;
    setWrites(id: Id, writes: ServerWrites): Promise<void>;
  };
  settings: {
    get<T>(key: string): Promise<T | null>;
    set(key: string, value: unknown): Promise<void>;
  };
  desktop: DesktopApi;
}

function subscribe<T>(name: string, listener: (payload: T) => void): () => void {
  let disposed = false;
  const registration = listen<T>(name, ({ payload }) => {
    if (!disposed) listener(payload);
  }).catch(() => undefined);
  return () => {
    disposed = true;
    void registration.then((unlisten) => unlisten?.());
  };
}

const coverOrigin = 'patina-cover://localhost';

export function mockCoverUrl(id: Id): string {
  return `${coverOrigin}/mock/${encodeURIComponent(id)}`;
}

/** Sizes the cover scheme serves (app/src-tauri/src/covers.rs). */
const COVER_SIZES = [96, 160, 320, 640, 1024] as const;

/** Smallest served size covering the requested edge (callers pass device pixels). */
function coverSize(sizePx?: number): number {
  if (!sizePx) return 320;
  return COVER_SIZES.find((size) => size >= sizePx) ?? 1024;
}

function coverUrl(id: Id, sizePx?: number): string {
  const encoded = Array.from(new TextEncoder().encode(id), (byte) => byte.toString(16).padStart(2, '0')).join('');
  return `${coverOrigin}/art/${coverSize(sizePx)}/${encoded}`;
}

function connectionError(value: unknown): ConnectionError {
  const error = value as Partial<BackendFailure> | null;
  const fields = {
    unreachable: 'url', certificate: 'url', tls: 'url', 'plain-http': 'url', protocol: 'url',
    auth: 'password', 'api-key-required': 'password', keyring: null, server: null,
  } as const;
  const code = error?.code as ConnectionErrorKind | undefined;
  const kind = code && Object.hasOwn(fields, code) ? code : 'server';
  return {
    kind, field: fields[kind], fingerprint: error?.fingerprint ?? null,
    detail: kind === 'server' ? error?.message ?? null : null,
  };
}

async function test(draft: ServerDraft): Promise<ConnectionResult> {
  try {
    return { ok: true, probe: await invoke<ServerProbe>('server_test', { input: draft }) };
  } catch (error) {
    return { ok: false, error: connectionError(error) };
  }
}

async function save(draft: ServerDraft): Promise<SaveResult> {
  try {
    return { ok: true, server: await invoke<ServerAccount>('server_save', { input: draft }) };
  } catch (error) {
    return { ok: false, error: connectionError(error) };
  }
}

/** `diagnostics_snapshot` as the backend sends it (app/src-tauri/src/diagnostics.rs). */
interface BackendDiagnostics {
  appVersion?: string; gitCommit?: string | null; webkitGtkVersion?: string | null; gtkVersion?: string | null; debugBuild?: boolean;
  lastSync?: { at?: number; ok?: boolean; error?: string | null; albums?: number; tracks?: number; durationMs?: number } | null;
  memory?: { process?: string; pid: number; pssBytes?: number | null; rssBytes?: number | null }[] | null;
  audio?: { output?: string | null; streamFormat?: { codec?: string | null; sampleRate?: number | null; channels?: number | null; bitDepth?: number | null; bitrateKbps?: number | null } | null } | null;
}

/**
 * Into the shape the UI reads. The backend's `server` and `cache` groups are left out on purpose:
 * the window already has both in more detail (the server's name and API version, covers and audio
 * apart), and Settings > About falls back to those.
 */
function diagnosticsFromBackend(raw: BackendDiagnostics): DiagnosticsSnapshot {
  // The kernel cuts a process name to 15 characters ("WebKitWebProces"): give the known ones their whole name back.
  const whole = (name: string) => ['WebKitWebProcess', 'WebKitNetworkProcess', 'WebKitGPUProcess'].find((known) => name.length === 15 && known.startsWith(name)) ?? name;
  const processes = (raw.memory ?? []).map((p) => ({ pid: p.pid, name: p.process ? whole(p.process) : `process ${p.pid}`, pssBytes: p.pssBytes ?? 0, rssBytes: p.rssBytes ?? null }));
  const last = raw.lastSync;
  const stream = raw.audio?.streamFormat;
  return {
    app: { version: raw.appVersion ?? null, commit: raw.gitCommit ?? null, debugBuild: raw.debugBuild ?? import.meta.env.DEV },
    runtime: { webkitGtk: raw.webkitGtkVersion ?? null, gtk: raw.gtkVersion ?? null },
    sync: last ? {
      status: last.ok ? 'complete' : 'error', finishedAt: last.at ? new Date(last.at * 1000).toISOString() : null, error: last.error ?? null,
      albums: last.albums ?? null, tracks: last.tracks ?? null, durationMs: last.durationMs ?? null,
    } : undefined,
    memory: processes.length ? { processes, totalPssBytes: processes.reduce((sum, p) => sum + p.pssBytes, 0) } : null,
    audio: raw.audio ? {
      output: raw.audio.output ?? null,
      stream: stream ? { codec: stream.codec ?? null, sampleRate: stream.sampleRate ?? null, bitDepth: stream.bitDepth ?? null, channels: stream.channels ?? null, bitRateKbps: stream.bitrateKbps ?? null } : null,
    } : null,
  };
}

/** patina-player-debug-20261124-1912.zip: sorts by date, and two exports a minute apart do not collide. */
export function bundleName(now = new Date()): string {
  const two = (n: number) => String(n).padStart(2, '0');
  return `patina-player-debug-${now.getFullYear()}${two(now.getMonth() + 1)}${two(now.getDate())}-${two(now.getHours())}${two(now.getMinutes())}.zip`;
}

export function createTauriApi(): TauriApi {
  // A sync commits batches while pages can already read the mirror. Re-run active Svelte
  // queries on completion so the first signed-in Home and sidebar pick up the finished library.
  const trackLibrary = createSubscriber((update) =>
    subscribe<SyncStatus>('library:sync', (status) => {
      if (status.status === 'complete') update();
    }),
  );
  function read<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    trackLibrary();
    return invoke<T>(command, args);
  }
  return {
    library: {
      counts: () => read('library_counts'),
      home: () => read('library_home'),
      albums: (request) => read('library_albums', { request }),
      artists: (request) => read('library_artists', { request }),
      albumArtists: (request) => read('library_album_artists', { request }),
      genres: (request) => read('library_genres', { request }),
      tracks: (request) => read('library_tracks', { request }),
      playlists: (request) => read('library_playlists', { request }),
      search: (query: string, options?: { limit?: number }) => read('library_search', { query, limit: options?.limit }),
      recordJump: (kind, id) => invoke('library_record_jump', { kind, id }),
      album: (id) => read('library_album', { id }),
      artist: (id) => read('library_artist', { id }),
      playlist: (id) => read('library_playlist', { id }),
      genre: (id) => read('library_genre', { id }),
      trackIds: (request) => read('library_track_ids', { request }),
    },
    player: {
      state: () => invoke('player_state'),
      queue: () => invoke('player_queue'),
      subscribe: (listener) => subscribe<PlayerState>('player:state', listener),
      subscribePosition: (listener) => subscribe<PlaybackPosition>('player:position', listener),
      subscribeQueue: (listener) => subscribe<number>('player:queue', listener),
      subscribeError: (listener) => subscribe<BackendFailure>('player:error', listener),
      play: () => invoke('player_play'),
      pause: () => invoke('player_pause'),
      next: () => invoke('player_next'),
      previous: () => invoke('player_previous'),
      seek: (positionSecs, queueId) => invoke('player_seek', { positionSecs, queueId }),
      setVolume: (volume) => invoke('player_set_volume', { volume }),
      setMuted: (muted) => invoke('player_set_muted', { muted }),
      setShuffle: (shuffle) => invoke('player_set_shuffle', { shuffle }),
      setRepeat: (repeat) => invoke('player_set_repeat', { repeat }),
      playQueueItem: (queueId) => invoke('player_play_queue_item', { queueId }),
      playNow: (trackIds, startIndex) => invoke('player_play_now', { trackIds, startIndex }),
      playNext: (trackIds) => invoke('player_play_next', { trackIds }),
      addToQueue: (trackIds: Id[], beforeQueueId?: Id | null) => invoke('player_add_to_queue', { trackIds, beforeQueueId }),
      moveQueueItem: (queueId, beforeQueueId) => invoke('player_move_queue_item', { queueId, beforeQueueId }),
      removeQueueItem: (queueId) => invoke('player_remove_queue_item', { queueId }),
      clearQueue: () => invoke('player_clear_queue'),
      setFavourite: (trackId, favourite) => invoke('player_set_favourite', { trackId, favourite }),
      albumTrackIds: (albumId) => invoke('player_album_track_ids', { albumId }),
      playList: (request: PageRequest<TrackSort>, startIndex: number) => invoke('player_play_list', { request, startIndex }),
      shuffleAll: () => invoke('player_shuffle_all'),
      waveform: (queueId) => invoke('player_waveform', { queueId }),
      subscribeWaveform: (listener) => subscribe('player:waveform', listener),
      lyrics: (queueId) => invoke('player_lyrics', { queueId }),
      adjustLyrics: (queueId, deltaMs) => invoke('player_adjust_lyrics', { queueId, deltaMs }),
      applyQuality: (queueId) => invoke('player_apply_quality', { queueId }),
      streamFormats: (serverId, refresh = false) => invoke('quality_formats', { serverId, refresh }),
      trackSource: (trackId) => invoke('quality_source', { trackId }),
      outputDevices: () => invoke('player_output_devices'),
      setOutputDevice: (deviceId) => invoke('player_set_output_device', { deviceId }),
    },
    covers: {
      url: coverUrl,
      bytes: async (coverId) => new Uint8Array(await invoke<ArrayBuffer>('cover_bytes', { coverId })),
    },
    server: {
      list: () => invoke('server_list'),
      test,
      save,
      remove: (id) => invoke('server_remove', { id }),
      setActive: (id) => invoke('server_set_active', { id }),
      rename: (id, name) => invoke('server_rename', { id, name }),
      sync: () => invoke('library_sync'),
      syncStatus: () => invoke('library_sync_status'),
      subscribeSync: (listener) => subscribe<SyncStatus>('library:sync', listener),
      writes: (id) => invoke('server_writes', { id }),
      setWrites: (id, writes) => invoke('server_set_writes', { id, writes }),
    },
    settings: {
      get: <T>(key: string) => invoke<T | null>('settings_get', { key }),
      set: (key, value) => invoke('settings_set', { key, value }),
    },
    prefs: {
      get: () => invoke('prefs_get'),
      set: (document) => invoke('prefs_set', { document }),
      cacheUsage: () => invoke('cache_usage'),
      clearCache: () => invoke('cache_clear'),
      notifications: async () => (await invoke<{ notifications: boolean }>('desktop_preferences')).notifications,
      setNotifications: (enabled) => invoke('desktop_set_notifications', { enabled }),
      outputDevices: () => invoke('player_output_devices'),
      setOutputDevice: (deviceId) => invoke('player_set_output_device', { deviceId }),
      restoreQueue: (trackIds, index, positionSecs) => invoke('player_restore', { trackIds, index, positionSecs }),
    },
    diagnostics: {
      snapshot: async () => diagnosticsFromBackend(await invoke<BackendDiagnostics>('diagnostics_snapshot')),
      logTail: (lines) => invoke<string[]>('log_tail', { lines }),
      openLogFolder: () => invoke('log_open_folder'),
      exportBundle: (path) => invoke('debug_bundle_export', { path }),
      defaultBundlePath: async () => {
        const { downloadDir, homeDir, join } = await import('@tauri-apps/api/path');
        // Not every session has a Downloads folder set (a bare window manager, a test session): home is next best.
        return join(await downloadDir().catch(() => homeDir()), bundleName());
      },
    },
    spectrum: {
      subscribe(bands, onFrame) {
        let closed = false;
        const stream = new Channel<SpectrumFrame>((frame) => { if (!closed) onFrame(frame); });
        const ready = invoke<number>('spectrum_subscribe', { bands, stream });
        return {
          ready,
          async close() {
            if (closed) return;
            closed = true;
            const subscriptionId = await ready.catch(() => null);
            if (subscriptionId !== null) await invoke<void>('spectrum_unsubscribe', { subscriptionId }).catch(() => {});
          },
        };
      },
    },
    info: {
      artist: (artistId) => invoke('artist_info', { artistId }),
      album: (albumId) => invoke('album_info', { albumId }),
      topSongs: (artistId, count) => invoke('artist_top_songs', { artistId, count }),
      similarSongs: (trackId, count) => invoke('similar_songs', { trackId, count }),
      openExternal: (url) => invoke('open_external', { url }),
      subscribe: (listener) => subscribe('info-updated', listener),
    },
    desktop: {
      preferences: () => invoke('desktop_preferences'),
      setNotifications: (enabled) => invoke('desktop_set_notifications', { enabled }),
      panelWidths: () => invoke('desktop_panel_widths'),
      setPanelWidths: (sidebar, queue) => invoke('desktop_set_panel_widths', { sidebar, queue }),
      subscribeButtonLayout: (listener) => subscribe<string>('desktop:button-layout', listener),
    },
  };
}
