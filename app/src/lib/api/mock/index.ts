/**
 * Mock backend: a generated 100,000-track library (./library.ts) and a player that only keeps time.
 * It stands in for pp-library and pp-audio until their Tauri commands exist. No network.
 */
import type { Api, AppPrefs, Id, LibraryApi, PlayerApi, PlayerState, PrefsApi, QueueItem, RepeatMode, Track, Waveform } from '../types';
import { covers } from './covers';
import { createInfo } from './info';
import { createSpectrum } from './spectrum';
import { START_QUEUE, lib, queries, search, shelves, trackAt } from './library';
import { scenario } from './scenario';
import { diagnostics } from './diagnostics';
import { server } from './server';
import { settings } from './settings';

/** Most a mock queue holds when a whole list is played. A real backend picks its own figure. */
const QUEUE_CAP = 500;

/**
 * Every library answer arrives on a later task, like a real IPC reply would. A list that only works
 * when its rows arrive in the same turn it asked for them would pass here and fail on Rust.
 */
async function respond<T>(make: () => T): Promise<T> {
  await new Promise((done) => setTimeout(done, scenario === 'slow' ? 1500 : 1));
  if (scenario === 'error') throw new Error("Can't read the library. The sample data was told to fail.");
  return make();
}

const library: LibraryApi = {
  counts: () => respond(() => {
    const { albums, artists, genres, tracks, playlists } = lib();
    return { albums: albums.length, artists: artists.length, albumArtists: artists.length, genres: genres.length, tracks: tracks.length, playlists: playlists.length };
  }),
  home: () => respond(shelves),
  albums: (request) => respond(() => queries.albums(request)),
  artists: (request) => respond(() => queries.artists(request)),
  albumArtists: (request) => respond(() => queries.artists(request)),
  genres: (request) => respond(() => queries.genres(request)),
  tracks: (request) => respond(() => queries.tracks(request)),
  playlists: (request) => respond(() => queries.playlists(request)),
  trackIds: (request) => respond(() => queries.trackIds(request)),
  /* Search answers in the same task: Jump's budget is 30 ms from keystroke to rows. */
  async search(query, options) {
    if (scenario === 'error') throw new Error("Can't search the library. The sample data was told to fail.");
    return search(query, options?.limit);
  },
  album: (albumId) => respond(() => {
    const { albums, albumIndex, albumTracks, tracks } = lib();
    const album = albums[albumIndex.get(albumId) ?? -1];
    return album ? { album, tracks: albumTracks.get(albumId)!.map((at) => tracks[at]) } : null;
  }),
  artist: (artistId) => respond(() => {
    const { artists, albums } = lib();
    const artist = artists.find((entry) => entry.id === artistId);
    if (!artist) return null;
    return { artist, albums: albums.filter((album) => album.artistId === artistId).sort((a, b) => (b.year ?? 0) - (a.year ?? 0)) };
  }),
  playlist: (playlistId) => respond(() => lib().playlists.find((playlist) => playlist.id === playlistId) ?? null),
  genre: (genreId) => respond(() => lib().genres.find((genre) => genre.id === genreId) ?? null),
};

/** A stand-in shape, stable per track. Not a picture of the sound (see `Waveform.placeholder`). */
function placeholderPeaks(seed: string): number[] {
  let a = 2166136261;
  for (const ch of seed) a = Math.imul(a ^ ch.codePointAt(0)!, 16777619);
  const random = () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const [f1, f2, phase] = [2 + random() * 3, 7 + random() * 9, random() * 6];
  return Array.from({ length: 480 }, (_, i) => {
    const x = i / 480;
    const envelope = Math.min(1, x * 14, (1 - x) * 9);
    const body = 0.42 + 0.26 * Math.sin(x * Math.PI * f1 + phase) + 0.14 * Math.sin(x * Math.PI * f2);
    return Math.max(0.06, Math.min(1, envelope * (body + (random() - 0.5) * 0.5)));
  });
}

