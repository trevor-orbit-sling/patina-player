/**
 * The sample library from design/master.html: realistic metadata with CJK and very long titles.
 * Cover ids match the generated PNGs in ./covers (see gen_covers.py). "dots" has no cover on purpose.
 */
import type { Album, Artist, Genre, Playlist, Track } from '../types';
import { hasCover } from './covers';
import { scenario } from './scenario';

const slug = (text: string) => encodeURIComponent(text.toLowerCase().replace(/\s+/g, '-'));

type AlbumRow = [id: string, title: string, artist: string, year: number | null, quality: string | null, genre: string | null];
const ALBUM_ROWS: AlbumRow[] = [
  ['satchidananda', 'Journey in Satchidananda', 'Alice Coltrane', 1971, 'FLAC 24/96', 'Spiritual jazz'],
  ['blue', 'Blue', 'Joni Mitchell', 1971, 'FLAC 24/192', 'Folk'],
  ['green', 'GREEN', '吉村弘', 1986, 'FLAC 16/44', '環境音楽'],
  ['heaven', 'Heaven or Las Vegas', 'Cocteau Twins', 1990, 'FLAC 16/44', 'Dream pop'],
  ['lamp', 'ランプ幻想', 'Lamp', 2008, 'FLAC 16/44', 'Art pop'],
  ['idler', 'The Idler Wheel Is Wiser Than the Driver of the Screw and Whipping Cords Will Serve You More Than Ropes Will Ever Do', 'Fiona Apple', 2012, 'FLAC 24/96', 'Art pop'],
  ['illinois', 'Illinois', 'Sufjan Stevens', 2005, 'MP3 320', 'Folk'],
  ['mhtrtc', 'Music Has the Right to Children', 'Boards of Canada', 1998, 'FLAC 16/44', 'Ambient'],
  ['promises', 'Promises', 'Floating Points, Pharoah Sanders & The London Symphony Orchestra', 2021, 'FLAC 24/96', 'Spiritual jazz'],
  ['vespertine', 'Vespertine', 'Björk', 2001, 'FLAC 16/44', 'Art pop'],
  ['agaetis', 'Ágætis byrjun', 'Sigur Rós', 1999, 'FLAC 16/44', 'Dream pop'],
  ['eden', 'Spirit of Eden', 'Talk Talk', 1988, 'FLAC 24/96', 'Art pop'],
  ['dots', 'Dots and Loops', 'Stereolab', 1997, 'FLAC 16/44', 'Art pop'],
  ['knives', '千のナイフ', '坂本龍一', 1978, 'FLAC 24/96', '環境音楽'],
  ['plantasia', "Mother Earth's Plantasia", 'Mort Garson', 1976, 'FLAC 16/44', 'Ambient'],
  ['untrue', 'Untrue', 'Burial', 2007, 'FLAC 16/44', 'Trip hop'],
  ['mezzanine', 'Mezzanine', 'Massive Attack', 1998, 'FLAC 16/44', 'Trip hop'],
  ['melody', 'All Melody', 'Nils Frahm', 2018, 'FLAC 24/96', 'Ambient'],
  ['nothing', 'And Then Nothing Turned Itself Inside-Out', 'Yo La Tengo', 2000, 'FLAC 16/44', 'Dream pop'],
  ['dummy', 'Dummy', 'Portishead', 1994, 'FLAC 16/44', 'Trip hop'],
  ['saw', 'Selected Ambient Works 85–92', 'Aphex Twin', 1992, 'FLAC 16/44', 'Ambient'],
  ['kind', 'Kind of Blue', 'Miles Davis', 1959, 'FLAC 24/192', 'Jazz'],
];

/* Worst case (ui-craft S5.2.3): plausible extremes, spread across the first rows. */
const WORST_ALBUMS: AlbumRow[] = [
  ['worst-short', 'Ø', 'Io', null, null, null],
  ['worst-unbroken', 'Pneumonoultramicroscopicsilicovolcanoconiosis_Remastered_Deluxe_Anniversary_Edition_2019.flac', 'Wolfeschlegelsteinhausenbergerdorff-Hubert Blaine Sr.', 2019, 'DSD256 11.2 MHz', 'Neoclassical dark ambient drone'],
  ['worst-emoji', '🌊 Tides (Deluxe) 🌊', '👩‍🎤 Mara', 2024, 'Opus 128', null],
  ['worst-rtl', 'ألف ليلة وليلة', 'أم كلثوم', 1969, 'FLAC 16/44', 'طرب'],
  ['worst-markup', '<b>Bold</b> &amp; "Quotes" **stars**', 'Sigur Rós & múm & Jóhann Jóhannsson & Ólafur Arnalds', 2002, 'MP3 96', 'Post-rock'],
];

