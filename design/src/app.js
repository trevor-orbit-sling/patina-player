/* Master UI page behaviour. Stand-ins for what Rust owns in the app: the colour engine (precomputed
   schemes), the library (data.js) and search ranking. The markup and classes are the part to copy. */

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const icon = (n, cls = '') => `<svg class="pp-icon ${cls}" aria-hidden="true"><use href="#i-${n}"/></svg>`;
const fmt = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
const coverVars = (a) => `--c1:oklch(0.7 0.13 ${a.hue});--c2:oklch(0.4 0.11 ${(a.hue + 38) % 360});--c3:oklch(0.92 0.06 ${(a.hue + 330) % 360})`;
/* decorative = sits next to the title it illustrates, so it is hidden from screen readers */
const cover = (a, cls = '', decorative = true) =>
  `<span class="pp-cover pp-cover--${a.pat} ${cls}" style="${coverVars(a)}" ${decorative ? 'aria-hidden="true"' : `role="img" aria-label="Cover of ${esc(a.title)}"`}></span>`;
const kbd = (keys) => `<span class="pp-keys">${keys.split(' ').map((k) => `<kbd class="pp-kbd">${k}</kbd>`).join('')}</span>`;
let uid = 0;

/* ------------------------------------------------------------------ theme: the engine stand-in */
const S = JSON.parse($('#pp-schemes').textContent);
const DEFAULTS = { themeMode: 'dark', source: 'custom', seed: 'verdigris', style: 'TonalSpot', contrast: 2, np: 'disabled', ignoreSurfaces: false, instant: false, radius: 1, font: 'system' };
const state = { ...DEFAULTS, restoreQueue: true, followCover: true, chrome: 'gnome', track: 0, playing: false, pos: 0.38, customSeed: 'verdigris' };
const FONTS = { system: null, noto: '"Noto Sans", "Noto Sans CJK JP", sans-serif', mono: 'var(--pp-font-mono)' };
const darkQuery = matchMedia('(prefers-color-scheme: dark)');
const reduceQuery = matchMedia('(prefers-reduced-motion: reduce)');

function mode() {
  if (state.themeMode === 'system-ld') return darkQuery.matches ? 'dark' : 'light';
  if (state.themeMode === 'system-lb') return darkQuery.matches ? 'black' : 'light';
  return state.themeMode;
}
function scheme(seed, style, contrast, m) {
  const hex = S.schemes[`${seed}|${style}|${contrast}|${m === 'light' ? 'light' : 'dark'}`];
  const out = {};
  S.roles.forEach((r, i) => (out[r] = hex.slice(i * 6, i * 6 + 6)));
  if (m === 'black') Object.assign(out, S.black);
  return out;
}
function activeScheme() {
  const m = mode();
  const base = scheme(state.seed, state.style, state.contrast, m);
  if (state.np === 'disabled') return base;
  const style = { material: state.style, theme: 'Neutral', dominant: 'Fidelity', vibrant: 'Vibrant' }[state.np];
  const sc = scheme(QUEUE[state.track].album.seed, style, state.contrast, m);
  if (state.ignoreSurfaces) for (const r of S.roles) if (/surface|background|outline/.test(r) && !/inverse|tint/.test(r)) sc[r] = base[r];
  return sc;
}
function registerRoles() {
  if (!window.CSS || !CSS.registerProperty) return;
  for (const r of S.roles) {
    try { CSS.registerProperty({ name: `--md-sys-color-${r}`, syntax: '<color>', inherits: true, initialValue: 'transparent' }); } catch (e) { /* already registered */ }
  }
}
function applyTheme() {
  const root = document.documentElement, sc = activeScheme();
  const animate = !state.instant && !reduceQuery.matches && root.dataset.ppReady;
  root.style.transition = animate ? S.roles.map((r) => `--md-sys-color-${r} var(--pp-dur-theme) ease`).join(',') : 'none';
  root.dataset.ppMode = mode();
  root.dataset.ppChrome = state.chrome;
  for (const r of S.roles) root.style.setProperty(`--md-sys-color-${r}`, `#${sc[r]}`);
  root.style.setProperty('--pp-shape-scale', state.radius);
  if (FONTS[state.font]) root.style.setProperty('--pp-font-ui', FONTS[state.font]); else root.style.removeProperty('--pp-font-ui');
  root.dataset.ppReady = '1';
  syncControls();
  renderChecks(sc);
  writeUrl();
}

