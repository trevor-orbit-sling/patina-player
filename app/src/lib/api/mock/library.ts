/**
 * The mock library: the design page's hand-written sample first (real covers, CJK and very long
 * titles), then a generated library that brings it to 8,000 albums and 100,000 tracks, so lists are
 * virtualised against a realistic size. Generation is deterministic (fixed seed): the same album is
 * at the same place on every launch, which is what lets a proof run be repeated.
 *
 * The generated part is not kind on purpose. Every so often an album has no year, no genre, no
 * quality or no cover, a CJK or emoji title, or a title far too long for its column.
 */
import type { Album, Artist, Genre, Id, ListFilter, Page, PageRequest, Playlist, SearchHit, SearchResults, Track } from '../types';
import { GENERATED_COVERS, hasCover } from './covers';
import { scenario } from './scenario';

export const TARGET_ALBUMS = 8_000;
export const TARGET_TRACKS = 100_000;

/** Case and diacritic insensitive, so "bjork" finds "Björk" and "agaetis" finds "Ágætis". */
export const norm = (text: string) => text.normalize('NFKD').replace(/[̀-ͯ]/g, '').toLowerCase();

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

/* Worst case (ui-craft S5.2.3): plausible extremes, at the very top of every list. `?mock=worst`. */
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
const FAVOURITE_ALBUMS = new Set(['blue', 'heaven', 'agaetis', 'eden', 'dummy', 'satchidananda', 'mhtrtc']);

const PLAYLIST_ROWS: [string, number][] = [
  ['Evening rotation', 42], ['シティポップ 夜のドライブ', 118], ['Songs for cooking slowly on a Sunday with the windows open', 63],
  ['Ambient for deep work', 207], ['New this month', 31],
];

