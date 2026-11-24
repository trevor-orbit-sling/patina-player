<script lang="ts">
  import { tick } from 'svelte';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import type { Id, SearchResults } from '$lib/api';
  import { counted } from '$lib/format';
  import { albumHref, artistHref, genreHref, playlistHref } from '$lib/nav';
  import { player } from '$lib/player/player.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import { theme } from '$lib/theme/theme.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import { addToQueue, playNext, playNow } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { jumpTimings, markMatch, scoreAction, type JumpAction } from './jump';
  import Kbd from './Kbd.svelte';

  /*
   * Jump (roadmap 1.4), built to ui-craft specs/command-menu.md. Focus never leaves the input; the
   * highlighted row is aria-activedescendant. Nothing here animates: it is opened all day.
   * The library ranks its own results (LibraryApi.search); this component groups them, adds the
   * actions, and remembers what you jumped to.
   */
  type Kind = 'artist' | 'album' | 'track' | 'playlist' | 'genre';
  interface Recent { kind: Kind; id: Id; title: string; sub: string; coverId: Id | null; albumId?: Id }
  interface Row {
    key: string;
    title: string;
    sub: string;
    coverId?: Id | null;
    round?: boolean;
    glyph?: string;
    /** Enter. */
    open: () => void;
    /** Shift, Ctrl and Alt+Enter act on these tracks. Actions have none: every Enter runs them. */
    tracks?: () => Promise<Id[]>;
    recent?: Recent;
  }
  interface Group { name: string; rows: Row[] }
  const GLYPH: Record<Kind, string> = { artist: 'mic-vocal', album: 'disc-3', track: 'music', playlist: 'list-music', genre: 'tags' };

  let dialog: HTMLDialogElement;
  let input = $state<HTMLInputElement>();
  let listEl = $state<HTMLDivElement>();
  let value = $state('');
  let results = $state.raw<SearchResults | null>(null);
  let failed = $state('');
  let selectedKey = $state('');
  /** The user chose a row themselves (arrows or pointer): keep it across refreshes while it exists. */
  let moved = false;
  let pressedBackdrop = false;
  let opener: Element | null = null;
  let serial = 0;

  const settingsSections = [['server', 'Server'], ['appearance', 'Appearance'], ['general', 'General'], ['playback', 'Playback'], ['now-playing', 'Now Playing'], ['shortcuts', 'Shortcuts']];
  const places = [['/', 'Home', 'house'], ['/albums', 'Albums', 'disc-3'], ['/artists', 'Artists', 'mic-vocal'], ['/album-artists', 'Album artists', 'users'], ['/genres', 'Genres', 'tags'], ['/tracks', 'Tracks', 'music'], ['/playlists', 'Playlists', 'list-music']];
  const actions = $derived<JumpAction[]>([
    { id: 'shuffle-all', title: 'Shuffle all', keywords: 'random play everything library', glyph: 'shuffle', run: () => void player.shuffleAll() },
    theme.payload?.mode === 'light'
      ? { id: 'mode', title: 'Switch to dark mode', keywords: 'toggle theme night appearance', glyph: 'moon', run: () => void theme.set({ mode: 'dark' }) }
      : { id: 'mode', title: 'Switch to light mode', keywords: 'toggle theme dark day appearance', glyph: 'sun', run: () => void theme.set({ mode: 'light' }) },
    { id: 'now-playing', title: 'Open Now Playing', keywords: 'expanded full cover view', glyph: 'maximize-2', run: () => shell.openNowPlaying(true) },
    { id: 'queue', title: shell.queueOpen ? 'Hide the queue' : 'Show the queue', keywords: 'panel next up', glyph: 'panel-right', run: () => shell.toggleQueue(true) },
    { id: 'play-pause', title: player.playing ? 'Pause' : 'Play', keywords: 'resume stop toggle', glyph: player.playing ? 'pause' : 'play', run: () => void player.toggle() },
    { id: 'next', title: 'Next track', keywords: 'skip forward', glyph: 'skip-forward', run: () => void player.next() },
    { id: 'previous', title: 'Previous track', keywords: 'skip back', glyph: 'skip-back', run: () => void player.previous() },
    ...settingsSections.map(([id, label]): JumpAction => ({ id: `settings-${id}`, title: `Open settings: ${label}`, keywords: `preferences options ${id === 'server' ? 'sign in connection account login' : id === 'appearance' ? 'theme colours colors font' : ''}`, glyph: 'settings', run: () => void goto(`/settings?section=${id}`) })),
    ...places.map(([href, label, glyph]): JumpAction => ({ id: `go-${href}`, title: `Go to ${label}`, keywords: 'page browse library', glyph, run: () => void goto(href) })),
  ]);

  function row(kind: Kind, entry: Recent): Row {
    const { id, title, sub, coverId } = entry;
    const base = { key: `${kind}:${id}`, title, sub, recent: entry };
    switch (kind) {
      case 'artist': return { ...base, coverId, round: true, glyph: GLYPH.artist, open: () => void goto(artistHref(id)), tracks: () => api.library.trackIds({ filter: { artistId: id }, sort: { key: 'album', descending: false }, limit: 500 }) };
      case 'album': return { ...base, coverId, glyph: GLYPH.album, open: () => void goto(albumHref(id)), tracks: () => api.player.albumTrackIds(id) };
      case 'track': return { ...base, coverId, glyph: GLYPH.track, open: () => void goto(albumHref(entry.albumId ?? '', id)), tracks: async () => [id] };
      case 'playlist': return { ...base, glyph: GLYPH.playlist, open: () => void goto(playlistHref(id)), tracks: () => api.library.trackIds({ filter: { playlistId: id }, limit: 500 }) };
      case 'genre': return { ...base, glyph: GLYPH.genre, open: () => void goto(genreHref(id)), tracks: () => api.library.trackIds({ filter: { genreId: id }, limit: 500 }) };
    }
  }
  const actionRow = (action: JumpAction): Row => ({ key: `action:${action.id}`, title: action.title, sub: 'Action', glyph: action.glyph, open: action.run });

  const recents = $derived(prefs.get<{ recent: Recent[] }>('jump', { recent: [] }).recent);
  const groups = $derived.by<Group[]>(() => {
    const q = value.trim();
    if (!q) {
      return [
        { name: 'Recent', rows: recents.map((entry) => row(entry.kind, entry)) },
        { name: 'Actions', rows: actions.slice(0, recents.length ? 4 : 7).map(actionRow) },
      ].filter((group) => group.rows.length);
    }
    const found = results;
    const hits = actions.map((action) => ({ action, score: scoreAction(action, q) })).filter((hit) => hit.score > 0).sort((a, b) => b.score - a.score).slice(0, 5);
    const out: Group[] = [];
    if (found) {
      const artists = found.artists.map((a) => row('artist', { kind: 'artist', id: a.id, title: a.name, sub: `Artist · ${counted(a.albumCount, 'album')}`, coverId: a.coverId }));
      const albums = found.albums.map((a) => row('album', { kind: 'album', id: a.id, title: a.title, sub: `Album · ${a.artist}${a.year ? ` · ${a.year}` : ''}`, coverId: a.coverId }));
      const tracks = found.tracks.map((t) => row('track', { kind: 'track', id: t.id, title: t.title, sub: `Track · ${t.artist} · ${t.album}`, coverId: t.coverId, albumId: t.albumId }));
      const playlists = found.playlists.map((p) => row('playlist', { kind: 'playlist', id: p.id, title: p.name, sub: `Playlist · ${counted(p.trackCount, 'track')}`, coverId: null }));
      const genres = found.genres.map((g) => row('genre', { kind: 'genre', id: g.id, title: g.name, sub: `Genre · ${counted(g.albumCount, 'album')}`, coverId: null }));
      /* The library names its best match; if it has no opinion, the first row of the first group is it. */
      const all = [...artists, ...albums, ...tracks, ...playlists, ...genres];
      const top = (found.top ? all.find((entry) => entry.key === `${found.top!.kind}:${found.top!.item.id}`) : undefined) ?? all[0];
      /* A strong action match ("shuf") outranks a weak library match as the top hit. */
      const best = hits[0] && hits[0].score >= 3 && !all.some((entry) => entry.title.toLowerCase().startsWith(q.toLowerCase())) ? actionRow(hits[0].action) : top;
      if (best) out.push({ name: 'Top hit', rows: [best] });
      const rest = (rows: Row[], limit: number) => rows.filter((entry) => entry.key !== best?.key).slice(0, limit);
      for (const [name, rows, limit] of [['Artists', artists, 3], ['Albums', albums, 3], ['Tracks', tracks, 5], ['Playlists', playlists, 3], ['Genres', genres, 3]] as const) {
        const kept = rest(rows, limit);
        if (kept.length) out.push({ name, rows: kept });
      }
      const acts = rest(hits.map((hit) => actionRow(hit.action)), 5);
      if (acts.length) out.push({ name: 'Actions', rows: acts });
    } else if (hits.length) {
      out.push({ name: 'Actions', rows: hits.map((hit) => actionRow(hit.action)) });
    }
    return out;
  });
  const rows = $derived(groups.flatMap((group) => group.rows));
  /** The first row unless the user's own choice is still in the list (roadmap: selection survives a refresh). */
  const active = $derived(Math.max(0, rows.findIndex((entry) => entry.key === selectedKey)));
  const waiting = $derived(value.trim() !== '' && results?.query.trim() !== value.trim() && !failed);

  $effect(() => {
    if (shell.jumpOpen && !dialog.open) {
      value = '';
      results = null;
      failed = '';
      selectedKey = '';
      moved = false;
      opener = document.activeElement;
      dialog.showModal();
    } else if (!shell.jumpOpen && dialog.open) dialog.close();
  });

  /* The page behind is inert while Jump is open, so the dialog's own focus restore finds nothing to
     focus. Put focus back ourselves once the page is live again. */
  async function onclose() {
    shell.jumpOpen = false;
    await tick();
    if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
  }

  function oninput() {
    const mine = ++serial;
    const started = performance.now();
    const q = value;
    if (!moved || !rows.some((entry) => entry.key === selectedKey)) { selectedKey = ''; moved = false; }
    if (!q.trim()) { results = null; failed = ''; return; }
    api.library.search(q, { limit: 5 }).then(async (found) => {
      if (mine !== serial) return; // a later keystroke already asked
      results = found;
      failed = '';
      await tick();
      jumpTimings.push(performance.now() - started);
      if (jumpTimings.length > 200) jumpTimings.shift();
      if (!moved) listEl?.scrollTo({ top: 0 });
    }).catch((reason) => { if (mine === serial) failed = reason instanceof Error ? reason.message : String(reason); });
  }

  function select(index: number, scroll: boolean) {
    const entry = rows[index];
    if (!entry) return;
    selectedKey = entry.key;
    moved = true;
    if (!scroll) return;
    void tick().then(() => {
      const el = listEl?.querySelector<HTMLElement>(`[data-i="${index}"]`);
      const heading = el?.previousElementSibling;
      if (heading?.classList.contains('pp-jump__group')) heading.scrollIntoView({ block: 'nearest' });
      el?.scrollIntoView({ block: 'nearest' });
    });
  }
  function groupStep(step: 1 | -1) {
    if (!groups.length) return;
    let at = 0;
    let count = 0;
    const starts = groups.map((group) => { const start = count; count += group.rows.length; return start; });
    for (let g = 0; g < starts.length; g++) if (active >= starts[g]) at = g;
    select(starts[(at + step + starts.length) % starts.length], true);
  }

  function remember(entry: Row) {
    if (!entry.recent) return;
    const next = [entry.recent, ...recents.filter((old) => `${old.kind}:${old.id}` !== entry.key)].slice(0, 6);
    prefs.set('jump', { recent: next });
  }
  function run(entry: Row | undefined, event: { shiftKey: boolean; ctrlKey: boolean; altKey: boolean }) {
    if (!entry) return;
    remember(entry);
    dialog.close();
    if (!entry.tracks) entry.open();
    else if (event.shiftKey) void playNow(entry.tracks);
    else if (event.ctrlKey) void playNext(entry.tracks);
    else if (event.altKey) void addToQueue(entry.tracks);
    else entry.open();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.isComposing || event.keyCode === 229) return; // Enter is confirming an IME candidate, not choosing a row
    const last = rows.length - 1;
    const plain = !event.ctrlKey && !event.metaKey;
    let handled = true;
    if (event.key === 'ArrowDown' && event.altKey) groupStep(1);
    else if (event.key === 'ArrowUp' && event.altKey) groupStep(-1);
    else if (event.key === 'ArrowDown' && plain) select(Math.min(last, active + 1), true);
    else if (event.key === 'ArrowUp' && plain) select(Math.max(0, active - 1), true);
    else if (event.key === 'PageDown') select(Math.min(last, active + 6), true);
    else if (event.key === 'PageUp') select(Math.max(0, active - 6), true);
    else if (event.key === 'Home' && event.ctrlKey) select(0, true);
    else if (event.key === 'End' && event.ctrlKey) select(last, true);
    // Shift+Tab arrives from GTK as ISO_Left_Tab, which WebKit reports as key "Unidentified": go by the physical key too.
    else if (event.key === 'Tab' || event.code === 'Tab') groupStep(event.shiftKey ? -1 : 1);
    else if (event.key === 'Enter') run(rows[active], event);
    else handled = false;
    if (handled) event.preventDefault();
  }

  /* Hover selects on pointer move, not enter: a list that scrolls under a still mouse leaves the highlight alone. */
  function onpointermove(event: PointerEvent) {
    const el = (event.target as Element).closest<HTMLElement>('.pp-jump__row');
    if (el && Number(el.dataset.i) !== active) select(Number(el.dataset.i), false);
  }
  function onclick(event: MouseEvent) {
    const el = (event.target as Element).closest<HTMLElement>('.pp-jump__row');
    if (el) run(rows[Number(el.dataset.i)], event);
    else input?.focus();
  }
  const startOf = (g: number) => groups.slice(0, g).reduce((sum, group) => sum + group.rows.length, 0);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} class="pp-jump pp-app" aria-label="Jump" {onclose}
  onpointerdown={(event) => (pressedBackdrop = event.target === dialog)} onclick={(event) => event.target === dialog && pressedBackdrop && dialog.close()}>
  <label class="visually-hidden" for="pp-jump-input">Jump to an artist, album, track or action</label>
  <div class="pp-jump__input">
    <Icon name="search" size="l" />
    <!-- svelte-ignore a11y_autofocus -->
    <input id="pp-jump-input" bind:this={input} type="text" role="combobox" aria-autocomplete="list" aria-expanded="true" aria-controls="pp-jump-list"
      aria-activedescendant={rows.length ? `pp-jump-o${active}` : undefined} autocomplete="off" autocorrect="off" spellcheck="false" autofocus
      placeholder="Jump to an artist, album, track or action" bind:value {oninput} {onkeydown} />
    <Kbd keys="Esc" />
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="pp-jump__list" id="pp-jump-list" bind:this={listEl} role="listbox" aria-label="Results" tabindex="-1" {onpointermove} {onclick}>
    {#if failed}
      <div class="pp-jump__empty" role="alert"><strong>Search isn’t answering</strong>{failed} Actions still work; try the search again in a moment.</div>
    {/if}
    {#each groups as group, g (group.name)}
      <div role="group" aria-labelledby="pp-jump-g{g}">
        <div class="pp-jump__group" id="pp-jump-g{g}" aria-hidden="true">{group.name}</div>
        {#each group.rows as entry, r (entry.key)}
          {@const i = startOf(g) + r}
          {@const [before, match, after] = markMatch(entry.title, value)}
          <div class={['pp-jump__row', group.name === 'Top hit' && 'pp-jump__row--top']} role="option" id="pp-jump-o{i}" data-i={i} aria-selected={i === active}>
            {#if entry.coverId !== undefined && (entry.coverId !== null || !entry.glyph)}
              <Cover coverId={entry.coverId} class={entry.round ? 'pp-cover--round' : ''} />
            {:else}
              <span class="pp-jump__glyph"><Icon name={entry.glyph ?? 'music'} /></span>
            {/if}
            <span class="pp-jump__text">
              <span class="pp-jump__title">{before}{#if match}<mark>{match}</mark>{/if}{after}</span>
              <span class="pp-jump__sub">{entry.sub}</span>
            </span>
            <span class="pp-jump__keys" aria-hidden="true">
              {#if entry.tracks}
                <span class="pp-jump__key"><Kbd keys="↵" />Open</span><span class="pp-jump__key"><Kbd keys="Shift ↵" />Play</span>
              {:else}
                <span class="pp-jump__key"><Kbd keys="↵" />Run</span>
              {/if}
            </span>
          </div>
        {/each}
      </div>
    {/each}
    {#if !groups.length && !failed && !waiting}
      <div class="pp-jump__empty"><strong>Nothing matches “{value.trim()}”</strong>Check the spelling, or try an artist name.</div>
    {/if}
  </div>
  <div class="pp-jump__foot">
    <span aria-hidden="true"><Kbd keys="↵" />Open</span><span aria-hidden="true"><Kbd keys="Shift ↵" />Play now</span>
    <span aria-hidden="true"><Kbd keys="Ctrl ↵" />Play next</span><span aria-hidden="true"><Kbd keys="Alt ↵" />Add to queue</span>
    <span class="pp-jump__count" role="status">{waiting ? '' : value.trim() ? (rows.length ? counted(rows.length, 'result') : 'No results') : ''}</span>
  </div>
</dialog>
