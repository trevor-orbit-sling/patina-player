/**
 * Mock backend: the design page's sample library and a player that only keeps time.
 * It stands in for pp-library and pp-audio until their Tauri commands exist. No network.
 */
import type {
  Api, Id, LibraryApi, Page, PageRequest, PlayerApi, PlayerState, QueueItem, RepeatMode, Track,
} from '../types';
import { covers } from './covers';
import { ALBUMS, ARTISTS, GENRES, PLAYLISTS, SHELVES, START_QUEUE, TRACKS } from './data';
import { scenario } from './scenario';

const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true });

async function respond<T>(make: () => T): Promise<T> {
  if (scenario === 'slow') await new Promise((done) => setTimeout(done, 1500));
  if (scenario === 'error') throw new Error("Can't read the library. The sample data was told to fail.");
  return make();
}

function page<T>(all: T[], request: PageRequest = {}): Page<T> {
  const offset = request.offset ?? 0;
  return { items: all.slice(offset, offset + (request.limit ?? all.length)), offset, total: all.length };
}

function sorted<T>(all: T[], sort: PageRequest['sort'], read: (item: T, key: string) => string | number | null): T[] {
  if (!sort) return all;
  const direction = sort.descending ? -1 : 1;
  return [...all].sort((a, b) => {
    const [x, y] = [read(a, sort.key), read(b, sort.key)];
    if (x === null || y === null) return x === y ? 0 : x === null ? 1 : -1; // unknowns last
    return direction * (typeof x === 'number' && typeof y === 'number' ? x - y : collator.compare(String(x), String(y)));
  });
}

const library: LibraryApi = {
  counts: () => respond(() => ({
    albums: ALBUMS.length, artists: ARTISTS.length, albumArtists: ARTISTS.length,
    genres: GENRES.length, tracks: TRACKS.length, playlists: PLAYLISTS.length,
  })),
  home: () => respond(() => (Object.keys(SHELVES) as (keyof typeof SHELVES)[])
    .map((id) => ({ id, albums: SHELVES[id]() }))
    .filter((shelf) => shelf.albums.length > 0)),
  albums: (request) => respond(() => page(
    sorted(ALBUMS, request?.sort?.key === 'recently-added' ? undefined : request?.sort, (a, key) => a[key as 'title' | 'artist' | 'year']),
    request,
  )),
  artists: (request) => respond(() => page(sorted(ARTISTS, { key: 'name', descending: false }, (a) => a.name), request)),
  albumArtists: (request) => respond(() => page(sorted(ARTISTS, { key: 'name', descending: false }, (a) => a.name), request)),
  genres: (request) => respond(() => page(sorted(GENRES, { key: 'name', descending: false }, (g) => g.name), request)),
  tracks: (request) => respond(() => page(sorted(TRACKS, request?.sort, (t, key) => t[key as keyof Track] as string | number | null), request)),
  playlists: (request) => respond(() => page(PLAYLISTS, request)),
  search: (query) => respond(() => {
    const q = query.trim().toLowerCase();
    const has = (text: string) => q !== '' && text.toLowerCase().includes(q);
    return {
      query,
      artists: ARTISTS.filter((a) => has(a.name)),
      albums: ALBUMS.filter((a) => has(a.title) || has(a.artist)),
      tracks: TRACKS.filter((t) => has(t.title) || has(t.artist)),
      playlists: PLAYLISTS.filter((p) => has(p.name)),
      genres: GENRES.filter((g) => has(g.name)),
    };
  }),
};

function createPlayer(): PlayerApi {
  const trackById = new Map(TRACKS.map((track) => [track.id, track]));
  let serial = 0;
  const row = (track: Track): QueueItem => ({ queueId: `q${++serial}`, track });
  const rows = (ids: Id[]) => ids.map((id) => trackById.get(id)).filter((t): t is Track => t !== undefined).map(row);

  let queue: QueueItem[] = rows(START_QUEUE);
  let state: PlayerState = {
    status: queue.length ? 'paused' : 'stopped', current: queue[0] ?? null, index: queue.length ? 0 : -1,
    positionSecs: 0, volume: 0.7, muted: false, shuffle: false, repeat: 'all', queueRevision: 0,
  };
  const listeners = new Set<(state: PlayerState) => void>();
  const set = (patch: Partial<PlayerState>) => {
    state = { ...state, ...patch };
    for (const listener of listeners) listener(state);
  };
  const goTo = (index: number, status: PlayerState['status'] = state.status === 'stopped' ? 'playing' : state.status) => {
    if (!queue.length) return set({ status: 'stopped', current: null, index: -1, positionSecs: 0 });
    const wrapped = ((index % queue.length) + queue.length) % queue.length;
    set({ index: wrapped, current: queue[wrapped], positionSecs: 0, status });
  };
  const queueChanged = (patch: Partial<PlayerState> = {}) => set({ ...patch, queueRevision: state.queueRevision + 1 });

  // Keeps time only. There is no audio in the mock.
  setInterval(() => {
    if (state.status !== 'playing' || !state.current) return;
    const next = state.positionSecs + 1;
    if (next < state.current.track.durationSecs) return set({ positionSecs: next });
    if (state.repeat === 'one') return set({ positionSecs: 0 });
    if (state.index === queue.length - 1 && state.repeat === 'off') return set({ status: 'paused', positionSecs: 0 });
    goTo(state.index + 1);
  }, 1000);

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
    seek: async (positionSecs) => {
      if (state.current) set({ positionSecs: Math.min(Math.max(0, positionSecs), state.current.track.durationSecs) });
    },
    setVolume: async (volume) => set({ volume: Math.min(1, Math.max(0, volume)), muted: false }),
    setMuted: async (muted) => set({ muted }),
    setShuffle: async (shuffle) => set({ shuffle }),
    setRepeat: async (repeat: RepeatMode) => set({ repeat }),
    playQueueItem: async (queueId) => {
      const index = queue.findIndex((item) => item.queueId === queueId);
      if (index >= 0) goTo(index, 'playing');
    },
    playNow: async (trackIds, startIndex = 0) => {
      queue = rows(trackIds);
      state = { ...state, queueRevision: state.queueRevision + 1 };
      goTo(startIndex, 'playing');
    },
    playNext: async (trackIds) => {
      queue = [...queue.slice(0, state.index + 1), ...rows(trackIds), ...queue.slice(state.index + 1)];
      if (state.current) queueChanged(); else { state = { ...state, queueRevision: state.queueRevision + 1 }; goTo(0, 'paused'); }
    },
    addToQueue: async (trackIds) => {
      queue = [...queue, ...rows(trackIds)];
      if (state.current) queueChanged(); else { state = { ...state, queueRevision: state.queueRevision + 1 }; goTo(0, 'paused'); }
    },
    clearQueue: async () => {
      queue = [];
      queueChanged({ status: 'stopped', current: null, index: -1, positionSecs: 0 });
    },
    setFavourite: async (trackId, favourite) => {
      const track = trackById.get(trackId);
      if (!track) return;
      track.favourite = favourite;
      queue = queue.map((item) => (item.track.id === trackId ? { ...item, track: { ...track } } : item));
      queueChanged(state.current?.track.id === trackId ? { current: { ...state.current, track: { ...track } } } : {});
    },
    albumTrackIds: async (albumId) => TRACKS.filter((track) => track.albumId === albumId).map((track) => track.id),
  };
}

export function createMockApi(): Api {
  return { library, player: createPlayer(), covers };
}