/* ---------- Words for the generated part ---------- */
const ADJ = ['Quiet', 'Amber', 'Distant', 'Northern', 'Open', 'Silver', 'Slow', 'Soft', 'Still', 'Western', 'Hollow', 'Bright', 'Pale', 'Low', 'Hidden', 'Borrowed', 'Electric', 'Paper', 'Velvet', 'Winter', 'Summer', 'Second', 'Broken', 'Golden', 'Violet', 'Salt', 'Glass', 'Lunar', 'Early', 'Last', 'Small', 'Wild', 'Tidal', 'Copper', 'Midnight', 'Plain', 'Sunken', 'Faint', 'Warm', 'Other'];
const NOUN = ['Arc', 'Coast', 'Field', 'Garden', 'Harbour', 'Inlet', 'Line', 'Orchard', 'Signal', 'Valley', 'Room', 'River', 'Window', 'Engine', 'Mirror', 'Season', 'Letter', 'Station', 'Lantern', 'Atlas', 'Thread', 'Meadow', 'Weather', 'Machine', 'Shoreline', 'Echo', 'Parade', 'Ceremony', 'Hours', 'Motel', 'Archive', 'Satellite', 'Cathedral', 'Voltage', 'Daylight', 'Static', 'Harvest', 'Mountain', 'Postcard', 'Tape'];
const PLACE = ['Lisbon', 'Osaka', 'Reykjavík', 'Marrakesh', 'Hobart', 'Montréal', 'Tbilisi', 'São Paulo', 'Kraków', 'Wellington', 'Accra', 'Malmö', 'Valparaíso', 'Kyoto', 'Fremantle', 'Zürich', 'Lagos', 'Seoul', 'Tromsø', 'Bristol'];
const GIVEN = ['Ada', 'Mira', 'Juno', 'Tomas', 'Ines', 'Kofi', 'Linnea', 'Mateo', 'Noor', 'Oskar', 'Priya', 'Rafael', 'Saskia', 'Teo', 'Uma', 'Viktor', 'Wren', 'Yusuf', 'Zofia', 'Anouk', 'Bashir', 'Celeste', 'Dmitri', 'Elif', 'Finn', 'Greta', 'Hiro', 'Imani', 'Jonas', 'Keiko'];
const FAMILY = ['Vale', 'Chen', 'Okafor', 'Lindqvist', 'Moreau', 'Nakamura', 'Ferreira', 'Kowalczyk', 'Haddad', 'Sørensen', 'Abara', 'Petrov', 'Castellano', 'Ó Briain', 'Yamada', 'Brandt', 'Achterberg', 'Mwangi', 'Duarte', 'Hollis', 'Renard', 'Suzuki', 'Albrecht', 'Nwosu', 'Varga'];
const GROUP = ['Quartet', 'Ensemble', 'Union', 'Relay', 'Collective', 'Orchestra', 'Trio', 'Sound System', 'Choir', 'Assembly'];
const CJK_ARTISTS = ['細野晴臣', '大貫妙子', '芦川聡', '久石譲', '松任谷由実', '王菲', '陳綺貞', '椎名林檎', '이소라', '검정치마'];
const CJK_TITLES = ['風の谷', '水の中の八月', '銀河鉄道の夜', '静かな生活', '花鳥風月', '東京の空', '夏の終わりに', '青い影', '月光', '遠い町で', '봄날은 간다', '夜來香'];
const EMOJI_TITLES = ['🌙 Night Bus', 'Sunroom ☀️', '🎹 Études', 'Low Tide 🌊', '✨ B-Sides ✨'];
const LONG_TITLES = [
  'Music for Airports, Waiting Rooms, Lifts, Long Corridors and Other Places Where Nobody Is Really Listening (Expanded Edition)',
  'Live_at_the_Old_Customs_House_1974-11-03_Soundboard_Remaster_Second_Set_Complete',
  'Everything You Wanted to Say but Wrote Down on the Back of a Receipt Instead and Then Lost on the Train Home',
];
const GENRES = ['Ambient', 'Art pop', 'Dream pop', 'Folk', 'Jazz', 'Spiritual jazz', 'Trip hop', '環境音楽', 'Post-rock', 'Krautrock', 'Shoegaze', 'Downtempo', 'Modern classical', 'Minimalism', 'Bossa nova', 'Afrobeat', 'City pop', 'Dub', 'Techno', 'House', 'IDM', 'Chamber pop', 'Slowcore', 'Soul', 'Funk', 'Highlife', 'Tropicália', 'Fado', 'Flamenco', 'Electroacoustic', 'Drone', 'Indie rock', 'Synth-pop', 'New age', 'Free jazz', 'Hip hop', 'R&B', 'Singer-songwriter', 'Baroque', 'Experimental and field recordings from very small rooms'];
const QUALITIES = ['FLAC 16/44', 'FLAC 16/44', 'FLAC 16/44', 'FLAC 24/96', 'FLAC 24/48', 'MP3 320', 'MP3 V0', 'AAC 256', 'Opus 128', 'ALAC 16/44', 'FLAC 24/192', 'DSD64'];
const SUFFIX = ['', '', '', '', '', '', ' (Remastered)', ' (Deluxe Edition)', ' · Live', ', Vol. 2', ' (Original Soundtrack)', ' EP'];
const TRACK_SUFFIX = ['', '', '', '', '', '', '', '', ' (Reprise)', ' (Live)', ', Pt. 2', ' (Demo)', ' - Remastered', ' (Interlude)'];

function mulberry(seed: number) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

interface Library {
  albums: Album[];
  tracks: Track[];
  artists: Artist[];
  genres: Genre[];
  playlists: Playlist[];
  /** Track indexes per album, in album order. */
  albumTracks: Map<Id, number[]>;
  albumIndex: Map<Id, number>;
  /** Track indexes per playlist, in playlist order. */
  playlistTracks: Map<Id, Int32Array>;
  genreIdByName: Map<string, Id>;
}

