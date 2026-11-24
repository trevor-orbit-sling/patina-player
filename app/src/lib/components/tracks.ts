/** Where a track table gets its rows, and how it turns a selection of row numbers into track ids. */
import { api } from '$lib/api';
import type { Id, PageRequest, Track, TrackSort } from '$lib/api';
import { player } from '$lib/player/player.svelte';
import { Pages } from '$lib/virtual/pages.svelte';

export interface TrackSource {
  pages: Pages<Track>;
  /** Ids of rows `offset` to `offset + limit`, loaded or not. */
  ids(offset: number, limit: number): Promise<Id[]>;
  /** Play the list from this row. */
  play(index: number): void;
}

/** A list the library pages through: all tracks, a playlist, an artist's tracks. */
export function listSource(request: PageRequest<TrackSort>): TrackSource {
  return {
    pages: new Pages((offset, limit) => api.library.tracks({ ...request, offset, limit })),
    ids: (offset, limit) => api.library.trackIds({ ...request, offset, limit }),
    play: (index) => void player.playList(request, index),
  };
}

/** A list already in hand: an album's tracks. */
export function fixedSource(tracks: Track[]): TrackSource {
  return {
    pages: Pages.of(tracks),
    ids: async (offset, limit) => tracks.slice(offset, offset + limit).map((track) => track.id),
    play: (index) => void player.playNow(tracks.map((track) => track.id), index),
  };
}

/** The selected rows' track ids, in list order. One request covers the span from first to last. */
export async function idsOf(source: TrackSource, selected: ReadonlySet<number>): Promise<Id[]> {
  const rows = [...selected].sort((a, b) => a - b);
  if (!rows.length) return [];
  const first = rows[0];
  const ids = await source.ids(first, rows[rows.length - 1] - first + 1);
  return rows.length === ids.length ? ids : rows.map((row) => ids[row - first]).filter((id) => id !== undefined);
}