/* WCAG contrast, for the "contrast checked for every palette variant" promise */
const lum = (hex) => {
  const c = [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
};
const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
const CHECKS = [
  ['Text on surface', 'on-surface', 'surface', 4.5],
  ['Secondary text on panels', 'on-surface-variant', 'surface-container-high', 4.5],
  ['Primary button label', 'on-primary', 'primary', 4.5],
  ['Selected row text', 'on-secondary-container', 'secondary-container', 4.5],
  ['Accent and focus ring', 'primary', 'surface', 3],
  ['Chip outline', 'outline', 'surface', 3],
];
function renderChecks(sc) {
  const html = CHECKS.map(([label, fg, bg, min]) => {
    const r = ratio(sc[fg], sc[bg]), ok = r >= min;
    return `<div class="pp-check"><span>${label}</span><span class="pp-check__ratio">${r.toFixed(1)}:1</span>
      <span class="pp-check__badge ${ok ? '' : 'is-fail'}">${icon(ok ? 'check' : 'triangle-alert')}${ok ? (min === 3 ? '3:1' : 'AA') : 'Fails'}</span></div>`;
  }).join('');
  $$('[data-checks]').forEach((el) => (el.innerHTML = html));
}

/* ------------------------------------------------------------------ controls <-> state */
function presetValue() { return state.np === 'disabled' ? state.seed : QUEUE[state.track].album.seed; }
function setState(key, val) {
  if (key === 'preset') {
    if (S.seeds[val].kind === 'cover') { state.np = 'material'; setTrack(QUEUE.findIndex((t) => t.album.seed === val), false); }
    else { state.np = 'disabled'; state.seed = state.customSeed = val; state.source = 'custom'; }
  } else if (key === 'source') {
    state.source = val; state.seed = val === 'system' ? 'system' : state.customSeed;
  } else if (key === 'seed') {
    state.seed = state.customSeed = val; state.source = 'custom';
  } else if (key === 'contrast') state.contrast = Number(val);
  else state[key] = val;
  applyTheme();
}
function syncControls() {
  $$('[data-set]').forEach((el) => {
    const key = el.dataset.set, cur = key === 'preset' ? presetValue() : String(state[key]);
    const on = cur === el.dataset.val;
    el.setAttribute('aria-checked', on);
  });
  $$('[role="radiogroup"]').forEach((g) => {
    const opts = $$('[role="radio"]', g), on = opts.find((o) => o.getAttribute('aria-checked') === 'true') || opts.find((o) => o.getAttribute('aria-disabled') !== 'true');
    opts.forEach((o) => (o.tabIndex = o === on ? 0 : -1));
  });
  $$('[data-toggle]').forEach((el) => el.setAttribute('aria-checked', Boolean(state[el.dataset.toggle])));
  $$('[data-range="radius"]').forEach((el) => { el.value = state.radius; fillRange(el); });
  $$('[data-select="font"]').forEach((el) => (el.value = state.font));
  $$('[data-seed-row]').forEach((el) => el.toggleAttribute('data-off', state.source !== 'custom'));
}
function fillRange(el) { el.style.setProperty('--pp-fill', `${((el.value - el.min) / (el.max - el.min)) * 100}%`); }
function writeUrl() {
  const p = new URLSearchParams(location.search);
  p.set('mode', state.themeMode); p.set('colour', presetValue());
  for (const k of ['style', 'contrast', 'chrome']) p.set(k, state[k]);
  history.replaceState(null, '', `${location.pathname}?${p}${location.hash}`);
}
function readUrl() {
  const p = new URLSearchParams(location.search);
  if (p.get('mode')) state.themeMode = p.get('mode');
  if (S.styles.includes(p.get('style'))) state.style = p.get('style');
  if (p.get('contrast')) state.contrast = Math.min(4, Math.max(0, Number(p.get('contrast')) || 0));
  if (['gnome', 'kde', 'integrated'].includes(p.get('chrome'))) state.chrome = p.get('chrome');
  const colour = p.get('colour');
  if (S.seeds[colour]) {
    if (S.seeds[colour].kind === 'cover') { state.np = 'material'; state.track = QUEUE.findIndex((t) => t.album.seed === colour); }
    else { state.seed = state.customSeed = colour; state.source = colour === 'system' ? 'system' : 'custom'; }
  }
  if (p.get('only')) {
    document.documentElement.dataset.only = p.get('only');
    $$('.mp-section').forEach((el) => (el.hidden = el.dataset.section !== p.get('only')));
  }
}

/* ------------------------------------------------------------------ waveform */
const hash = (s) => { let h = 2166136261; for (const ch of s) h = Math.imul(h ^ ch.codePointAt(0), 16777619); return h >>> 0; };
const peakCache = new Map();
function peaks(track) {
  if (peakCache.has(track.id)) return peakCache.get(track.id);
  let a = hash(track.title);
  const rnd = () => { a |= 0; a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  const n = 480, out = [], f1 = 2 + rnd() * 3, f2 = 7 + rnd() * 9, ph = rnd() * 6;
  for (let i = 0; i < n; i++) {
    const x = i / n, env = Math.min(1, x * 14, (1 - x) * 9);
    const body = 0.42 + 0.26 * Math.sin(x * Math.PI * f1 + ph) + 0.14 * Math.sin(x * Math.PI * f2);
    out.push(Math.max(0.06, Math.min(1, env * (body + (rnd() - 0.5) * 0.5))));
  }
  peakCache.set(track.id, out);
  return out;
}
function drawWave(el) {
  const w = Math.round(el.clientWidth); if (!w) return;
  const xl = el.classList.contains('pp-wave--xl'), bar = xl ? 3 : 2, step = bar + 2, n = Math.floor(w / step), p = peaks(QUEUE[state.track]);
  let rects = '';
  for (let i = 0; i < n; i++) {
    const from = Math.floor((i / n) * p.length), to = Math.max(from + 1, Math.floor(((i + 1) / n) * p.length));
    const h = Math.max(4, Math.max(...p.slice(from, to)) * 100);
    rects += `<rect x="${i * step}" y="${(50 - h / 2).toFixed(1)}" width="${bar}" height="${h.toFixed(1)}"/>`;
  }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} 100" preserveAspectRatio="none">${rects}</svg>`;
  el.style.setProperty('--pp-wave-mask', `url("data:image/svg+xml,${encodeURIComponent(svg)}")`);
}
const waveObserver = new ResizeObserver((entries) => entries.forEach((e) => drawWave(e.target)));
function wave(cls = '') {
  return `<div class="pp-wave ${cls}" role="slider" tabindex="0" aria-label="Seek" aria-valuemin="0" aria-valuemax="100" data-wave>
    <div class="pp-wave__bars"></div><div class="pp-wave__head"></div><span class="pp-wave__time" aria-hidden="true"></span></div>`;
}
function syncProgress() {
  const t = QUEUE[state.track], secs = state.pos * t.secs;
  $$('[data-wave]').forEach((el) => {
    if (!el.hasAttribute('data-scrubbing')) el.style.setProperty('--pp-progress', state.pos.toFixed(4));
    el.setAttribute('aria-valuenow', Math.round(state.pos * 100));
    el.setAttribute('aria-valuetext', `${fmt(secs)} of ${fmt(t.secs)}`);
  });
  $$('[data-np="pos"]').forEach((el) => (el.textContent = fmt(secs)));
}

/* ------------------------------------------------------------------ now playing state */
function setTrack(i, retheme = true) {
  state.track = (i + QUEUE.length) % QUEUE.length; state.pos = 0;
  syncNowPlaying();
  if (retheme && state.np !== 'disabled') applyTheme();
}
function syncNowPlaying() {
  const t = QUEUE[state.track], next = QUEUE[(state.track + 1) % QUEUE.length];
  const text = { title: t.title, artist: t.artist, album: t.album.title, dur: fmt(t.secs), sub: `${t.artist} · ${t.album.title}`, quality: t.album.q, 'next-title': next.title, 'next-sub': next.artist };
  for (const [k, v] of Object.entries(text)) $$(`[data-np="${k}"]`).forEach((el) => { el.textContent = v; if (el.dataset.tip !== undefined) el.title = v; });
  $$('[data-np-cover]').forEach((el) => (el.innerHTML = cover(el.dataset.npCover === 'next' ? next.album : t.album, el.dataset.cls || '', el.dataset.decor !== 'no')));
  $$('[data-queue-list]').forEach((el) => (el.innerHTML = queueRows()));
  $$('[data-track-row]').forEach((el) => el.classList.toggle('is-current', el.dataset.trackRow === t.id));
  $$('[data-wave]').forEach(drawWave);
  syncProgress();
}
function setPlaying(on) {
  state.playing = on;
  $$('.pp-window').forEach((w) => w.classList.toggle('is-playing', on));
  $$('[data-act="toggle"]').forEach((b) => b.setAttribute('aria-label', on ? 'Pause' : 'Play'));
}
setInterval(() => {
  if (!state.playing) return;
  const t = QUEUE[state.track]; state.pos += 1 / t.secs;
  if (state.pos >= 1) setTrack(state.track + 1); else syncProgress();
}, 1000);

/* ------------------------------------------------------------------ templates: shell */
const sysbar = () => `<div class="pp-sysbar" aria-hidden="true"><span class="pp-sysbar__title">Patina Player</span>
  <span class="pp-sysbar__ctl"><span class="pp-sysbar__dot pp-sysbar__dot--kde">${icon('minus')}</span><span class="pp-sysbar__dot pp-sysbar__dot--kde">${icon('square')}</span><span class="pp-sysbar__dot">${icon('x')}</span></span></div>`;
const winctl = () => `<span class="pp-winctl"><button class="pp-winctl__btn" aria-label="Minimise">${icon('minus')}</button><button class="pp-winctl__btn" aria-label="Maximise">${icon('square')}</button><button class="pp-winctl__btn" aria-label="Close">${icon('x')}</button></span>`;
const NAV = [['Home', 'house', 'home'], ['Albums', 'disc-3', 'albums', '1,284'], ['Artists', 'mic-vocal', 'artists', '612'], ['Album artists', 'users', 'aartists'], ['Genres', 'tags', 'genres'], ['Tracks', 'music', 'tracks', '48,213']];
function sidebar(active) {
  const item = ([label, ic, id, count]) => `<li><button class="pp-nav-item" ${id === active ? 'aria-current="page"' : ''}>${icon(ic)}<span class="pp-nav-item__label">${label}</span>${count ? `<span class="pp-nav-item__count">${count}</span>` : ''}</button></li>`;
  return `<nav class="pp-sidebar" aria-label="Library">
    <div class="pp-sidebar__head"><button class="pp-server" aria-haspopup="menu"><span class="pp-status-dot" aria-hidden="true"></span><span class="pp-server__name">Home server</span>${icon('chevron-down')}</button></div>
    <div class="pp-sidebar__scroll">
      <ul role="list">${item(NAV[0])}</ul>
      <h2 class="pp-nav-label">Library</h2>
      <ul role="list">${NAV.slice(1).map(item).join('')}</ul>
      <h2 class="pp-nav-label">Playlists<button class="pp-icon-btn" aria-label="New playlist">${icon('plus')}</button></h2>
      <ul role="list">${PLAYLISTS.map((p) => `<li><button class="pp-nav-item" data-ctx="playlist" title="${esc(p.name)}">${icon('list-music')}<span class="pp-nav-item__label">${esc(p.name)}</span><span class="pp-nav-item__count">${p.count}</span></button></li>`).join('')}</ul>
    </div>
    <div class="pp-sidebar__foot">
      <button class="pp-nav-item" ${active === 'settings' ? 'aria-current="page"' : ''}>${icon('settings')}<span class="pp-nav-item__label">Settings</span></button>
      <p class="pp-sync">${icon('refresh-cw')}<span>Synced 2 minutes ago</span></p>
    </div></nav>`;
}
const headerbar = () => `<header class="pp-headerbar">
    <div class="pp-headerbar__start"><button class="pp-icon-btn" aria-label="Back">${icon('chevron-left')}</button><button class="pp-icon-btn is-disabled" aria-label="Forward" aria-disabled="true">${icon('chevron-right')}</button></div>
    <button class="pp-jumpfield" data-act="jump" aria-keyshortcuts="Control+K">${icon('search')}<span class="pp-jumpfield__label">Jump to an artist, album, track or action</span>${kbd('Ctrl K')}</button>
    <div class="pp-headerbar__end"><button class="pp-icon-btn" data-act="queue" aria-label="Queue" aria-pressed="false" title="Queue (Ctrl+Q)">${icon('panel-right')}</button>${winctl()}</div>
  </header>`;
function queueRows() {
  const row = (t, i) => `<li><div class="pp-qrow ${i === state.track ? 'is-current' : ''}" data-ctx="track" data-qi="${i}" tabindex="${i === state.track ? 0 : -1}" ${i === state.track ? 'aria-current="true"' : ''}>
      ${cover(t.album, 'pp-cover--s')}<span class="pp-qrow__text"><span class="pp-qrow__title">${esc(t.title)}</span><span class="pp-qrow__sub">${esc(t.artist)}</span></span>
      <span class="pp-qrow__time">${fmt(t.secs)}</span>${i === state.track ? '' : `<span class="pp-qrow__grip" aria-hidden="true">${icon('grip-vertical')}</span>`}</div></li>`;
  const order = QUEUE.map((t, i) => [t, i]), cur = order[state.track], rest = [...order.slice(state.track + 1), ...order.slice(0, state.track)];
  return `<h3 class="pp-queue__label">Now playing</h3><ul role="list">${row(...cur)}</ul><h3 class="pp-queue__label">Next up</h3><ul role="list">${rest.map((r) => row(...r)).join('')}</ul>`;
}
const queue = () => `<aside class="pp-queue" aria-label="Queue">
    <div class="pp-queue__head"><h2 class="pp-queue__title">Queue</h2><span class="pp-queue__meta">42 tracks · 2 h 51 min</span>
      <button class="pp-icon-btn" aria-label="Save queue as playlist" title="Save as playlist">${icon('folder-plus')}</button><button class="pp-icon-btn" aria-label="Clear queue" title="Clear queue">${icon('trash-2')}</button></div>
    <div class="pp-queue__list" data-queue-list></div></aside>`;
const playBtn = (cls = '', ic = 'pp-icon--l') => `<button class="pp-play ${cls}" data-act="toggle" aria-label="Play">${icon('play', `${ic} pp-icon--solid pp-icon--play`)}${icon('pause', `${ic} pp-icon--solid pp-icon--pause`)}</button>`;
const transport = () => `<footer class="pp-transport" aria-label="Player">
    <div class="pp-transport__track" data-ctx="track"><span data-np-cover data-cls="pp-cover--m" data-decor="no"></span>
      <div class="pp-transport__meta"><span class="pp-now__title" data-np="title" data-tip></span><span class="pp-now__sub" data-np="sub" data-tip></span></div>
      <button class="pp-icon-btn" aria-label="Favourite" aria-pressed="true">${icon('heart', 'pp-icon--solid')}</button></div>
    <div class="pp-transport__controls">
      <button class="pp-icon-btn pp-hide-narrow" aria-label="Shuffle" aria-pressed="false">${icon('shuffle')}</button>
      <button class="pp-icon-btn pp-icon-btn--l" data-act="prev" aria-label="Previous">${icon('skip-back', 'pp-icon--l pp-icon--solid')}</button>
      ${playBtn()}
      <button class="pp-icon-btn pp-icon-btn--l" data-act="next" aria-label="Next">${icon('skip-forward', 'pp-icon--l pp-icon--solid')}</button>
      <button class="pp-icon-btn pp-hide-narrow" aria-label="Repeat" aria-pressed="true">${icon('repeat')}</button></div>
    <div class="pp-transport__seek"><span class="pp-time pp-time--end" data-np="pos"></span>${wave()}<span class="pp-time" data-np="dur"></span></div>
    <div class="pp-transport__tools">
      <button class="pp-icon-btn" aria-label="Mute">${icon('volume-2')}</button><input class="pp-slider" type="range" min="0" max="100" value="70" aria-label="Volume" style="--pp-fill:70%">
      <button class="pp-icon-btn pp-hide-narrow" aria-label="Lyrics" aria-pressed="false">${icon('mic-vocal')}</button>
      <button class="pp-icon-btn pp-hide-narrow" aria-label="Output: Scarlett 2i2 USB" title="Output: Scarlett 2i2 USB">${icon('speaker')}</button>
      <button class="pp-icon-btn" aria-label="Open Now Playing" title="Now Playing (Ctrl+L)">${icon('maximize-2')}</button></div>
  </footer>`;

/* ------------------------------------------------------------------ templates: pages */
function tile(a, opt = {}) {
  const art = opt.missing ? `<span class="pp-cover pp-cover--missing" role="img" aria-label="No cover art">${icon('disc-album')}</span>` : cover(a);
  return `<button class="pp-tile ${opt.cls || ''}" data-ctx="album" title="${esc(a.title)} · ${esc(a.artist)}"><span class="pp-tile__art">${art}
    <span class="pp-tile__play" aria-hidden="true">${icon('play', 'pp-icon--solid')}</span>${opt.fav ? `<span class="pp-tile__badge" aria-label="Favourite">${icon('heart', 'pp-icon--solid')}</span>` : ''}</span>
    <span class="pp-tile__title">${esc(a.title)}</span><span class="pp-tile__sub">${esc(a.artist)}${opt.year ? ` · ${a.year}` : ''}</span></button>`;
}
const shelf = (title, albums) => `<section class="pp-shelf"><div class="pp-shelf__head"><h2 class="pp-shelf__title">${title}</h2>
    <div class="pp-shelf__tools"><button class="pp-btn pp-btn--quiet">Show all</button><button class="pp-icon-btn" aria-label="Scroll ${title} back">${icon('chevron-left')}</button><button class="pp-icon-btn" aria-label="Scroll ${title} forward">${icon('chevron-right')}</button></div></div>
    <div class="pp-shelf__row">${albums.map((a) => tile(a)).join('')}</div></section>`;
const pageHome = () => `<div class="pp-main" tabindex="-1">
    <div class="pp-page-head"><h1 class="pp-page-head__title">Home</h1>
      <div class="pp-page-head__tools"><button class="pp-btn pp-btn--quiet">${icon('disc-3')}Album mix</button><button class="pp-btn pp-btn--quiet">${icon('calendar-range')}Decade mix</button><button class="pp-btn pp-btn--primary">${icon('shuffle')}Shuffle all</button></div></div>
    ${shelf('Recently added', [4, 5, 0, 8, 13, 2, 9, 17, 6, 20].map((i) => ALBUMS[i]))}
    ${shelf('Recently played', [3, 1, 7, 16, 11, 15, 12, 19, 21, 10].map((i) => ALBUMS[i]))}
    ${shelf('Favourite albums', [1, 3, 10, 14, 18, 0, 7].map((i) => ALBUMS[i]))}</div>`;
const chip = (label, on, extra = '') => `<button class="pp-chip" aria-pressed="${on}">${icon('check', 'pp-chip__check')}${label}${extra}</button>`;
const pageAlbums = () => `<div class="pp-main" tabindex="-1">
    <div class="pp-page-head"><h1 class="pp-page-head__title">Albums</h1><span class="pp-page-head__count">1,284 albums</span>
      <div class="pp-page-head__tools">
        <button class="pp-btn pp-btn--quiet" aria-haspopup="menu">Recently added${icon('arrow-down')}</button>
        <input class="pp-slider" type="range" min="112" max="240" value="160" aria-label="Grid size" data-range="tile" style="--pp-fill:37.5%">
        <div class="pp-seg" role="radiogroup" aria-label="View"><button class="pp-seg__opt" role="radio" aria-checked="true" aria-label="Grid">${icon('layout-grid')}</button><button class="pp-seg__opt" role="radio" aria-checked="false" aria-label="List">${icon('list')}</button></div></div></div>
    <div class="pp-filterbar">${chip('Favourites', false)}${chip('Lossless', true)}${chip('1990s', false)}${chip('Ambient', true)}${chip('Downloaded', false)}<button class="pp-chip pp-chip--add">${icon('plus')}Add filter</button></div>
    <div class="pp-grid">${ALBUMS.map((a, i) => tile(a, { year: true, missing: a.id === 'dots', fav: [1, 3, 10].includes(i) })).join('')}</div></div>`;
function trackRow(t, i, opt = {}) {
  return `<div class="pp-table__row" role="row" data-ctx="track" data-track-row="${t.id}" aria-selected="${Boolean(opt.selected)}" tabindex="${i === 0 ? 0 : -1}" aria-rowindex="${i + 2}">
    <span class="pp-td pp-td--idx" role="gridcell">${i + 1}</span>
    <span class="pp-td pp-td--title" role="gridcell" title="${esc(t.title)}">${cover(t.album, 'pp-cover--xs')}<span>${esc(t.title)}</span></span>
    <span class="pp-td" role="gridcell" title="${esc(t.artist)}">${esc(t.artist)}</span>
    <span class="pp-td" role="gridcell" title="${esc(t.album.title)}">${esc(t.album.title)}</span>
    <span class="pp-td pp-td--num pp-col-opt" role="gridcell">${t.album.year}</span>
    <span class="pp-td pp-td--num pp-col-opt" role="gridcell">${t.plays}</span>
    <span class="pp-td pp-quality pp-col-opt" role="gridcell">${t.album.q}</span>
    <span class="pp-td" role="gridcell">${t.fav ? `<span class="pp-fav" role="img" aria-label="Favourite">${icon('heart', 'pp-icon--solid')}</span>` : ''}</span>
    <span class="pp-td pp-td--num" role="gridcell">${fmt(t.secs)}</span></div>`;
}
const TRACK_MENU = [['Play now', 'play', '↵'], ['Play next', 'list-start', 'Ctrl ↵'], ['Add to queue', 'list-end', 'Alt ↵'], null, ['Add to playlist', 'list-plus', '', 'sub'], ['Go to album', 'disc-3', ''], ['Go to artist', 'mic-vocal', ''], null, ['Favourite', 'heart', 'F'], ['Download for offline', 'download', '', 'off'], null, ['Track details', 'info', 'Ctrl I']];
const menuItems = (items) => items.map((it) => it === null ? '<div class="pp-menu__sep" role="separator"></div>'
  : `<button class="pp-menu__item" role="menuitem" tabindex="-1" ${it[3] === 'off' ? 'aria-disabled="true" title="Offline downloads arrive in v0.2"' : ''} ${it[3] === 'sub' ? 'aria-haspopup="menu"' : ''}>${icon(it[1])}<span class="pp-menu__label">${it[0]}</span>${it[3] === 'sub' ? icon('chevron-right') : `<span class="pp-menu__hint">${it[2]}</span>`}</button>`).join('');
function pageTracks() {
  const rows = [1, 14, 3, 10, 2, 0, 13, 8, 6, 9, 15, 5, 12, 4].map((i) => TRACKS[i]);
  const th = (label, sort, cls = '') => `<span role="columnheader" class="${cls}" ${sort ? `aria-sort="${sort}"` : ''}><button class="pp-th ${cls.includes('num') ? 'pp-th--num' : ''}">${label}${sort ? icon('arrow-up') : ''}<span class="pp-th__grip" aria-hidden="true"></span></button></span>`;
  return `<div class="pp-main pp-main--flush">
    <div class="pp-page-head"><h1 class="pp-page-head__title">Tracks</h1>
      <div class="pp-batch" role="toolbar" aria-label="Selection"><span class="pp-batch__count">2 selected</span>
        <button class="pp-btn pp-btn--tonal">${icon('play', 'pp-icon--solid')}Play now</button><button class="pp-btn pp-btn--quiet">Play next</button><button class="pp-btn pp-btn--quiet">Add to queue</button><button class="pp-btn pp-btn--quiet">Add to playlist…</button>
        <button class="pp-icon-btn" aria-label="Clear selection" style="margin-inline-start:auto">${icon('x')}</button></div></div>
    <div class="pp-filterbar">${chip('Favourites', false)}${chip('Lossless', false)}${chip('Never played', false)}<button class="pp-chip pp-chip--add">${icon('plus')}Add filter</button></div>
    <div class="pp-table" role="grid" aria-label="Tracks" aria-multiselectable="true" aria-rowcount="48213">
      <div class="pp-table__row pp-table__head" role="row"><span role="columnheader" class="pp-td--idx">#</span>${th('Title', 'ascending')}${th('Artist')}${th('Album')}${th('Year', '', 'pp-col-opt pp-th--num')}${th('Plays', '', 'pp-col-opt pp-th--num')}${th('Quality', '', 'pp-col-opt')}<span role="columnheader"><span class="visually-hidden">Favourite</span></span>${th('Time', '', 'pp-th--num')}</div>
      <div class="pp-table__body" role="rowgroup">${rows.map((t, i) => trackRow(t, i, { selected: i === 3 || i === 4 })).join('')}</div>
    </div>
    <div class="pp-menu pp-menu--static" role="menu" aria-label="Track actions (specimen)" style="inset-block-start:246px;inset-inline-start:38%">${menuItems(TRACK_MENU)}</div></div>`;
}

/* Settings > Appearance: same order as Symfonium's "Theme, font and colors" */
const radio = (key, val, label, extra = '', attrs = '') => `<button class="pp-chip" role="radio" data-set="${key}" data-val="${val}" aria-checked="false" ${attrs}>${extra}${label}</button>`;
const row = (ic, label, help, body, end = '') => `<div class="pp-set-row">${icon(ic)}<div><div class="pp-set-row__label">${label}</div>${help ? `<div class="pp-set-row__help">${help}</div>` : ''}</div>${end || '<span></span>'}${body}</div>`;
const opts = (label, html) => `<div class="pp-set-row__opts" role="radiogroup" aria-label="${label}">${html}</div>`;
const sw = (key, label) => `<button class="pp-switch" role="switch" data-toggle="${key}" aria-checked="false" aria-label="${label}"></button>`;
const swatches = () => `<div class="pp-swatches" aria-label="Selected theme colours" role="img">${[['primary', 'on-primary'], ['secondary', 'on-secondary'], ['tertiary', 'on-tertiary'], ['primary-container', 'on-primary-container'], ['secondary-container', 'on-secondary-container'], ['tertiary-container', 'on-tertiary-container'], ['surface', 'on-surface'], ['surface-container', 'on-surface'], ['surface-container-highest', 'on-surface-variant'], ['error', 'on-error']]
  .map(([bg, fg]) => `<span class="pp-swatch" title="${bg}" style="--bg:var(--md-sys-color-${bg});--fg:var(--md-sys-color-${fg})"></span>`).join('')}</div>`;
const preview = () => `<aside class="pp-preview" aria-label="Live preview">
    <h2 class="pp-preview__title">Live preview</h2>
    <div class="pp-mini" aria-hidden="true"><div class="pp-mini__side"><span class="pp-mini__nav"></span><span class="pp-mini__nav is-current"></span><span class="pp-mini__nav"></span><span class="pp-mini__nav"></span></div>
      <div class="pp-mini__main"><div class="pp-mini__tiles">${[0, 1, 3].map((i) => cover(ALBUMS[i])).join('')}</div>
        <div class="pp-cluster"><span class="pp-btn pp-btn--primary">Play</span><span class="pp-btn pp-btn--tonal">Queue</span><span class="pp-chip is-on">Chip</span></div></div>
      <div class="pp-mini__bar"><span class="pp-play">${icon('play', 'pp-icon--solid')}</span><div class="pp-wave" data-wave><div class="pp-wave__bars"></div></div></div></div>
    <h2 class="pp-preview__title">Selected theme colours</h2>${swatches()}
    <h2 class="pp-preview__title">Contrast check</h2><div class="pp-checks" data-checks></div></aside>`;
const pageSettings = () => `<div class="pp-main" tabindex="-1">
    <div class="pp-page-head"><h1 class="pp-page-head__title">Settings</h1></div>
    <div class="pp-tabs" role="tablist" aria-label="Settings sections">${['General', 'Server', 'Playback', 'Appearance', 'Now Playing', 'Shortcuts'].map((t) => `<button class="pp-tab" role="tab" aria-selected="${t === 'Appearance'}" tabindex="${t === 'Appearance' ? 0 : -1}">${t}</button>`).join('')}</div>
    <div class="pp-settings"><div>
      <section class="pp-set-group"><div class="pp-set-group__head"><h2 class="pp-set-group__title">Theme and colours</h2><button class="pp-btn pp-btn--quiet" data-act="reset-theme">Restore defaults</button></div>
        ${row('moon', 'Theme mode', '', opts('Theme mode', radio('themeMode', 'system-ld', 'System light/dark', icon('monitor')) + radio('themeMode', 'light', 'Light', icon('sun')) + radio('themeMode', 'dark', 'Dark', icon('moon')) + radio('themeMode', 'black', 'Black', icon('moon', 'pp-icon--solid')) + radio('themeMode', 'system-lb', 'System light/black', icon('monitor'))))}
        ${row('paint-roller', 'Default colour source', 'Used when nothing is playing, or when now playing colours are off.',
          opts('Default colour source', radio('source', 'system', 'System accent', icon('monitor')) +
            radio('source', 'omarchy', 'Omarchy theme', icon('palette'), 'aria-disabled="true" title="No active Omarchy theme found."') +
            radio('source', 'custom', 'Custom colour', icon('pipette')) +
            radio('source', 'theme', 'Custom theme', icon('palette'), 'aria-disabled="true" title="Importing theme files arrives with styles (v0.2)"')) +
          '<p class="pp-set-row__help pp-set-row__opts" role="status">No active Omarchy theme found.</p>')}
        ${row('pipette', 'Seed colour', 'Used when the source is Custom colour.', `<div class="pp-set-row__opts" data-seed-row><div class="pp-cluster" role="radiogroup" aria-label="Seed colour">${Object.entries(S.seeds).filter(([, v]) => v.kind !== 'system').map(([k, v]) => radio('seed', k, v.label.replace(' cover', ''), `<span class="pp-chip__swatch" style="--swatch:var(--pp-seed-${k})"></span>`)).join('')}</div><button class="pp-btn" data-act="pick">Pick…</button></div>`)}
        ${row('palette', 'Palette style', '', opts('Palette style', S.styles.map((s) => radio('style', s, s)).join('')))}
        ${row('layers', 'Colour spec version', '', opts('Colour spec version', '<button class="pp-chip" role="radio" aria-checked="true">2021</button><button class="pp-chip" role="radio" aria-checked="false" aria-disabled="true" title="This page carries 2021 sample schemes only">2025</button>'))}
        ${row('contrast', 'Contrast', '', opts('Contrast', S.contrasts.map((c, i) => radio('contrast', i, c)).join('')))}
      </section>
      <section class="pp-set-group"><div class="pp-set-group__head"><h2 class="pp-set-group__title">Now playing colours</h2><button class="pp-btn pp-btn--quiet" data-act="reset-np">Restore defaults</button></div>
        ${row('image', 'Now playing colour source', 'Take the colours from the cover of the playing track.', opts('Now playing colour source', radio('np', 'disabled', 'Disabled') + radio('np', 'material', 'Material') + radio('np', 'theme', 'Theme mode colour') + radio('np', 'dominant', 'Dominant colour') + radio('np', 'vibrant', 'Vibrant colour')))}
        ${row('layers', 'Ignore background and surfaces', 'Keep backgrounds steady. Only accents follow the cover.', '', sw('ignoreSurfaces', 'Ignore background and surfaces'))}
        ${row('zap', 'Instant colour updates', 'Skip the cross-fade when colours change.', '', sw('instant', 'Instant colour updates'))}
      </section>
      <section class="pp-set-group"><div class="pp-set-group__head"><h2 class="pp-set-group__title">Shape and type</h2><button class="pp-btn pp-btn--quiet" data-act="reset-shape">Restore defaults</button></div>
        ${row('radius', 'Corner radius', 'Square to round. Scales every corner together.', '', '<input class="pp-slider" type="range" min="0" max="2" step="0.25" value="1" data-range="radius" aria-label="Corner radius">')}
        ${row('type', 'Font', 'System default follows your desktop font.', '', '<select class="pp-select" data-select="font" aria-label="Font"><option value="system">System default</option><option value="noto">Noto Sans</option><option value="mono">Monospace</option></select>')}
      </section></div>${preview()}</div></div>`;

const nowPlaying = () => `<section class="pp-np" aria-label="Now Playing">
    <span data-np-cover data-cls="pp-np__bg" style="display:contents"></span><span class="pp-np__veil"></span>
    <header class="pp-np__bar"><button class="pp-icon-btn" aria-label="Back to library" title="Back to library (Esc)">${icon('chevron-down', 'pp-icon--l')}</button>
      <p class="pp-np__context">Playing from playlist <strong>Evening rotation</strong></p>
      <button class="pp-icon-btn" aria-label="Queue" aria-pressed="false">${icon('panel-right')}</button><button class="pp-icon-btn" aria-label="More">${icon('ellipsis')}</button>${winctl()}</header>
    <div class="pp-np__body">
      <div class="pp-np__art"><span data-np-cover data-decor="no" data-ctx="track" style="display:contents"></span></div>
      <div class="pp-np__side">
        <div><h1 class="pp-np__title pp-selectable" data-np="title" data-tip></h1><p class="pp-np__album pp-selectable" data-np="album" data-tip></p><p class="pp-np__artist pp-selectable" data-np="artist" data-tip></p>
          <p class="pp-np__quality">${icon('audio-lines')}<span data-np="quality"></span><span>· Scarlett 2i2 USB</span></p></div>
        <div>${wave('pp-wave--xl')}<div class="pp-np__times"><span class="pp-time" data-np="pos"></span><span class="pp-time pp-time--end" data-np="dur"></span></div></div>
        <div class="pp-np__controls">
          <button class="pp-icon-btn pp-icon-btn--l" aria-label="Shuffle" aria-pressed="false">${icon('shuffle', 'pp-icon--l')}</button>
          <button class="pp-icon-btn pp-icon-btn--l" data-act="prev" aria-label="Previous">${icon('skip-back', 'pp-icon--xl pp-icon--solid')}</button>
          ${playBtn('pp-play--xl', 'pp-icon--xl')}
          <button class="pp-icon-btn pp-icon-btn--l" data-act="next" aria-label="Next">${icon('skip-forward', 'pp-icon--xl pp-icon--solid')}</button>
          <button class="pp-icon-btn pp-icon-btn--l" aria-label="Repeat" aria-pressed="true">${icon('repeat', 'pp-icon--l')}</button></div>
        <div class="pp-np__tools"><button class="pp-icon-btn" aria-label="Favourite" aria-pressed="true">${icon('heart', 'pp-icon--solid')}</button><button class="pp-icon-btn" aria-label="Lyrics" aria-pressed="false">${icon('mic-vocal')}</button><button class="pp-icon-btn" aria-label="Output: Scarlett 2i2 USB">${icon('speaker')}</button>
          <button class="pp-icon-btn" aria-label="Mute">${icon('volume-2')}</button><input class="pp-slider" type="range" min="0" max="100" value="70" aria-label="Volume" style="--pp-fill:70%"></div>
        <button class="pp-np__next" data-act="next"><span data-np-cover="next" data-cls="pp-cover--s"></span><span class="pp-qrow__text"><span class="pp-qrow__sub">Next up</span><span class="pp-qrow__title" data-np="next-title"></span></span><span class="pp-qrow__sub" data-np="next-sub" style="max-inline-size:40%"></span></button>
      </div></div></section>`;

const PAGES = { home: pageHome, albums: pageAlbums, tracks: pageTracks, settings: pageSettings };
function windowHtml(view) {
  if (view === 'nowplaying') return sysbar() + nowPlaying();
  const page = view === 'jump' ? 'home' : view;
  const shell = `<div class="pp-shell" ${view === 'jump' ? 'inert' : ''}>${sidebar(page)}<div class="pp-content">${headerbar()}${PAGES[page]()}</div>${page === 'settings' ? '' : queue()}</div><div ${view === 'jump' ? 'inert' : ''} style="display:contents">${transport()}</div>`;
  return sysbar() + shell + (view === 'jump' ? `<div class="pp-jump__scrim"><div class="pp-jump" data-jump="la"></div></div>` : '');
}

/* ------------------------------------------------------------------ Jump (command menu) */
const norm = (s) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
const INDEX = [
  ...ARTISTS.map((n) => ({ type: 'Artist', group: 'Artists', title: n, sub: `Artist · ${ALBUMS.filter((a) => a.artist === n).length} album${ALBUMS.filter((a) => a.artist === n).length > 1 ? 's' : ''}`, art: ALBUMS.find((a) => a.artist === n), round: true, weight: 3 })),
  ...ALBUMS.map((a) => ({ type: 'Album', group: 'Albums', title: a.title, also: a.artist, sub: `Album · ${a.artist} · ${a.year}`, art: a, weight: 2 })),
  ...TRACKS.map((t) => ({ type: 'Track', group: 'Tracks', title: t.title, also: t.artist, sub: `Track · ${t.artist} · ${t.album.title}`, art: t.album, weight: 1, plays: t.plays })),
  ...[...PLAYLISTS, { name: 'Late night headphones', count: 27 }].map((p) => ({ type: 'Playlist', group: 'Playlists', title: p.name, sub: `Playlist · ${p.count} tracks`, glyph: 'list-music', weight: 0 })),
  ...[...GENRES, 'Neoclassical'].map((g) => ({ type: 'Genre', group: 'Genres', title: g, sub: 'Genre', glyph: 'tags', weight: 0 })),
  ...[...ACTIONS, { name: 'Play a random album', icon: 'dices', keys: '' }].map((a) => ({ type: 'Action', group: 'Actions', title: a.name, sub: 'Action', glyph: a.icon, keys: a.keys, weight: 0 })),
];
function scoreText(text, q) {
  const t = norm(text);
  if (t === q) return 100;
  if (t.startsWith(q)) return 80;
  if (t.split(/[\s\-,.()]+/).some((w) => w.startsWith(q))) return 60;
  if (t.includes(q)) return 40;
  if (q.length >= 3) { let i = 0; for (const ch of t) if (ch === q[i]) i++; if (i === q.length) return 10; }
  return 0;
}
function jumpSearch(query) {
  const q = norm(query.trim());
  if (!q) {
    const recent = [['Album', 'Heaven or Las Vegas'], ['Artist', '吉村弘'], ['Playlist', 'Evening rotation'], ['Track', 'A Case of You']];
    return [['Recent', recent.map(([type, title]) => INDEX.find((x) => x.type === type && x.title === title))], ['Actions', INDEX.filter((x) => x.type === 'Action').slice(0, 4)]];
  }
  const hits = INDEX.map((x) => ({ ...x, score: Math.max(scoreText(x.title, q), x.also ? scoreText(x.also, q) * 0.5 : 0) })).filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score || b.weight - a.weight || (b.plays || 0) - (a.plays || 0));
  if (!hits.length) return [];
  const top = hits[0], groups = [['Top hit', [top]]];
  for (const g of ['Artists', 'Albums', 'Tracks', 'Playlists', 'Genres', 'Actions']) {
    const items = hits.filter((x) => x.group === g && x !== top).slice(0, g === 'Tracks' ? 5 : 3);
    if (items.length) groups.push([g, items]);
  }
  return groups;
}
function markMatch(title, query) {
  const q = norm(query.trim()), t = norm(title);
  let at = q ? t.search(new RegExp(`(^|[\\s\\-,.(])${q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`)) : -1;
  if (at > 0) at += 1; else if (at < 0 && q) at = t.indexOf(q);
  if (at < 0 || t.length !== title.length) return esc(title);
  return `${esc(title.slice(0, at))}<mark>${esc(title.slice(at, at + q.length))}</mark>${esc(title.slice(at + q.length))}`;
}
function mountJump(root, query = '', onDone = () => {}) {
  const id = `pp-jump-${++uid}`;
  root.innerHTML = `<label class="visually-hidden" for="${id}-in">Jump to an artist, album, track or action</label>
    <div class="pp-jump__input">${icon('search', 'pp-icon--l')}<input id="${id}-in" type="text" role="combobox" aria-autocomplete="list" aria-expanded="true" aria-controls="${id}-list" autocomplete="off" autocorrect="off" spellcheck="false" placeholder="Jump to an artist, album, track or action">${kbd('Esc')}</div>
    <div class="pp-jump__list" id="${id}-list" role="listbox" aria-label="Results" tabindex="-1"></div>
    <div class="pp-jump__foot" aria-hidden="true"><span>${kbd('↵')}Open</span><span>${kbd('Shift ↵')}Play now</span><span>${kbd('Ctrl ↵')}Play next</span><span>${kbd('Alt ↵')}Add to queue</span><span class="pp-jump__count"></span></div>
    <p class="visually-hidden" role="status"></p>`;
  const input = $('input', root), list = $('.pp-jump__list', root), status = $('[role="status"]', root), count = $('.pp-jump__count', root);
  let rows = [], active = 0, items = [];
  const select = (i, scroll) => {
    if (!rows.length) { input.removeAttribute('aria-activedescendant'); return; }
    active = (i + rows.length) % rows.length;
    rows.forEach((r, n) => r.setAttribute('aria-selected', n === active));
    input.setAttribute('aria-activedescendant', rows[active].id);
    if (scroll) { const head = rows[active].previousElementSibling; if (head && head.classList.contains('pp-jump__group')) head.scrollIntoView({ block: 'nearest' }); rows[active].scrollIntoView({ block: 'nearest' }); }
  };
  const render = () => {
    const groups = jumpSearch(input.value); items = groups.flatMap(([, g]) => g);
    let n = 0;
    list.innerHTML = groups.length ? groups.map(([name, g], gi) => `<div role="group" aria-labelledby="${id}-g${gi}"><div class="pp-jump__group" id="${id}-g${gi}" aria-hidden="true">${name}</div>${g.map((x) => {
      const i = n++, art = x.art ? cover(x.art, x.round ? 'pp-cover--round' : '') : `<span class="pp-jump__glyph">${icon(x.glyph)}</span>`;
      const keys = x.type === 'Action' ? `<span class="pp-jump__key">${kbd('↵')}Run</span>` : `<span class="pp-jump__key">${kbd('↵')}Open</span><span class="pp-jump__key">${kbd('Shift ↵')}Play</span>`;
      return `<div class="pp-jump__row ${name === 'Top hit' ? 'pp-jump__row--top' : ''}" role="option" id="${id}-o${i}" data-i="${i}" data-group="${gi}" aria-selected="false">${art}
        <span class="pp-jump__text"><span class="pp-jump__title">${markMatch(x.title, input.value)}</span><span class="pp-jump__sub">${esc(x.sub)}</span></span><span class="pp-jump__keys" aria-hidden="true">${keys}</span></div>`;
    }).join('')}</div>`).join('')
      : `<div class="pp-jump__empty"><strong>Nothing matches “${esc(input.value)}”</strong>Check the spelling, or try an artist name.</div>`;
    rows = $$('.pp-jump__row', list);
    status.textContent = count.textContent = rows.length ? `${rows.length} results` : 'No results';
    list.scrollTop = 0; select(0, false);
  };
  const run = (e) => {
    const x = items[active]; if (!x) return;
    const verb = x.type === 'Action' ? 'Ran' : e.shiftKey ? 'Playing' : e.ctrlKey ? 'Playing next:' : e.altKey ? 'Added to queue:' : 'Opened';
    onDone(); toast(`${verb} ${x.title}`);
  };
  input.addEventListener('input', render);
  root.addEventListener('keydown', (e) => {
    if (e.isComposing || e.keyCode === 229) return; /* IME: Enter confirms a candidate, not a row */
    const move = { ArrowDown: active + 1, ArrowUp: active - 1, Home: 0, End: rows.length - 1 }[e.key];
    if (move !== undefined && rows.length) { e.preventDefault(); select(move, true); }
    else if (e.key === 'Tab' && rows.length) { /* Tab cycles groups */
      e.preventDefault();
      const g = Number(rows[active].dataset.group), firsts = rows.filter((r, i) => i === 0 || r.dataset.group !== rows[i - 1].dataset.group);
      const cur = firsts.findIndex((r) => Number(r.dataset.group) === g);
      select(rows.indexOf(firsts[(cur + (e.shiftKey ? -1 : 1) + firsts.length) % firsts.length]), true);
    } else if (e.key === 'Enter') { e.preventDefault(); run(e); }
  });
  list.addEventListener('pointermove', (e) => { const r = e.target.closest('.pp-jump__row'); if (r && Number(r.dataset.i) !== active) select(Number(r.dataset.i), false); });
  list.addEventListener('click', (e) => { const r = e.target.closest('.pp-jump__row'); if (r) { select(Number(r.dataset.i), false); run(e); } input.focus(); });
  input.value = query; render();
  return input;
}
let jumpReturn = null;
function openJump() {
  const dlg = $('#pp-jump-dialog'); if (dlg.open) return;
  jumpReturn = document.activeElement;
  const input = mountJump(dlg, '', () => dlg.close());
  dlg.showModal(); input.focus();
}