function build(): Library {
  const empty = scenario === 'empty';
  const random = mulberry(0x9a71a);
  const pick = <T,>(list: T[]) => list[Math.floor(random() * list.length)];

  const albums: Album[] = [];
  const tracks: Track[] = [];
  const albumTracks = new Map<Id, number[]>();
  const artistIds = new Map<string, Id>();
  const artistId = (name: string) => {
    let id = artistIds.get(name);
    if (!id) artistIds.set(name, (id = `ar${artistIds.size}`));
    return id;
  };
  const addAlbum = ([id, title, artist, year, quality, genre]: AlbumRow, coverId: Id | null, favourite: boolean) => {
    albums.push({ id, title, artist, artistId: artistId(artist), year, quality, genre, coverId, favourite, trackCount: 0, durationSecs: 0 });
    albumTracks.set(id, []);
    return albums[albums.length - 1];
  };
  const addTrack = (album: Album, title: string, durationSecs: number, playCount: number, favourite: boolean) => {
    const own = albumTracks.get(album.id)!;
    own.push(tracks.length);
    album.trackCount++;
    album.durationSecs += durationSecs;
    tracks.push({
      id: `t${tracks.length}`, title, durationSecs, playCount, favourite,
      artist: album.artist, artistId: album.artistId, album: album.title, albumId: album.id,
      coverId: album.coverId, year: album.year, quality: album.quality, trackNumber: own.length, discNumber: 1,
    });
  };

  if (!empty) {
    /* 1. The hand-written sample. Track ids t0 to t22 stay what they were: the start queue names them. */
    const sample = scenario === 'worst' ? [...WORST_ALBUMS, ...ALBUM_ROWS] : ALBUM_ROWS;
    const byId = new Map(sample.map((row) => [row[0], addAlbum(row, hasCover(row[0]) ? row[0] : null, FAVOURITE_ALBUMS.has(row[0]))]));
    for (const [title, albumId, secs, plays, favourite] of TRACK_ROWS) addTrack(byId.get(albumId)!, title, secs, plays, favourite);
    if (scenario === 'worst') for (const [title, albumId, secs, plays, favourite] of WORST_TRACKS) addTrack(byId.get(albumId)!, title, secs, plays, favourite);

    /* 2. Artists for the generated part: a long tail, so a few artists have many albums. */
    const names = new Set<string>(albums.map((album) => album.artist));
    const pool: string[] = [...CJK_ARTISTS];
    CJK_ARTISTS.forEach((name) => names.add(name));
    while (pool.length < 1_400) {
      const roll = random();
      const name = roll < 0.55 ? `${pick(GIVEN)} ${pick(FAMILY)}`
        : roll < 0.75 ? `The ${pick(ADJ)} ${pick(NOUN)}s`
        : roll < 0.9 ? `${pick(ADJ)} ${pick(NOUN)} ${pick(GROUP)}`
        : roll < 0.97 ? `${pick(GIVEN)} ${pick(FAMILY)} & ${pick(GIVEN)} ${pick(FAMILY)}`
        : `${pick(GIVEN)} ${pick(FAMILY)}, ${pick(GIVEN)} ${pick(FAMILY)} & The ${pick(PLACE)} ${pick(ADJ)} ${pick(NOUN)} ${pick(GROUP)}`;
      if (!names.has(name)) { names.add(name); pool.push(name); }
    }

    /* 3. Albums, each with 8 to 17 tracks, then a deterministic nudge to land on the exact totals. */
    const wanted = TARGET_ALBUMS - ALBUM_ROWS.length;
    const sizes = Array.from({ length: wanted }, () => 8 + Math.floor(random() * 10));
    let diff = TARGET_TRACKS - TRACK_ROWS.length - sizes.reduce((sum, n) => sum + n, 0);
    for (let i = 0; diff !== 0; i = (i + 1) % wanted) {
      if (diff > 0 && sizes[i] < 24) { sizes[i]++; diff--; } else if (diff < 0 && sizes[i] > 4) { sizes[i]--; diff++; }
    }
    for (let n = 0; n < wanted; n++) {
      const artist = pool[Math.floor(random() ** 2.2 * pool.length)];
      const shape = random();
      let title = shape < 0.4 ? `${pick(ADJ)} ${pick(NOUN)}` : shape < 0.6 ? `The ${pick(ADJ)} ${pick(NOUN)}` : shape < 0.75 ? `${pick(NOUN)}s of ${pick(PLACE)}`
        : shape < 0.87 ? `${pick(NOUN)} and ${pick(NOUN)}` : shape < 0.95 ? `${pick(PLACE)}, ${pick(ADJ)}` : pick(NOUN);
      title += pick(SUFFIX);
      if (n % 97 === 5) title = pick(CJK_TITLES);
      else if (n % 211 === 17) title = pick(EMOJI_TITLES);
      else if (n % 331 === 40) title = pick(LONG_TITLES);
      const album = addAlbum([
        `a${n}`, title, artist,
        n % 37 === 9 ? null : 1958 + Math.floor(random() * 68),
        n % 29 === 3 ? null : pick(QUALITIES),
        n % 41 === 11 ? null : GENRES[Math.floor(random() ** 1.6 * GENRES.length)],
      ], n % 13 === 7 ? null : GENERATED_COVERS[Math.floor(random() * GENERATED_COVERS.length)], random() < 0.04);
      for (let k = 0; k < sizes[n]; k++) {
        const kind = random();
        let name = kind < 0.45 ? `${pick(ADJ)} ${pick(NOUN)}` : kind < 0.7 ? pick(NOUN) : kind < 0.85 ? `${pick(NOUN)} in ${pick(PLACE)}` : kind < 0.95 ? `The ${pick(NOUN)}` : pick(PLACE);
        name += pick(TRACK_SUFFIX);
        if ((n * 31 + k) % 389 === 1) name = pick(CJK_TITLES);
        else if ((n * 31 + k) % 977 === 3) name = `${pick(LONG_TITLES)} (Take ${k + 1})`;
        const long = random() < 0.02;
        addTrack(album, name, long ? 600 + Math.floor(random() * 1_500) : 95 + Math.floor(random() * 330), Math.floor(random() ** 3 * 240), random() < 0.03);
      }
    }
  }

  const artists: Artist[] = [...artistIds].map(([name, id]) => ({ id, name, albumCount: 0, trackCount: 0, coverId: null }));
  const artistById = new Map(artists.map((artist) => [artist.id, artist]));
  const genreIdByName = new Map<string, Id>();
  const genres: Genre[] = [];
  const albumIndex = new Map<Id, number>();
  albums.forEach((album, index) => {
    albumIndex.set(album.id, index);
    const artist = artistById.get(album.artistId)!;
    artist.albumCount++;
    artist.trackCount += album.trackCount;
    artist.coverId ??= album.coverId;
    if (album.genre === null) return;
    let id = genreIdByName.get(album.genre);
    if (!id) { genreIdByName.set(album.genre, (id = `g${genres.length}`)); genres.push({ id, name: album.genre, albumCount: 0, trackCount: 0 }); }
    const genre = genres[Number(id.slice(1))];
    genre.albumCount++;
    genre.trackCount += album.trackCount;
  });

  const playlists: Playlist[] = [];
  const playlistTracks = new Map<Id, Int32Array>();
  if (!empty) {
    const rows = [...PLAYLIST_ROWS];
    while (rows.length < 60) rows.push([`${pick(ADJ)} ${pick(NOUN).toLowerCase()} ${pick(['mix', 'rotation', 'for the drive', 'at night', 'mornings', 'radio'])}`, 12 + Math.floor(random() ** 2 * 900)]);
    rows.forEach(([name, size], i) => {
      const picks = Int32Array.from({ length: Math.min(size, tracks.length) }, () => Math.floor(random() * tracks.length));
      playlistTracks.set(`p${i}`, picks);
      playlists.push({ id: `p${i}`, name, trackCount: picks.length, durationSecs: picks.reduce((sum, at) => sum + tracks[at].durationSecs, 0) });
    });
  }
  return { albums, tracks, artists, genres, playlists, albumTracks, albumIndex, playlistTracks, genreIdByName };
}