type TrackRow = [title: string, album: string, secs: number, plays: number, favourite: boolean];
const TRACK_ROWS: TrackRow[] = [
  ['Journey in Satchidananda', 'satchidananda', 399, 41, true],
  ['A Case of You', 'blue', 260, 63, true],
  ['GREEN', 'green', 303, 18, false],
  ['Cherry-coloured Funk', 'heaven', 192, 87, true],
  ['雨降る夜の向こう', 'lamp', 251, 12, false],
  ["The Black Hawk War, or, How to Demolish an Entire Civilization and Still Feel Good About Yourself in the Morning, or, We Apologize for the Inconvenience but You're Going to Have to Leave Now", 'illinois', 134, 9, false],
  ['Roygbiv', 'mhtrtc', 151, 55, true],
  ['Shiva-Loka', 'satchidananda', 397, 23, false],
  ['Pagan Poetry', 'vespertine', 314, 31, false],
  ['Svefn-g-englar', 'agaetis', 604, 14, true],
  ['Every Single Night', 'idler', 213, 27, false],
  ['Movement 6', 'promises', 531, 8, false],
  ['千のナイフ', 'knives', 574, 6, false],
  ['Miss Modular', 'dots', 269, 19, false],
  ['Archangel', 'untrue', 238, 44, true],
  ['Teardrop', 'mezzanine', 330, 72, true],
  ['I Believe in You', 'eden', 370, 16, false],
  ['Plantasia', 'plantasia', 201, 35, false],
  ['Blue in Green', 'kind', 337, 29, false],
  ['Xtal', 'saw', 293, 22, false],
  ['Sunset', 'melody', 244, 11, false],
  ['Our Way to Fall', 'nothing', 258, 20, false],
  ['Roads', 'dummy', 305, 38, true],
];
const WORST_TRACKS: TrackRow[] = [
  ['Ø', 'worst-short', 1, 0, false],
  ['Pneumonoultramicroscopicsilicovolcanoconiosis_Remastered_Deluxe_Anniversary_Edition_2019_Take_47_Alternate_Mix.flac', 'worst-unbroken', 35_999, 1_000_000, true],
  ['🌊 Tide One', 'worst-emoji', 59, 1, false],
  ['ألف ليلة وليلة', 'worst-rtl', 2_460, 1_284, true],
  ['<script>alert(1)</script> &amp; **bold**', 'worst-markup', 61, 0, false],
];

const albumRows = scenario === 'empty' ? [] : scenario === 'worst' ? [...WORST_ALBUMS, ...ALBUM_ROWS] : ALBUM_ROWS;
const trackRows = scenario === 'empty' ? [] : scenario === 'worst' ? [...WORST_TRACKS, ...TRACK_ROWS] : TRACK_ROWS;

const FAVOURITE_ALBUMS = new Set(['blue', 'heaven', 'agaetis', 'eden', 'dummy', 'satchidananda', 'mhtrtc']);

export const ALBUMS: Album[] = albumRows.map(([id, title, artist, year, quality, genre]) => {
  const own = trackRows.filter((row) => row[1] === id);
  return {
    id, title, artist, artistId: slug(artist), year, quality, genre,
    coverId: hasCover(id) ? id : null,
    trackCount: own.length,
    durationSecs: own.reduce((sum, row) => sum + row[2], 0),
    favourite: FAVOURITE_ALBUMS.has(id),
  };
});
const albumById = new Map(ALBUMS.map((album) => [album.id, album]));

export const TRACKS: Track[] = trackRows.map(([title, albumId, durationSecs, playCount, favourite], i) => {
  const album = albumById.get(albumId)!;
  return {
    id: `t${i}`, title, durationSecs, playCount, favourite,
    artist: album.artist, artistId: album.artistId, album: album.title, albumId,
    coverId: album.coverId, year: album.year, quality: album.quality,
  };
});

function group<T>(names: (string | null)[], make: (name: string, id: string, albums: Album[]) => T): T[] {
  return [...new Set(names.filter((name): name is string => name !== null))].map((name) =>
    make(name, slug(name), []),
  );
}
export const ARTISTS: Artist[] = group(ALBUMS.map((a) => a.artist), (name, id) => {
  const albums = ALBUMS.filter((a) => a.artistId === id);
  return {
    id, name, albumCount: albums.length,
    trackCount: TRACKS.filter((t) => t.artistId === id).length,
    coverId: albums.find((a) => a.coverId)?.coverId ?? null,
  };
});
export const GENRES: Genre[] = group(ALBUMS.map((a) => a.genre), (name, id) => {
  const albums = ALBUMS.filter((a) => a.genre === name);
  return { id, name, albumCount: albums.length, trackCount: TRACKS.filter((t) => albums.some((a) => a.id === t.albumId)).length };
});

const PLAYLIST_ROWS: [string, number, number][] = [
  ['Evening rotation', 42, 10_260],
  ['シティポップ 夜のドライブ', 118, 27_900],
  ['Songs for cooking slowly on a Sunday with the windows open', 63, 14_520],
  ['Ambient for deep work', 207, 61_200],
  ['New this month', 31, 7_080],
];
export const PLAYLISTS: Playlist[] = (scenario === 'empty' ? [] : PLAYLIST_ROWS).map(([name, trackCount, durationSecs], i) => ({
  id: `p${i}`, name, trackCount, durationSecs,
}));

const pick = (ids: string[]) => ids.map((id) => albumById.get(id)).filter((a): a is Album => a !== undefined);
export const SHELVES = {
  'recently-added': () => (scenario === 'worst' ? ALBUMS.slice(0, 10) : pick(['lamp', 'idler', 'satchidananda', 'promises', 'knives', 'green', 'vespertine', 'melody', 'illinois', 'saw'])),
  'recently-played': () => pick(['heaven', 'blue', 'mhtrtc', 'mezzanine', 'eden', 'untrue', 'dots', 'dummy', 'kind', 'agaetis']),
  'favourite-albums': () => ALBUMS.filter((a) => a.favourite),
} as const;

/** The queue the transport starts with. Neighbouring tracks have clearly different covers. */
export const START_QUEUE = ['t0', 't1', 't2', 't3', 't4', 't5', 't6', 't8', 't14', 't15'];