/* ------------------------------------------------------------------ menu + toast */
function openMenu(x, y, opener, label) {
  const menu = $('#pp-menu');
  menu.innerHTML = menuItems(TRACK_MENU); menu.setAttribute('aria-label', label);
  menu.showPopover();
  const r = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(8, Math.min(x, innerWidth - r.width - 8))}px`;
  menu.style.top = `${Math.max(8, Math.min(y, innerHeight - r.height - 8))}px`;
  menu._opener = opener;
  $('.pp-menu__item:not([aria-disabled="true"])', menu).focus();
}
function toast(text, action) {
  const el = document.createElement('div'); el.className = 'pp-toast';
  el.innerHTML = `<span>${esc(text)}</span>${action ? `<button class="pp-toast__action">${action}</button>` : '<span></span>'}`;
  const host = $('#pp-toaster'); host.replaceChildren(el);
  setTimeout(() => { el.classList.add('is-leaving'); setTimeout(() => el.remove(), 200); }, 4000);
}

/* ------------------------------------------------------------------ boot */
function boot() {
  readUrl(); registerRoles();
  for (const [k, v] of Object.entries(S.seeds)) document.documentElement.style.setProperty(`--pp-seed-${k}`, `#${v.hex}`);
  $$('[data-win]').forEach((el) => { el.classList.add('pp-window', 'pp-app'); el.innerHTML = windowHtml(el.dataset.win); if (el.dataset.win === 'albums') el.dataset.queue = 'closed';
    /* master page only: several windows on one page, so landmark names must differ */
    $$('nav[aria-label], aside[aria-label], section[aria-label]', el).forEach((l) => l.setAttribute('aria-label', `${l.getAttribute('aria-label')} (${el.dataset.win} specimen)`)); });
  $$('[data-jump]').forEach((el) => mountJump(el, el.dataset.jump));
  $$('[data-transport]').forEach((el) => (el.innerHTML = transport()));
  $('[data-onboarding]').innerHTML = onboardingCards();
  $('[data-general-settings]').innerHTML = settingsRows();
  $('[data-servers]').innerHTML = serverRows();
  $('[data-server-block]').innerHTML = serverBlock();
  $('[data-diagnostics]').innerHTML = diagnosticsPage();
  $$('[data-gallery]').forEach((el) => (el.innerHTML = gallery()));
  $$('[data-swatch-table]').forEach((el) => (el.innerHTML = S.roles.map((r) => `<div class="mp-role"><span class="mp-role__chip" style="background:var(--md-sys-color-${r})"></span><code>--md-sys-color-${r}</code></div>`).join('')));
  syncNowPlaying(); setPlaying(false); applyTheme();
  $$('[data-wave]').forEach((el) => waveObserver.observe(el));
  $$('.pp-window').forEach((w) => { const b = $('[data-act="queue"]', w); if (b) b.setAttribute('aria-pressed', w.dataset.queue !== 'closed' && w.clientWidth >= 1200); });
  darkQuery.addEventListener('change', applyTheme);

  document.addEventListener('click', (e) => {
    const set = e.target.closest('[data-set]');
    if (set) { if (set.getAttribute('aria-disabled') !== 'true') setState(set.dataset.set, set.dataset.val); return; }
    const tog = e.target.closest('[data-toggle]');
    if (tog) { setState(tog.dataset.toggle, !state[tog.dataset.toggle]); return; }
    const pressed = e.target.closest('.pp-chip[aria-pressed], .pp-icon-btn[aria-pressed]:not([data-act])');
    if (pressed) pressed.setAttribute('aria-pressed', pressed.getAttribute('aria-pressed') !== 'true');
    const menuItem = e.target.closest('#pp-menu .pp-menu__item');
    if (menuItem) { if (menuItem.getAttribute('aria-disabled') === 'true') return; $('#pp-menu').hidePopover(); toast(`${$('.pp-menu__label', menuItem).textContent}: done`, 'Undo'); return; }
    const act = e.target.closest('[data-act]'); if (!act) return;
    const win = act.closest('.pp-window');
    switch (act.dataset.act) {
      case 'jump': openJump(); break;
      case 'toggle': setPlaying(!state.playing); break;
      case 'next': setTrack(state.track + 1); break;
      case 'prev': setTrack(state.track - 1); break;
      case 'queue': {
        const over = win.clientWidth < 1200;
        const open = over ? win.classList.toggle('is-queue-over') : (win.dataset.queue = win.dataset.queue === 'closed' ? 'open' : 'closed') === 'open';
        act.setAttribute('aria-pressed', open); break;
      }
      case 'replay-toast': toast('Added 2 tracks to the queue', 'Undo'); break;
      case 'replay-theme': setState('preset', presetValue() === 'warm' ? 'cool' : 'warm'); break;
      case 'pick': toast('The system colour picker opens here. This page carries four sample seeds.'); break;
      case 'reset-theme': Object.assign(state, { themeMode: DEFAULTS.themeMode, source: 'custom', seed: 'verdigris', customSeed: 'verdigris', style: DEFAULTS.style, contrast: 2 }); applyTheme(); break;
      case 'reset-np': Object.assign(state, { np: 'disabled', ignoreSurfaces: false, instant: false }); applyTheme(); break;
      case 'reset-shape': Object.assign(state, { radius: 1, font: 'system' }); applyTheme(); break;
    }
  });
  document.addEventListener('input', (e) => {
    const el = e.target; if (el.type !== 'range') return;
    fillRange(el);
    if (el.dataset.range === 'radius') { state.radius = Number(el.value); applyTheme(); }
    if (el.dataset.range === 'tile') el.closest('.pp-window').style.setProperty('--pp-tile', `${el.value}px`);
  });
  document.addEventListener('change', (e) => { if (e.target.dataset.select === 'font') { state.font = e.target.value; applyTheme(); } });
  document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openJump(); return; }
    const group = e.target.closest('[role="radiogroup"]');
    if (group && ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp'].includes(e.key)) {
      e.preventDefault();
      const o = $$('[role="radio"]:not([aria-disabled="true"])', group), i = o.indexOf(e.target), n = o[(i + (/Right|Down/.test(e.key) ? 1 : -1) + o.length) % o.length];
      n.focus(); n.click(); if (!n.dataset.set) { o.forEach((x) => { x.setAttribute('aria-checked', x === n); x.tabIndex = x === n ? 0 : -1; }); }
      return;
    }
    const w = e.target.closest('[data-wave][role="slider"]');
    if (w) {
      const secs = QUEUE[state.track].secs, d = { ArrowRight: 5, ArrowUp: 5, ArrowLeft: -5, ArrowDown: -5, PageUp: 30, PageDown: -30 }[e.key];
      if (d) { e.preventDefault(); state.pos = Math.min(1, Math.max(0, state.pos + d / secs)); syncProgress(); }
      if (e.key === 'Home') { e.preventDefault(); state.pos = 0; syncProgress(); }
      return;
    }
    const menu = e.target.closest('#pp-menu');
    if (menu) {
      const o = $$('.pp-menu__item:not([aria-disabled="true"])', menu), i = o.indexOf(document.activeElement);
      const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: o.length - 1 }[e.key];
      if (to !== undefined) { e.preventDefault(); o[(to + o.length) % o.length].focus(); }
      else if (e.key.length === 1) { const hit = o.find((b) => $('.pp-menu__label', b).textContent.toLowerCase().startsWith(e.key.toLowerCase())); if (hit) hit.focus(); }
      return;
    }
    const rowEl = e.target.closest('.pp-table__body .pp-table__row, .pp-qrow');
    if (rowEl && ['ArrowDown', 'ArrowUp'].includes(e.key)) {
      e.preventDefault();
      const all = $$(rowEl.matches('.pp-qrow') ? '.pp-qrow' : '.pp-table__body .pp-table__row', rowEl.closest('.pp-window')), n = all[all.indexOf(rowEl) + (e.key === 'ArrowDown' ? 1 : -1)];
      if (n) { all.forEach((r) => (r.tabIndex = -1)); n.tabIndex = 0; n.focus(); }
    }
  });
  const waveAt = (w, e) => {
    const r = w.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  };
  document.addEventListener('pointermove', (e) => {
    const w = e.target.closest('[data-wave][role="slider"]');
    if (!w) return;
    const pos = waveAt(w, e);
    const tip = w.querySelector('.pp-wave__time');
    tip.textContent = fmt(pos * QUEUE[state.track].secs);
    tip.style.left = `clamp(26px, ${pos * 100}%, 100% - 26px)`;
    if (w.hasPointerCapture(e.pointerId)) w.style.setProperty('--pp-progress', pos);
  });
  document.addEventListener('pointerdown', (e) => {
    const w = e.target.closest('[data-wave][role="slider"]'); if (!w || e.button !== 0 || !e.isPrimary) return;
    w.setPointerCapture(e.pointerId);
    w.dataset.scrubbing = '';
    w.style.setProperty('--pp-progress', waveAt(w, e));
    w.onpointerup = (ev) => {
      if (ev.pointerId === e.pointerId) state.pos = waveAt(w, ev);
    };
    w.onlostpointercapture = (ev) => {
      if (ev.pointerId !== e.pointerId) return;
      delete w.dataset.scrubbing;
      w.onpointerup = w.onlostpointercapture = null;
      syncProgress();
    };
  });
  document.addEventListener('contextmenu', (e) => {
    const t = e.target.closest('[data-ctx]'); if (!t) return;
    e.preventDefault();
    const r = t.getBoundingClientRect(), byKey = e.button !== 2 && e.clientX === 0;
    openMenu(byKey ? r.left + 24 : e.clientX, byKey ? r.bottom : e.clientY, t, `Actions for ${t.dataset.ctx}`);
  });
  $('#pp-menu').addEventListener('toggle', (e) => { const m = e.target; if (e.newState === 'closed' && m._opener && m._opener.focus) { if (m.contains(document.activeElement) || document.activeElement === document.body) m._opener.focus(); } });
  $('#pp-jump-dialog').addEventListener('close', () => { $('#pp-jump-dialog').innerHTML = ''; if (jumpReturn && jumpReturn.focus) jumpReturn.focus(); });
  $('#pp-jump-dialog').addEventListener('pointerdown', (e) => { e.currentTarget._down = e.target === e.currentTarget; });
  $('#pp-jump-dialog').addEventListener('click', (e) => { if (e.target === e.currentTarget && e.currentTarget._down) e.currentTarget.close(); });
}

