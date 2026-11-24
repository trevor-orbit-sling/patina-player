/**
 * Sample artist and album info for the popovers (plan section 7). Local facts come back at once
 * with `loading: true`; the "server's" text follows after a moment through the event, as the real
 * backend does. Every third artist has no biography and one album's fetch fails, so the empty and
 * error states are on show without a server.
 */
import type { EntityInfo, Id, InfoApi, InfoEvent } from '../types';
import { lib } from './library';

const BIO = [
  'Sample biography. The real one comes from the music server, which asks Last.fm for it: where the artist is from, the years they were active, and the records they are known for.',
  'A second paragraph, so that “Read more” has something to open. It runs a little longer than the first and mentions collaborators, a change of label, and a long silence before the most recent album.',
  'A third, shorter paragraph about what came after.',
];
const NOTES = [
  'Sample album notes. The server\u2019s own notes say when and where the album was recorded and who played on it.',
  'A second paragraph about the reissue and what was added to it.',
];

export function createInfo(): InfoApi {
  const listeners = new Set<(event: InfoEvent) => void>();
  const ready = new Set<string>();
  const later = (kind: 'artist' | 'album', id: Id, fails: boolean) => {
    const key = `${kind}:${id}`;
    if (ready.has(key)) return false;
    setTimeout(() => {
      if (!fails) ready.add(key);
      const event: InfoEvent = { kind, id, serverId: 'sample', error: fails ? { code: 'unreachable', message: 'Can\u2019t reach the server for this album\u2019s notes.', fingerprint: null } : null };
      for (const listener of listeners) listener(event);
    }, 700);
    return true;
  };
  return {
    async artist(artistId) {
      const { artists, albums, tracks } = lib();
      const at = artists.findIndex((entry) => entry.id === artistId);
      const artist = artists[at];
      if (!artist) throw { code: 'missing', message: 'That artist is no longer in the library.' };
      const own = albums.filter((album) => album.artistId === artistId);
      const years = own.map((album) => album.year).filter((year): year is number => year !== null);
      const loading = later('artist', artistId, false);
      const silent = at % 3 === 2;
      const info: EntityInfo = {
        id: artist.id, name: artist.name, albumCount: own.length, trackCount: tracks.filter((track) => track.artistId === artistId).length,
        year: null, firstYear: years.length ? Math.min(...years) : null, lastYear: years.length ? Math.max(...years) : null,
        durationSecs: own.reduce((sum, album) => sum + album.durationSecs, 0), formats: [], coverId: own[0]?.coverId ?? null,
        paragraphs: loading || silent ? [] : BIO,
        links: loading || silent ? [] : [{ label: 'Last.fm', url: `https://www.last.fm/music/${encodeURIComponent(artist.name)}` }, { label: 'MusicBrainz', url: 'https://musicbrainz.org/artist/00000000-0000-0000-0000-000000000000' }],
        musicBrainzId: null, imageUrl: null,
        similarArtists: loading || silent ? [] : [
          ...[artists[(at + 1) % artists.length], artists[(at + 2) % artists.length]].map(({ id, name }) => ({ id, name })),
          { id: null, name: 'An artist who is not in this library, with a long name' },
        ],
        loading, stale: false,
      };
      return info;
    },
    async album(albumId) {
      const { albums } = lib();
      const at = albums.findIndex((entry) => entry.id === albumId);
      const album = albums[at];
      if (!album) throw { code: 'missing', message: 'That album is no longer in the library.' };
      const fails = at === 1;
      const loading = later('album', albumId, fails);
      return {
        id: album.id, name: album.title, albumCount: 1, trackCount: album.trackCount, year: album.year, firstYear: album.year, lastYear: album.year,
        durationSecs: album.durationSecs, formats: album.quality ? [album.quality.split(' ')[0]] : [], coverId: album.coverId,
        paragraphs: loading || fails ? [] : NOTES,
        links: loading || fails ? [] : [{ label: 'Last.fm', url: `https://www.last.fm/music/${encodeURIComponent(album.artist)}/${encodeURIComponent(album.title)}` }, { label: 'MusicBrainz', url: 'https://musicbrainz.org/release/00000000-0000-0000-0000-000000000000' }],
        musicBrainzId: null, imageUrl: null, similarArtists: [], loading, stale: false,
      };
    },
    async topSongs(artistId, count) {
      return lib().tracks.filter((track) => track.artistId === artistId).slice(0, count);
    },
    async similarSongs(trackId, count) {
      const { tracks } = lib();
      const at = tracks.findIndex((track) => track.id === trackId);
      return at < 0 ? [] : tracks.slice(at + 1, at + 1 + count);
    },
    async openExternal() { /* no browser to open in the mock */ },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
