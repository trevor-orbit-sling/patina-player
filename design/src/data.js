/* Specimen library for the master UI page. Realistic metadata, including CJK and very long titles.
   `hue` and `pat` drive the generated cover tile. `seed` says which precomputed scheme stands in for
   "the colour the Rust engine extracted from this cover". */
const ALBUMS = [
  { id: 'satchidananda', title: 'Journey in Satchidananda', artist: 'Alice Coltrane', year: 1971, hue: 55, pat: 'sun', seed: 'warm', q: 'FLAC 24/96' },
  { id: 'blue', title: 'Blue', artist: 'Joni Mitchell', year: 1971, hue: 245, pat: 'dusk', seed: 'cool', q: 'FLAC 24/192' },
  { id: 'green', title: 'GREEN', artist: '吉村弘', year: 1986, hue: 172, pat: 'horizon', seed: 'verdigris', q: 'FLAC 16/44' },
  { id: 'heaven', title: 'Heaven or Las Vegas', artist: 'Cocteau Twins', year: 1990, hue: 2, pat: 'arc', seed: 'rose', q: 'FLAC 16/44' },
  { id: 'lamp', title: 'ランプ幻想', artist: 'Lamp', year: 2008, hue: 95, pat: 'split', seed: 'warm', q: 'FLAC 16/44' },
  { id: 'idler', title: 'The Idler Wheel Is Wiser Than the Driver of the Screw and Whipping Cords Will Serve You More Than Ropes Will Ever Do', artist: 'Fiona Apple', year: 2012, hue: 28, pat: 'rings', seed: 'warm', q: 'FLAC 24/96' },
  { id: 'illinois', title: 'Illinois', artist: 'Sufjan Stevens', year: 2005, hue: 225, pat: 'tiles', seed: 'cool', q: 'MP3 320' },
  { id: 'mhtrtc', title: 'Music Has the Right to Children', artist: 'Boards of Canada', year: 1998, hue: 195, pat: 'dusk', seed: 'verdigris', q: 'FLAC 16/44' },
  { id: 'promises', title: 'Promises', artist: 'Floating Points, Pharoah Sanders & The London Symphony Orchestra', year: 2021, hue: 320, pat: 'bars', seed: 'rose', q: 'FLAC 24/96' },
  { id: 'vespertine', title: 'Vespertine', artist: 'Björk', year: 2001, hue: 265, pat: 'sun', seed: 'cool', q: 'FLAC 16/44' },
  { id: 'agaetis', title: 'Ágætis byrjun', artist: 'Sigur Rós', year: 1999, hue: 215, pat: 'arc', seed: 'cool', q: 'FLAC 16/44' },
  { id: 'eden', title: 'Spirit of Eden', artist: 'Talk Talk', year: 1988, hue: 140, pat: 'rings', seed: 'verdigris', q: 'FLAC 24/96' },
  { id: 'dots', title: 'Dots and Loops', artist: 'Stereolab', year: 1997, hue: 75, pat: 'tiles', seed: 'warm', q: 'FLAC 16/44' },
  { id: 'knives', title: '千のナイフ', artist: '坂本龍一', year: 1978, hue: 15, pat: 'bars', seed: 'rose', q: 'FLAC 24/96' },
  { id: 'plantasia', title: "Mother Earth's Plantasia", artist: 'Mort Garson', year: 1976, hue: 125, pat: 'split', seed: 'verdigris', q: 'FLAC 16/44' },
  { id: 'untrue', title: 'Untrue', artist: 'Burial', year: 2007, hue: 255, pat: 'horizon', seed: 'cool', q: 'FLAC 16/44' },
  { id: 'mezzanine', title: 'Mezzanine', artist: 'Massive Attack', year: 1998, hue: 40, pat: 'dusk', seed: 'warm', q: 'FLAC 16/44' },
  { id: 'melody', title: 'All Melody', artist: 'Nils Frahm', year: 2018, hue: 185, pat: 'sun', seed: 'verdigris', q: 'FLAC 24/96' },
  { id: 'nothing', title: 'And Then Nothing Turned Itself Inside-Out', artist: 'Yo La Tengo', year: 2000, hue: 290, pat: 'split', seed: 'rose', q: 'FLAC 16/44' },
  { id: 'dummy', title: 'Dummy', artist: 'Portishead', year: 1994, hue: 235, pat: 'rings', seed: 'cool', q: 'FLAC 16/44' },
  { id: 'saw', title: 'Selected Ambient Works 85–92', artist: 'Aphex Twin', year: 1992, hue: 60, pat: 'arc', seed: 'warm', q: 'FLAC 16/44' },
  { id: 'kind', title: 'Kind of Blue', artist: 'Miles Davis', year: 1959, hue: 250, pat: 'bars', seed: 'cool', q: 'FLAC 24/192' },
];
const A = Object.fromEntries(ALBUMS.map((a) => [a.id, a]));

/* [title, album id, seconds, plays, favourite] */
const TRACKS = [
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
].map(([title, album, secs, plays, fav], i) => ({ id: 't' + i, title, album: A[album], artist: A[album].artist, secs, plays, fav }));

/* The queue the transport is playing from. Four covers, so four cover-derived schemes. */
const QUEUE = [0, 1, 2, 3, 4, 5, 6, 8, 14, 15].map((i) => TRACKS[i]);

const PLAYLISTS = [
  { name: 'Evening rotation', count: 42 },
  { name: 'シティポップ 夜のドライブ', count: 118 },
  { name: 'Songs for cooking slowly on a Sunday with the windows open', count: 63 },
  { name: 'Ambient for deep work', count: 207 },
  { name: 'New this month', count: 31 },
];
const ARTISTS = [...new Set(ALBUMS.map((a) => a.artist))];
const GENRES = ['Ambient', 'Art pop', 'Dream pop', 'Spiritual jazz', 'Trip hop', '環境音楽'];
const ACTIONS = [
  { name: 'Shuffle all', icon: 'shuffle', keys: '' },
  { name: 'Toggle dark mode', icon: 'moon', keys: '' },
  { name: 'Show queue', icon: 'list-music', keys: 'Ctrl Q' },
  { name: 'Open settings: Appearance', icon: 'palette', keys: '' },
  { name: 'Open settings: Equaliser', icon: 'sliders-horizontal', keys: '' },
  { name: 'Sync library now', icon: 'refresh-cw', keys: 'F5' },
];