let built: Library | undefined;
/** Built on first use, about a tenth of a second, so start-up does not wait for it. */
export const lib = () => (built ??= build());

export const trackAt = (id: Id): Track | undefined => (/^t\d+$/.test(id) ? lib().tracks[Number(id.slice(1))] : undefined);

/* ---------- Sorted, filtered views. Index arrays are cached: a fling asks for the same view page after page. ---------- */

type Read<T> = (item: T) => string | number | null;
const views = new Map<string, Int32Array>();
function remember(key: string, make: () => Int32Array): Int32Array {
  let view = views.get(key);
  if (!view) {
    if (views.size >= 24) views.delete(views.keys().next().value!);
    views.set(key, (view = make()));
  }
  return view;
}

/** Unknown values sort last in both directions. Text compares on its normalised form. */
function order<T>(kind: string, all: T[], sort: PageRequest['sort'], read: Read<T> | undefined): Int32Array {
  if (!sort || !read) return remember(`${kind}|natural`, () => Int32Array.from(all, (_, i) => i));
  return remember(`${kind}|${sort.key}|${sort.descending}`, () => {
    const keys = all.map((item) => { const value = read(item); return typeof value === 'string' ? norm(value) : value; });
    const direction = sort.descending ? -1 : 1;
    return Int32Array.from(all, (_, i) => i).sort((a, b) => {
      const [x, y] = [keys[a], keys[b]];
      if (x === y) return a - b;
      if (x === null) return 1;
      if (y === null) return -1;
      return x < y ? -direction : direction;
    });
  });
}