/* ------------------------------------------------------------------ component gallery (states pinned) */
function gallery() {
  const spec = (title, body, note = '') => `<div class="mp-spec"><h3 class="mp-spec__title">${title}</h3><div class="mp-spec__body">${body}</div>${note ? `<p class="mp-spec__note">${note}</p>` : ''}</div>`;
  const a = ALBUMS;
  return [
    spec('Buttons', `<div class="pp-cluster"><button class="pp-btn pp-btn--primary">${icon('shuffle')}Shuffle all</button><button class="pp-btn pp-btn--primary is-hover">Hover</button><button class="pp-btn pp-btn--primary is-active">Pressed</button><button class="pp-btn pp-btn--primary is-focus">Focus</button><button class="pp-btn pp-btn--primary is-busy" aria-busy="true" aria-label="Connect (connecting)">Connect</button><button class="pp-btn is-disabled" aria-disabled="true" title="Enter a server address first">Connect</button></div>
      <div class="pp-cluster"><button class="pp-btn pp-btn--tonal">Play next</button><button class="pp-btn">Add to queue</button><button class="pp-btn is-hover">Hover</button><button class="pp-btn pp-btn--quiet">Show all</button><button class="pp-btn pp-btn--quiet is-hover">Hover</button><button class="pp-btn pp-btn--danger">${icon('trash-2')}Delete playlist</button></div>`, 'One primary button per page. 32 px tall. Press scales to 0.97.'),
    spec('Icon buttons and transport', `<div class="pp-cluster"><button class="pp-icon-btn" aria-label="Queue">${icon('panel-right')}</button><button class="pp-icon-btn is-hover" aria-label="Queue, hover">${icon('panel-right')}</button><button class="pp-icon-btn" aria-pressed="true" aria-label="Repeat, on">${icon('repeat')}</button><button class="pp-icon-btn is-focus" aria-label="Lyrics, focus">${icon('mic-vocal')}</button><button class="pp-icon-btn is-disabled" aria-disabled="true" aria-label="Forward, nothing to go forward to">${icon('chevron-right')}</button>
      <button class="pp-icon-btn pp-icon-btn--l" aria-label="Previous">${icon('skip-back', 'pp-icon--l pp-icon--solid')}</button><span class="pp-play" role="img" aria-label="Play button">${icon('play', 'pp-icon--l pp-icon--solid')}</span><span class="pp-play is-hover" role="img" aria-label="Play button, hover">${icon('pause', 'pp-icon--l pp-icon--solid')}</span><button class="pp-icon-btn pp-icon-btn--l" aria-label="Next">${icon('skip-forward', 'pp-icon--l pp-icon--solid')}</button></div>`, 'A toggle that is on turns primary and gains a dot, so colour is never the only cue.'),
    spec('Chips, segmented, switch, slider', `<div class="pp-cluster"><button class="pp-chip" aria-pressed="false">${icon('check', 'pp-chip__check')}Lossless</button><button class="pp-chip is-hover" aria-pressed="false">Hover</button><button class="pp-chip" aria-pressed="true">${icon('check', 'pp-chip__check')}Ambient</button><button class="pp-chip is-focus" aria-pressed="false">Focus</button><button class="pp-chip" aria-disabled="true">Unavailable</button><button class="pp-chip pp-chip--add">${icon('plus')}Add filter</button></div>
      <div class="pp-cluster"><div class="pp-seg" role="radiogroup" aria-label="View (specimen)"><button class="pp-seg__opt" role="radio" aria-checked="true">${icon('layout-grid')}Grid</button><button class="pp-seg__opt" role="radio" aria-checked="false">${icon('list')}List</button></div>
      <button class="pp-switch" role="switch" aria-checked="false" aria-label="Switch, off"></button><button class="pp-switch" role="switch" aria-checked="true" aria-label="Switch, on"></button><input class="pp-slider" type="range" min="0" max="100" value="40" aria-label="Slider specimen" style="--pp-fill:40%"></div>`),
    spec('Fields and keys', `<div class="pp-cluster"><label class="pp-field" style="inline-size:240px">${icon('server')}<span class="visually-hidden">Server address</span><input type="text" value="https://music.example.net"></label><label class="pp-field is-focus" style="inline-size:200px">${icon('search')}<span class="visually-hidden">Filter</span><input type="text" placeholder="Filter this page"></label></div>
      <div class="pp-stack"><label class="pp-field is-invalid" style="inline-size:240px">${icon('server')}<span class="visually-hidden">Server address, invalid</span><input type="text" value="music.example" aria-invalid="true"></label><p class="pp-field-msg">${icon('triangle-alert')}No server answered at that address. Check it and try again.</p></div>
      <div class="pp-cluster">${kbd('Ctrl K')}${kbd('Shift ↵')}${kbd('Space')}<span class="pp-tooltip">Queue ${kbd('Ctrl Q')}</span></div>`),
    spec('Album tile', `<div class="pp-grid" style="--pp-tile:128px;inline-size:100%">${tile(a[3], { year: true })}${tile(a[1], { cls: 'is-hover', fav: true })}${tile(a[5], { cls: 'is-focus' })}${tile(a[13], { cls: 'is-selected' })}${tile(a[12], { missing: true })}<div><div class="pp-skel pp-skel--cover"></div><div class="pp-skel pp-skel--line" style="inline-size:80%"></div><div class="pp-skel pp-skel--line" style="inline-size:50%"></div></div></div>`, 'Rest, hover (play appears bottom-left, as in Symfonium), focus, selected, no cover art, loading. Double-click or Enter plays.'),
    spec('Rows', `<div style="inline-size:100%;max-inline-size:420px"><div class="pp-qrow">${cover(a[2], 'pp-cover--s')}<span class="pp-qrow__text"><span class="pp-qrow__title">GREEN</span><span class="pp-qrow__sub">吉村弘</span></span><span class="pp-qrow__time">5:03</span></div>
      <div class="pp-qrow is-hover">${cover(a[4], 'pp-cover--s')}<span class="pp-qrow__text"><span class="pp-qrow__title">雨降る夜の向こう</span><span class="pp-qrow__sub">Lamp</span></span><span class="pp-qrow__time">4:11</span>${icon('grip-vertical')}</div>
      <div class="pp-qrow is-current">${cover(a[0], 'pp-cover--s')}<span class="pp-qrow__text"><span class="pp-qrow__title">Journey in Satchidananda</span><span class="pp-qrow__sub">Alice Coltrane</span></span><span class="pp-qrow__time">6:39</span></div>
      <div class="pp-qrow is-dragging">${cover(a[6], 'pp-cover--s')}<span class="pp-qrow__text"><span class="pp-qrow__title">${esc(TRACKS[5].title)}</span><span class="pp-qrow__sub">Sufjan Stevens</span></span><span class="pp-qrow__time">2:14</span>${icon('grip-vertical')}</div>
      <div class="pp-qrow is-focus">${cover(a[1], 'pp-cover--s')}<span class="pp-qrow__text"><span class="pp-qrow__title">A Case of You</span><span class="pp-qrow__sub">Joni Mitchell</span></span><span class="pp-qrow__time">4:20</span></div></div>
      <ul role="list" style="inline-size:200px"><li><button class="pp-nav-item">${icon('disc-3')}<span class="pp-nav-item__label">Albums</span></button></li><li><button class="pp-nav-item is-hover">${icon('mic-vocal')}<span class="pp-nav-item__label">Hover</span></button></li><li><button class="pp-nav-item is-current">${icon('music')}<span class="pp-nav-item__label">Current</span></button></li><li><button class="pp-nav-item is-drop">${icon('list-music')}<span class="pp-nav-item__label">Drop tracks here</span></button></li></ul>`, 'Rest, hover, current, dragging, focus. Long titles end in an ellipsis and show in full in a tooltip.'),
    spec('Waveform progress', `<div class="pp-stack" style="inline-size:100%"><div class="pp-transport__seek"><span class="pp-time pp-time--end" data-np="pos"></span>${wave()}<span class="pp-time" data-np="dur"></span></div>
      <div class="pp-transport__seek"><span class="pp-time pp-time--end">0:00</span><div class="pp-wave is-loading" role="img" aria-label="Waveform loading"><div class="pp-wave__bars"></div></div><span class="pp-time">9:34</span></div></div>`, 'A real slider: arrows seek 5 s, Page keys 30 s, and it announces "1:43 of 6:39". Until the waveform is analysed it is a plain bar, never a spinner.'),
    spec('Play on', `<div class="pp-stack">
      <div class="pp-cluster"><button class="pp-icon-btn pp-play-on-active" aria-label="Playing on Living Room TV">${icon('cast')}</button>
        <button class="pp-btn pp-play-on-active">${icon('cast')}Playing on Living Room TV</button>
        <button class="pp-btn pp-btn--text">${icon('square')}Stop casting</button></div>
      <div class="pp-menu pp-play-on-picker" aria-label="Play on">
        <div class="pp-play-on-heading"><strong>Play on</strong><button class="pp-icon-btn" aria-label="Refresh devices">${icon('refresh-cw')}</button><button class="pp-icon-btn" aria-label="Close Play on">${icon('x')}</button></div>
        <button class="pp-btn pp-btn--tonal">${icon('square')}Stop casting</button>
        ${[
          ['laptop', 'This computer', 'Local output'],
          ['tv', 'Living Room TV', 'Google Cast · TV · Playing', 'check'],
          ['speaker', 'Office Speaker', 'Google Cast · Speaker'],
          ['speaker-group', 'Downstairs', 'Google Cast · Speaker group'],
          ['multiroom', 'Whole home', 'Snapcast · Multiroom'],
        ].map(([glyph, name, detail, state]) => `<button class="pp-menu__item pp-play-on-row" aria-pressed="${state === 'check'}">
          <span class="pp-play-on-glyph">${icon(glyph)}</span><span class="pp-qrow__text"><span class="pp-qrow__title">${name}</span><span class="pp-qrow__sub">${detail}</span></span>${state ? icon(state) : ''}
        </button>`).join('')}
        <button class="pp-menu__item">${icon('settings')}<span class="pp-menu__label">Casting settings</span></button>
      </div></div>`, 'Tab reaches the receivers. Escape closes the picker and returns focus to the trigger.'),
    spec('Menu', `<div class="pp-menu" role="menu" aria-label="Menu specimen" style="position:static">${menuItems(TRACK_MENU).replace('pp-menu__item"', 'pp-menu__item is-hover"')}</div>`, 'Right-click any album, track or queue row on this page to open the live one. Arrow keys move, a letter jumps, Esc closes and focus goes back.'),
    spec('Messages', `<div class="pp-stack" style="inline-size:100%"><div class="pp-banner" role="alert">${icon('cloud-off')}<span class="pp-banner__text">Can’t reach Home server. Your library is still here; streaming is paused.</span><button class="pp-btn">Try again</button></div>
      <div class="pp-banner pp-banner--info">${icon('refresh-cw')}<span class="pp-banner__text">Syncing library: 18,400 of 48,213 tracks</span><div class="pp-progress" style="inline-size:120px;--pp-fill:38%"><div class="pp-progress__fill"></div></div></div>
      <div class="pp-cluster"><div class="pp-toast"><span>Added 2 tracks to the queue</span><button class="pp-toast__action">Undo</button></div></div></div>`),
    spec('Empty and no-match', `<div class="pp-empty">${icon('list-music')}<p class="pp-empty__title">This playlist is empty</p><p>Drag tracks here, or right-click a track and choose Add to playlist.</p><button class="pp-btn pp-btn--tonal">Browse albums</button></div>
      <div class="pp-empty">${icon('list-filter')}<p class="pp-empty__title">No albums match these filters</p><p>Lossless · Ambient · 1990s</p><button class="pp-btn">Clear filters</button></div>`),
  ].join('');
}

boot();