function createPlayer(): PlayerApi {
  let serial = 0;
  const row = (track: Track): QueueItem => ({ queueId: `q${++serial}`, track });
  const rows = (ids: Id[]) => ids.map(trackAt).filter((t): t is Track => t !== undefined).map(row);

  let queue: QueueItem[] = rows(START_QUEUE);
  let lyricOffset = 0;
  let state: PlayerState = {
    status: queue.length ? 'paused' : 'stopped', current: queue[0] ?? null, index: queue.length ? 0 : -1,
    positionSecs: 0, volume: 0.7, muted: false, shuffle: false, repeat: 'all', queueRevision: 0, revision: 0, seekRevision: 0, stream: null, seekPending: false,
  };
  const listeners = new Set<(state: PlayerState) => void>();
  const set = (patch: Partial<PlayerState>) => {
    state = { ...state, ...patch, revision: state.revision + 1 };
    for (const listener of listeners) listener(state);
  };
  const goTo = (index: number, status: PlayerState['status'] = state.status === 'stopped' ? 'playing' : state.status) => {
    if (!queue.length) return set({ status: 'stopped', current: null, index: -1, positionSecs: 0 });
    const wrapped = ((index % queue.length) + queue.length) % queue.length;
    set({ index: wrapped, current: queue[wrapped], positionSecs: 0, status });
  };
  const queueChanged = (patch: Partial<PlayerState> = {}) => set({ ...patch, queueRevision: state.queueRevision + 1 });
  /** After the queue's order changed under the playing row: find it again by its own id. */
  const reindex = () => queueChanged({ index: state.current ? queue.findIndex((item) => item.queueId === state.current!.queueId) : -1 });
  const replace = (next: QueueItem[], startIndex: number) => {
    queue = next;
    state = { ...state, queueRevision: state.queueRevision + 1 };
    goTo(startIndex, 'playing');
  };
  const insert = (items: QueueItem[], at: number) => {
    queue = [...queue.slice(0, at), ...items, ...queue.slice(at)];
    if (state.current) reindex(); else { state = { ...state, queueRevision: state.queueRevision + 1 }; goTo(0, 'paused'); }
  };

  // Keeps time only. There is no audio in the mock.
  setInterval(() => {
    if (state.status !== 'playing' || !state.current) return;
    const next = state.positionSecs + 1;
    if (next < state.current.track.durationSecs) return set({ positionSecs: next });
    if (state.repeat === 'one') return set({ positionSecs: 0 });
    if (state.index === queue.length - 1 && state.repeat === 'off') return set({ status: 'paused', positionSecs: 0 });
    goTo(state.index + 1);
  }, 1000);

  const waveforms = new Map<Id, Waveform>();

  return {
    state: async () => state,
    queue: async () => queue,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    play: async () => { if (state.current) set({ status: 'playing' }); },
    pause: async () => { if (state.current) set({ status: 'paused' }); },
    next: async () => goTo(state.index + 1),
    previous: async () => (state.positionSecs > 3 ? set({ positionSecs: 0 }) : goTo(state.index - 1)),
    seek: async (positionSecs, queueId) => {
      if (state.current?.queueId === queueId) {
        set({
          positionSecs: Math.min(Math.max(0, positionSecs), state.current.track.durationSecs),
          seekRevision: state.seekRevision + 1,
        });
      }
      return state;
    },
    setVolume: async (volume) => set({ volume: Math.min(1, Math.max(0, volume)), muted: false }),
    setMuted: async (muted) => set({ muted }),
    setShuffle: async (shuffle) => set({ shuffle }),
    setRepeat: async (repeat: RepeatMode) => set({ repeat }),
    playQueueItem: async (queueId) => {
      const index = queue.findIndex((item) => item.queueId === queueId);
      if (index >= 0) goTo(index, 'playing');
    },
    playNow: async (trackIds, startIndex = 0) => replace(rows(trackIds), startIndex),
    playNext: async (trackIds) => insert(rows(trackIds), state.index + 1),
    addToQueue: async (trackIds, beforeQueueId) => {
      const at = beforeQueueId ? queue.findIndex((item) => item.queueId === beforeQueueId) : -1;
      insert(rows(trackIds), at >= 0 ? at : queue.length);
    },
    clearQueue: async () => {
      queue = [];
      queueChanged({ status: 'stopped', current: null, index: -1, positionSecs: 0 });
    },
    setFavourite: async (trackId, favourite) => {
      const track = trackAt(trackId);
      if (!track) return;
      track.favourite = favourite;
      queue = queue.map((item) => (item.track.id === trackId ? { ...item, track: { ...track } } : item));
      queueChanged(state.current?.track.id === trackId ? { current: { ...state.current, track: { ...track } } } : {});
    },
    albumTrackIds: async (albumId) => (lib().albumTracks.get(albumId) ?? []).map((at) => `t${at}`),
    playList: async (request, startIndex) => {
      const order = queries.trackOrder(request);
      if (!order.length) return;
      /* A window around the chosen row: a little before it so Previous works, the rest after. */
      const start = Math.max(0, Math.min(startIndex - 20, order.length - QUEUE_CAP));
      const { tracks } = lib();
      replace(Array.from(order.slice(start, start + QUEUE_CAP), (at) => row(tracks[at])), Math.max(0, startIndex - start));
    },
    shuffleAll: async () => {
      const { tracks } = lib();
      if (!tracks.length) return;
      const chosen = new Set<number>();
      while (chosen.size < Math.min(QUEUE_CAP, tracks.length)) chosen.add(Math.floor(Math.random() * tracks.length));
      replace([...chosen].map((at) => row(tracks[at])), 0);
    },
    moveQueueItem: async (queueId, beforeQueueId) => {
      const moving = queue.find((item) => item.queueId === queueId);
      if (!moving || queueId === beforeQueueId) return;
      const rest = queue.filter((item) => item.queueId !== queueId);
      const at = beforeQueueId ? rest.findIndex((item) => item.queueId === beforeQueueId) : -1;
      rest.splice(at >= 0 ? at : rest.length, 0, moving);
      queue = rest;
      reindex();
    },
    removeQueueItem: async (queueId) => {
      const at = queue.findIndex((item) => item.queueId === queueId);
      if (at < 0) return;
      queue = queue.filter((item) => item.queueId !== queueId);
      if (state.current?.queueId !== queueId) return reindex();
      state = { ...state, queueRevision: state.queueRevision + 1 };
      goTo(Math.min(at, queue.length - 1), queue.length ? state.status : 'stopped');
    },
    subscribeWaveform: () => () => {},
    /* Sample lyrics so both Now Playing layouts can be built without a server: synced for the first
       queue row (with a 200-character line, CJK, right-to-left and an instrumental gap), plain for
       the second, none for the third, and so on round. */
    async lyrics(queueId) {
      const at = queue.findIndex((item) => item.queueId === queueId);
      if (at % 3 === 2) return null;
      const words = [
        'The river keeps its own slow time', 'and every stone remembers rain', '', 'I walked the long way round to find you',
        'A line that will not fit on one row however wide the window is, because whoever wrote it kept adding clauses, and then a few more, until the singer ran out of breath and the page ran out of margin',
        '夜の向こうに灯りがひとつ', 'في آخر الطريق ضوء صغير', 'Hold the note, let it fall', 'Verdigris on the copper bell', 'and we are older than this song',
      ];
      const lines = Array.from({ length: at % 3 === 0 ? 60 : 24 }, (_, index) => ({ start: at % 3 === 0 ? 4000 + index * 6000 : undefined, value: words[index % words.length] }));
      return { lines, synced: at % 3 === 0, offsetMs: 0, adjustmentMs: lyricOffset, source: 'structured' };
    },
    adjustLyrics: async (_queueId, deltaMs) => (lyricOffset += deltaMs),
    applyQuality: async () => state,
    /* The sample server converts to Opus and MP3 and has no AAC converter, so the picker's
       "unavailable, and why" state is on show in the mock. */
    streamFormats: async () => ({
      checkedWith: 'flac',
      formats: [
        { format: 'opus', available: true, reason: null },
        { format: 'mp3', available: true, reason: null },
        { format: 'aac', available: false, reason: 'The server has no AAC converter set up. It sent Opus instead.' },
      ],
    }),
    async trackSource(trackId) {
      const found = /^([A-Za-z0-9]+)(?: (\d+)\/([\d.]+))?(?: (\d+)(?: kbps)?)?$/.exec(trackAt(trackId)?.quality ?? '');
      if (!found) return null;
      const suffix = found[1].toLowerCase();
      const lossless = ['flac', 'alac', 'wav'].includes(suffix);
      return {
        suffix, lossless, channels: 2, bitDepth: found[2] ? Number(found[2]) : null, sampleRate: found[3] ? Number(found[3]) * 1000 : null,
        bitRateKbps: found[4] ? Number(found[4]) : found[2] ? Math.round(Number(found[2]) * Number(found[3]) * 2 * 0.58) : null,
      };
    },
    async waveform(queueId) {
      const trackId = queue.find((row) => row.queueId === queueId)?.track.id ?? queueId;
      let wave = waveforms.get(trackId);
      if (!wave) {
        if (waveforms.size > 64) waveforms.clear();
        waveforms.set(trackId, (wave = { peaks: placeholderPeaks(trackId) }));
      }
      return wave;
    },
  };
}