const LOSSLESS = /^(FLAC|ALAC|DSD|WAV|APE)/;
const haystacks = new Map<string, string[]>();
function haystack<T>(kind: string, all: T[], text: (item: T) => string): string[] {
  let stack = haystacks.get(kind);
  if (!stack) haystacks.set(kind, (stack = all.map((item) => norm(text(item)))));
  return stack;
}

function view<T>(kind: string, all: T[], request: PageRequest | undefined, read: Read<T> | undefined, text: (item: T) => string, keep: (item: T, filter: ListFilter) => boolean, base?: Int32Array): Int32Array {
  const filter = request?.filter;
  const sorted = base ?? order(kind, all, request?.sort, read);
  const active = filter && Object.values(filter).some((value) => value !== undefined && value !== '' && value !== false);
  if (!active) return sorted;
  const sortKey = base ? 'own' : request?.sort ? `${request.sort.key}|${request.sort.descending}` : 'natural';
  return remember(`${kind}|${sortKey}|${JSON.stringify(filter)}`, () => {
    const needle = filter.text ? norm(filter.text.trim()) : '';
    const stack = needle ? haystack(kind, all, text) : null;
    return sorted.filter((at) => (!stack || stack[at].includes(needle)) && keep(all[at], filter));
  });
}

function page<T>(all: T[], indexes: Int32Array, request: PageRequest = {}): Page<T> {
  const offset = Math.max(0, request.offset ?? 0);
  const end = Math.min(indexes.length, offset + (request.limit ?? indexes.length));
  const items: T[] = [];
  for (let i = offset; i < end; i++) items.push(all[indexes[i]]);
  return { items, offset, total: indexes.length };
}

const lossless = (quality: string | null) => LOSSLESS.test(quality ?? '');

function albumView(request?: PageRequest): Int32Array {
  const { albums, genres } = lib();
  const genreName = request?.filter?.genreId ? genres.find((genre) => genre.id === request.filter!.genreId)?.name ?? '\0' : null;
  /* The library is stored newest first, so "recently added, descending" is its natural order. */
  const sort = request?.sort?.key === 'recently-added' && request.sort.descending ? undefined : request?.sort;
  return view('albums', albums, { ...request, sort },
    sort?.key === 'recently-added' ? (album) => -lib().albumIndex.get(album.id)! : (album) => album[sort?.key as 'title' | 'artist' | 'year'],
    (album) => `${album.title} ${album.artist} ${album.year ?? ''} ${album.genre ?? ''}`,
    (album, filter) => (!filter.favourite || album.favourite) && (!filter.lossless || lossless(album.quality))
      && (genreName === null || album.genre === genreName) && (!filter.artistId || album.artistId === filter.artistId));
}

