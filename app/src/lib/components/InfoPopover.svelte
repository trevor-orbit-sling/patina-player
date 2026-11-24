<script lang="ts">
  import { tick } from 'svelte';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import type { EntityInfo, Id, Track } from '$lib/api';
  import { announcer } from '$lib/announce.svelte';
  import { counted, span } from '$lib/format';
  import { albumHref, artistHref } from '$lib/nav';
  import { player } from '$lib/player/player.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import { addToQueue, playNow } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { info } from './info.svelte';

  /*
   * Artist and album info (plan section 7): opened by clicking a name, hung from that name. What
   * the library already knows (counts, years, formats) and the actions are there at once; the
   * biography or notes arrive from the server a moment later, or not at all. 400 px wide, at most
   * 70% of the window's height, scrolling inside. Popover API, placed and flipped here (S3.26).
   */
  let panel = $state<HTMLDivElement>();
  let shown = $state.raw<{ kind: 'artist' | 'album'; id: Id } | null>(null);
  let data = $state.raw<EntityInfo | null>(null);
  let failed = $state('');
  let textFailed = $state('');
  let top = $state.raw<Track[] | null>(null);
  let expanded = $state(false);
  let anchor: HTMLElement | null = null;
  const uid = $props.id();

  async function load(kind: 'artist' | 'album', id: Id) {
    try {
      const found = await (kind === 'artist' ? api.info.artist(id) : api.info.album(id));
      if (shown?.id !== id || shown.kind !== kind) return;
      data = found;
      failed = '';
      // It holds actions, so focus goes to the first one (S3.26.3) as soon as there is one; a later refresh leaves focus alone.
      await tick();
      place();
      if (panel?.matches(':popover-open') && !panel.contains(document.activeElement)) panel.querySelector<HTMLElement>('.info__actions .pp-btn')?.focus({ preventScroll: true });
    } catch (reason) {
      if (shown?.id === id) failed = (reason as { message?: string })?.message || 'The library did not answer.';
    }
  }

  function place() {
    if (!panel || !anchor?.isConnected) return;
    const from = anchor.getBoundingClientRect();
    const box = panel.getBoundingClientRect();
    const gap = 8, edge = 5;
    const below = from.bottom + gap + box.height <= innerHeight - edge || innerHeight - from.bottom > from.top;
    const y = Math.max(edge, Math.min(innerHeight - box.height - edge, below ? from.bottom + gap : from.top - gap - box.height));
    const x = Math.max(edge, Math.min(innerWidth - box.width - edge, from.left));
    panel.style.top = `${y}px`;
    panel.style.left = `${x}px`;
    panel.style.transformOrigin = `${Math.round(Math.min(box.width, Math.max(0, from.left + Math.min(from.width, 80) / 2 - x)))}px ${below ? '0%' : '100%'}`;
  }

  /* The request is the one source of truth: opening, moving to another artist, and closing all pass through it. */
  $effect(() => {
    const request = info.request;
    if (!panel) return;
    if (!request) {
      if (panel.matches(':popover-open')) panel.hidePopover();
      return;
    }
    const sameAnchor = anchor === request.anchor;
    anchor = request.anchor;
    shown = { kind: request.kind, id: request.id };
    data = null; failed = ''; textFailed = ''; top = null; expanded = false;
    void load(request.kind, request.id);
    if (request.kind === 'artist') void api.info.topSongs(request.id, 20).then((tracks) => { if (shown?.id === request.id) top = tracks; }, () => { if (shown?.id === request.id) top = []; });
    panel.classList.toggle('is-instant', request.instant || sameAnchor);
    if (!panel.matches(':popover-open')) panel.showPopover();
    place();
    void tick().then(place);
  });
  /* The server's text arrived, or could not be fetched. */
  $effect(() => api.info.subscribe((event) => {
    if (!shown || event.kind !== shown.kind || event.id !== shown.id) return;
    if (event.error) { textFailed = event.error.message || 'The server did not answer.'; if (data) data = { ...data, loading: false }; }
    else { textFailed = ''; void load(shown.kind, shown.id); }
  }));
  $effect(() => {
    if (!shown || !panel) return;
    const watch = new ResizeObserver(place);
    watch.observe(panel);
    addEventListener('resize', place);
    return () => { watch.disconnect(); removeEventListener('resize', place); };
  });
  $effect(() => { if (shell.jumpOpen) info.close(); });

  function ontoggle(event: ToggleEvent) {
    if (event.newState !== 'closed') return;
    const back = anchor;
    const hadFocus = panel?.contains(document.activeElement) || document.activeElement === document.body;
    info.request = null;
    shown = null;
    anchor = null;
    if (hadFocus && back?.isConnected) back.focus({ preventScroll: true });
  }
  function retry() {
    if (!shown) return;
    textFailed = ''; failed = '';
    if (data) data = { ...data, loading: true };
    void load(shown.kind, shown.id);
  }
  /* An action that leaves for a page closes the popover and Now Playing with it. */
  function leave(href: string) {
    info.close();
    shell.closeNowPlaying();
    void goto(href);
  }
  const act = (run: () => unknown) => { info.close(); void run(); };
  const artistTracks = (id: Id) => api.library.trackIds({ filter: { artistId: id }, sort: { key: 'album', descending: false }, limit: 500 });
  async function shuffle(id: Id) {
    const ids = await artistTracks(id);
    for (let i = ids.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [ids[i], ids[j]] = [ids[j], ids[i]]; }
    if (ids.length) await player.playNow(ids);
    announcer.say(`Shuffling ${counted(ids.length, 'track')}`);
  }
  function similar(event: MouseEvent, id: Id) {
    if (!anchor) return;
    info.request = { kind: 'artist', id, anchor, instant: event.detail === 0 };
  }
  const facts = $derived.by(() => {
    if (!data || !shown) return [];
    if (shown.kind === 'artist') {
      const years = data.firstYear && data.lastYear ? (data.firstYear === data.lastYear ? String(data.firstYear) : `${data.firstYear} to ${data.lastYear}`) : null;
      return [counted(data.albumCount, 'album'), counted(data.trackCount, 'track'), years].filter(Boolean);
    }
    return [data.year, counted(data.trackCount, 'track'), data.durationSecs ? span(data.durationSecs) : null, data.formats.join(', ') || null].filter(Boolean);
  });