export function createMockApi(): Api {
  /* The real library has its search index on disk. The mock builds its own shortly after start-up,
     so the first keystroke in Jump is not the one that pays for it. */
  if (typeof window !== 'undefined') setTimeout(() => search('warm up'), 400);
  const player = createPlayer();
  /* The sample spectrum moves only while the sample player is "playing". */
  let playing = false;
  player.subscribe((state) => { playing = state.status === 'playing'; });
  void player.state().then((state) => { playing = state.status === 'playing'; });
  /* Preferences in the mock live for the session and change nothing: there is no audio to change. */
  let prefs: AppPrefs = {
    restoreQueue: true, closeToBackground: false, audioCacheMb: 1024, gainMode: 'off', gainPreampDb: 0, gainFallbackDb: 0,
    gainPreventClipping: true, transcode: {}, progressTransport: 'waveform', progressNowPlaying: 'waveform',
  };
  let notifications = false;
  let usage = { coverFiles: 412, coverBytes: 38_400_000, audioBytes: 512_000_000, audioLimitBytes: 1024 * 1024 * 1024 };
  const prefsApi: PrefsApi = {
    get: async () => prefs,
    set: async (next) => {
      prefs = { ...next, audioCacheMb: Math.min(65_536, Math.max(64, Math.round(next.audioCacheMb))) };
      usage = { ...usage, audioLimitBytes: prefs.audioCacheMb * 1024 * 1024, audioBytes: Math.min(usage.audioBytes, prefs.audioCacheMb * 1024 * 1024) };
      return prefs;
    },
    cacheUsage: async () => usage,
    clearCache: async () => (usage = { ...usage, coverFiles: 0, coverBytes: 0, audioBytes: 0 }),
    notifications: async () => notifications,
    setNotifications: async (enabled) => { notifications = enabled; },
    outputDevices: async () => [{ id: null, name: 'System default' }, { id: 'mock-usb', name: 'Scarlett 2i2 USB (sample)' }],
    setOutputDevice: async () => {},
    restoreQueue: async (trackIds, index) => { await player.playNow(trackIds, index); await player.pause(); },
  };
  return { library, player, covers, server, settings, prefs: prefsApi, diagnostics, info: createInfo(), spectrum: createSpectrum(() => playing) };
}