function trackView(request?: PageRequest): Int32Array {
  const { tracks, albums, albumIndex, playlistTracks, genres } = lib();
  const filter = request?.filter;
  const genreName = filter?.genreId ? genres.find((genre) => genre.id === filter.genreId)?.name ?? '\0' : null;
  /* A playlist is its own order (and may hold a track twice) unless the request sorts it. */
  const base = filter?.playlistId && !request?.sort ? playlistTracks.get(filter.playlistId) ?? new Int32Array() : undefined;
  const inPlaylist = filter?.playlistId && request?.sort ? new Set(playlistTracks.get(filter.playlistId) ?? []) : null;
  return view(base ? `tracks@${filter!.playlistId}` : 'tracks', tracks, request, (track) => track[request?.sort?.key as keyof Track] as string | number | null,
    (track) => `${track.title} ${track.artist} ${track.album}`,
    (track, f) => (!f.favourite || track.favourite) && (!f.lossless || lossless(track.quality)) && (!f.artistId || track.artistId === f.artistId)
      && (!f.albumId || track.albumId === f.albumId) && (genreName === null || albums[albumIndex.get(track.albumId)!].genre === genreName)
      && (!inPlaylist || inPlaylist.has(Number(track.id.slice(1)))), base);
}

const named = <T extends { name: string }>(kind: string, all: T[], request: PageRequest | undefined) =>
  page(all, view(kind, all, request ?? {}, (item) => item[(request?.sort?.key ?? 'name') as keyof T] as string | number, (item) => item.name, () => true), request);

export const queries = {
  albums: (request?: PageRequest) => page(lib().albums, albumView(request), request),
  tracks: (request?: PageRequest) => page(lib().tracks, trackView(request), request),
  trackIds: (request?: PageRequest): Id[] => page(lib().tracks, trackView(request), request).items.map((track) => track.id),
  /** The whole filtered, sorted list as track indexes. For the mock player only. */
  trackOrder: (request?: PageRequest) => trackView(request),
  artists: (request?: PageRequest) => named('artists', lib().artists, request?.sort ? request : { ...request, sort: { key: 'name', descending: false } }),
  genres: (request?: PageRequest) => named('genres', lib().genres, request?.sort ? request : { ...request, sort: { key: 'name', descending: false } }),
  playlists: (request?: PageRequest) => named('playlists', lib().playlists, request),
};

/* ---------- Search (Jump). A linear scan of normalised text: about 5 ms over 100,000 titles. ---------- */

/** One typo away: a swapped pair, a wrong, missing or extra letter. Linear, no table. */
function within1(a: string, b: string): boolean {
  if (Math.abs(a.length - b.length) > 1) return false;
  let i = 0;
  while (i < a.length && i < b.length && a[i] === b[i]) i++;
  if (i === a.length && i === b.length) return true;
  const rest = (x: number, y: number) => a.slice(i + x) === b.slice(i + y);
  return rest(1, 1) || rest(1, 0) || rest(0, 1) || (a[i] === b[i + 1] && a[i + 1] === b[i] && rest(2, 2));
}