</script>

<div class="info" popover="auto" role="dialog" aria-labelledby="{uid}-name" aria-busy={!data && !failed} bind:this={panel} {ontoggle}>
  {#if shown}
    {#if failed}
      <div class="info__state" role="alert"><Icon name="triangle-alert" /><p>Can’t show this {shown.kind}. {failed}</p><button class="pp-btn" onclick={retry}>Try again</button></div>
    {:else if !data}
      <div class="info__head"><span class="pp-skel info__art"></span><div class="info__title"><span class="pp-skel info__line" style:inline-size="70%"></span><span class="pp-skel info__line" style:inline-size="45%"></span></div></div>
    {:else}
      <div class="info__head">
        {#if data.imageUrl}
          <img class={['pp-cover', 'info__art', shown.kind === 'artist' && 'pp-cover--round']} src={data.imageUrl} alt="" draggable="false" />
        {:else}
          <Cover coverId={data.coverId} class="info__art {shown.kind === 'artist' ? 'pp-cover--round' : ''}" size={72} />
        {/if}
        <div class="info__title">
          <h2 id="{uid}-name" class="pp-selectable" title={data.name}>{data.name}</h2>
          <p class="info__facts">{facts.join(' · ')}</p>
        </div>
      </div>

      <div class="info__actions" role="group" aria-label="Actions for {data.name}">
        {#if shown.kind === 'artist'}
          {@const id = data.id}
          <button class="pp-btn pp-btn--primary" onclick={() => leave(artistHref(id))}>Open artist</button>
          {#if top?.length}
            <button class="pp-btn" onclick={() => act(() => playNow(top!.map((track) => track.id)))}><Icon name="play" solid />Play top songs</button>
          {:else}
            <button class="pp-btn" aria-disabled={top === null ? 'true' : undefined} onclick={() => top !== null && act(() => playNow(() => artistTracks(id)))}><Icon name="play" solid />Play all</button>
          {/if}
          <button class="pp-btn" onclick={() => act(() => shuffle(id))}><Icon name="shuffle" />Shuffle</button>
        {:else}
          {@const id = data.id}
          <button class="pp-btn pp-btn--primary" onclick={() => leave(albumHref(id))}>Open album</button>
          <button class="pp-btn" onclick={() => act(() => player.playAlbum(id))}><Icon name="play" solid />Play</button>
          <button class="pp-btn" onclick={() => act(() => addToQueue(() => api.player.albumTrackIds(id)))}><Icon name="list-end" />Queue</button>
        {/if}
      </div>

      {#if data.loading}
        <div class="info__text" role="status" aria-label="Fetching {shown.kind === 'artist' ? 'the biography' : 'the album notes'} from the server">
          <span class="pp-skel info__line"></span><span class="pp-skel info__line"></span><span class="pp-skel info__line" style:inline-size="60%"></span>
        </div>
      {:else if textFailed}
        <div class="info__state" role="alert"><Icon name="triangle-alert" /><p>Couldn’t fetch the {shown.kind === 'artist' ? 'biography' : 'notes'}. {textFailed} Everything above still works.</p><button class="pp-btn" onclick={retry}>Try again</button></div>
      {:else if data.paragraphs.length}
        <div class={['info__text', 'pp-selectable', !expanded && 'is-clamped']} id="{uid}-text">
          {#each expanded ? data.paragraphs : data.paragraphs.slice(0, 1) as paragraph}<p>{paragraph}</p>{/each}
        </div>
        {#if data.paragraphs.length > 1 || data.paragraphs[0].length > 180}
          <button class="pp-btn pp-btn--quiet info__more" aria-expanded={expanded} aria-controls="{uid}-text" onclick={() => expanded = !expanded}>{expanded ? 'Show less' : 'Read more'}</button>
        {/if}
      {:else}
        <p class="info__none">{shown.kind === 'artist' ? 'No biography on the server.' : 'No notes for this album on the server.'}</p>
      {/if}

      {#if data.similarArtists.length}
        <div class="info__similar">
          <h3 id="{uid}-similar">Similar artists</h3>
          <ul aria-labelledby="{uid}-similar">
            {#each data.similarArtists as artist (artist.name)}
              <li>{#if artist.id}{@const id = artist.id}<button class="pp-chip" title={artist.name} onclick={(event) => similar(event, id)}><span>{artist.name}</span></button>
                {:else}<span class="pp-chip info__absent" title="{artist.name}: not in this library"><span>{artist.name}</span></span>{/if}</li>
            {/each}
          </ul>
        </div>
      {/if}

      {#if data.links.length}
        <div class="info__links" role="group" aria-label="Elsewhere">
          {#each data.links as link (link.url)}
            <button class="pp-btn pp-btn--quiet" title="Opens {link.label} in your browser" onclick={() => api.info.openExternal(link.url).catch(() => announcer.say(`Couldn’t open ${link.label}.`))}>{link.label}<span aria-hidden="true">↗</span><span class="visually-hidden">, opens in your browser</span></button>
          {/each}
        </div>
      {/if}
    {/if}
  {/if}
</div>

<style>
  .info {
    position: fixed; inset: auto; margin: 0; border: 0; inline-size: min(400px, calc(100vw - 10px)); max-block-size: 70vh; overflow-y: auto; overscroll-behavior: contain;
    padding: var(--pp-space-4); border-radius: var(--pp-radius-l); gap: var(--pp-space-3);
    background: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface);
    box-shadow: var(--pp-shadow-float), 0 0 0 1px var(--md-sys-color-outline-variant);
    font: var(--pp-text-m)/1.43 var(--pp-font-ui);
    opacity: 0; transform: scale(0.97);
    transition: opacity var(--pp-dur-pop) var(--pp-ease-out), transform var(--pp-dur-pop) var(--pp-ease-out),
      display var(--pp-dur-pop) allow-discrete, overlay var(--pp-dur-pop) allow-discrete;
  }
  .info:popover-open { display: grid; opacity: 1; transform: none; }
  @starting-style { .info:popover-open { opacity: 0; transform: scale(0.97); } }
  .info:global(.is-instant) { transition: none; }
  @media (prefers-reduced-motion: reduce) { .info { transform: none; transition-property: opacity, display, overlay; } @starting-style { .info:popover-open { transform: none; } } }
  .info__head { display: flex; align-items: center; gap: var(--pp-space-3); min-inline-size: 0; }
  .info :global(.info__art) { inline-size: 72px; block-size: 72px; flex: none; }
  .info__title { display: grid; gap: 2px; min-inline-size: 0; flex: 1; }
  h2 { font-size: var(--pp-text-l); font-weight: 650; line-height: 1.25; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; }
  .info__facts { font-size: var(--pp-text-s); color: var(--md-sys-color-on-surface-variant); font-variant-numeric: tabular-nums; }
  .info__actions, .info__links { display: flex; flex-wrap: wrap; gap: var(--pp-space-2); }
  .info__actions .pp-btn:not(.pp-btn--primary) { background: var(--md-sys-color-surface-container-highest); }
  .info__links { gap: 0; margin-inline-start: calc(var(--pp-space-3) * -1); margin-block-end: calc(var(--pp-space-2) * -1); }
  .info__links .pp-btn { font-weight: 400; color: var(--md-sys-color-on-surface-variant); gap: var(--pp-space-1); }
  .info__text { display: grid; gap: var(--pp-space-2); font-size: var(--pp-text-s); line-height: 1.55; }
  .info__text.is-clamped p { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; }
  .info__more { justify-self: start; margin-block-start: calc(var(--pp-space-2) * -1); margin-inline-start: calc(var(--pp-space-3) * -1); font-size: var(--pp-text-s); }
  .info__line { display: block; block-size: 12px; }
  .info__none { font-size: var(--pp-text-s); color: var(--md-sys-color-on-surface-variant); }
  .info__state { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: var(--pp-space-2); align-items: start; font-size: var(--pp-text-s); }
  .info__state :global(.pp-icon) { color: var(--md-sys-color-error); margin-block-start: 2px; }
  .info__state .pp-btn { grid-column: 2; justify-self: start; }
  .info__similar { display: grid; gap: var(--pp-space-2); }
  h3 { font-size: var(--pp-text-s); font-weight: 650; color: var(--md-sys-color-on-surface-variant); }
  ul { display: flex; flex-wrap: wrap; gap: var(--pp-space-2); list-style: none; padding: 0; margin: 0; }
  li { min-inline-size: 0; max-inline-size: 100%; }
  .info__similar .pp-chip { max-inline-size: 100%; }
  .info__similar .pp-chip span { overflow: hidden; text-overflow: ellipsis; }
  .info__absent { color: var(--md-sys-color-on-surface-variant); box-shadow: inset 0 0 0 1px var(--md-sys-color-outline-variant); }
</style>