/** 4 exact, 3 starts with, 2 a word starts with, 1 contains, 0.5 one typo from a word, 0 no match. */
function score(text: string, q: string, fuzzy: boolean): number {
  const at = text.indexOf(q);
  if (at >= 0) return text.length === q.length ? 4 : at === 0 ? 3 : /[\s\-,.(&]/.test(text[at - 1]) ? 2 : 1;
  if (!fuzzy) return 0;
  for (const word of text.split(' ')) if (within1(q, word) || (word.length > q.length && within1(q, word.slice(0, q.length)))) return 0.5;
  return 0;
}

function best<T>(all: T[], texts: string[], q: string, limit: number, fuzzy: boolean, weight: (item: T) => number): { item: T; score: number }[] {
  const top: { item: T; score: number }[] = [];
  for (let i = 0; i < texts.length; i++) {
    const base = score(texts[i], q, fuzzy);
    if (!base) continue;
    const total = base + Math.min(0.4, weight(all[i]) / 1_000);
    if (top.length === limit && total <= top[limit - 1].score) continue;
    let at = top.length;
    while (at > 0 && top[at - 1].score < total) at--;
    top.splice(at, 0, { item: all[i], score: total });
    if (top.length > limit) top.pop();
  }
  return top;
}

export function search(query: string, limit = 5): SearchResults {
  const q = norm(query.trim());
  const none: SearchResults = { query, artists: [], albums: [], tracks: [], playlists: [], genres: [], top: null };
  if (!q) return none;
  const { artists, albums, tracks, playlists, genres } = lib();
  const run = (fuzzy: boolean) => ({
    artists: best(artists, haystack('s:artists', artists, (a) => a.name), q, limit, fuzzy, (a) => a.trackCount),
    albums: best(albums, haystack('s:albums', albums, (a) => a.title), q, limit, fuzzy, (a) => (a.favourite ? 100 : 0)),
    tracks: best(tracks, haystack('s:tracks', tracks, (t) => t.title), q, limit, fuzzy, (t) => t.playCount),
    playlists: best(playlists, haystack('s:playlists', playlists, (p) => p.name), q, limit, fuzzy, () => 0),
    genres: best(genres, haystack('s:genres', genres, (g) => g.name), q, limit, fuzzy, (g) => g.albumCount),
  });
  let found = run(false);
  /* Typo tolerance only when the exact scan found nothing, and only once there is enough to go on. */
  if (q.length >= 4 && Object.values(found).every((group) => group.length === 0)) found = run(true);
  /* On a tie the broader thing wins: an artist before their self-titled album before its title track. */
  const kinds = [['artist', found.artists, 0.04], ['album', found.albums, 0.03], ['track', found.tracks, 0.02], ['playlist', found.playlists, 0.01], ['genre', found.genres, 0]] as const;
  let top: SearchHit | null = null;
  let topScore = 0;
  for (const [kind, group, bonus] of kinds) {
    if (group[0] && group[0].score + bonus > topScore) { topScore = group[0].score + bonus; top = { kind, item: group[0].item } as SearchHit; }
  }
  const items = <T,>(group: { item: T }[]) => group.map((hit) => hit.item);
  return { query, artists: items(found.artists), albums: items(found.albums), tracks: items(found.tracks), playlists: items(found.playlists), genres: items(found.genres), top };
}

/* ---------- Home ---------- */
export function shelves() {
  const { albums, albumIndex } = lib();
  if (!albums.length) return [];
  const pick = (ids: string[]) => ids.map((id) => albums[albumIndex.get(id) ?? -1]).filter((album): album is Album => album !== undefined);
  const spread = (start: number, step: number) => Array.from({ length: 12 }, (_, i) => albums[(start + i * step) % albums.length]);
  return [
    { id: 'recently-added' as const, albums: scenario === 'worst' ? albums.slice(0, 12) : [...pick(['lamp', 'idler', 'satchidananda', 'promises', 'knives', 'green', 'vespertine', 'melody', 'illinois', 'saw']), ...albums.slice(22, 26)] },
    { id: 'recently-played' as const, albums: [...pick(['heaven', 'blue', 'mhtrtc', 'mezzanine', 'eden', 'untrue', 'dots', 'dummy', 'kind', 'agaetis']), ...albums.slice(40, 43)] },
    { id: 'favourite-albums' as const, albums: albums.filter((album) => album.favourite).slice(0, 14) },
    { id: 'random' as const, albums: spread(977, 613) },
  ].filter((shelf) => shelf.albums.length > 0);
}

/** The queue the transport starts with. Neighbouring tracks have clearly different covers. */
export const START_QUEUE = ['t0', 't1', 't2', 't3', 't4', 't5', 't6', 't8', 't14', 't15'];
