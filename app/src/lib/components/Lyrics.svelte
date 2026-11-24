<script lang="ts">
  import { onDestroy, tick, type Snippet } from 'svelte';
  import { api, type TrackLyrics } from '$lib/api';
  import { clock } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import Icon from './Icon.svelte';

  /*
   * Lyrics for the playing row, in three dresses: `panel` (the transport's popover), `split` (beside
   * the shrunk cover in Now Playing) and `immersive` (the whole window, over the blurred cover).
   * Behaviour is the same in all three (plan section 3): the current line is marked and kept 40% of
   * the way down; scrolling by hand pauses that and offers "Back to current line", which also comes
   * back by itself after 5 s; a line seeks when clicked, or with Up/Down and Enter; timing nudges
   * by half a second and is remembered for the track.
   */
  let { queueId, variant = 'panel', tools }: { queueId: string; variant?: 'panel' | 'split' | 'immersive'; tools?: Snippet } = $props();
  const identity = $derived(queueId);
  let lyrics = $state.raw<TrackLyrics | null>(null);
  let loading = $state(true);
  let loadError = $state(false);
  let saveError = $state(false);
  let saving = $state(false);
  let reload = $state(0);
  let scroll = $state<HTMLDivElement>();
  let following = $state(true);
  /* Where our own scrolling last put the list. A scroll event anywhere else is the user's. */
  let scrollTarget: number | null = null;
  let glide = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const position = $derived(player.positionSecs);
  const offset = $derived((lyrics?.offsetMs ?? 0) + (lyrics?.adjustmentMs ?? 0));
  const IDLE_MS = 5000;

  $effect(() => {
    const id = identity;
    void reload;
    const request = { live: true };
    lyrics = null;
    loading = true;
    loadError = false;
    saveError = false;
    following = true;
    scrollTarget = null;
    cursor = -1;
    clearTimeout(timer);
    void api.player.lyrics(id).then((data) => {
      if (request.live) lyrics = data;
    }).catch(() => {
      if (request.live) loadError = true;
    }).finally(() => {
      if (request.live) loading = false;
    });
    return () => { request.live = false; };
  });
  onDestroy(() => { clearTimeout(timer); cancelAnimationFrame(glide); });

  const current = $derived.by(() => {
    if (!lyrics?.synced) return -1;
    const time = position * 1000 + offset + 0.01;
    let lo = 0;
    let hi = lyrics.lines.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if ((lyrics.lines[mid].start ?? Infinity) <= time) lo = mid + 1;
      else hi = mid;
    }
    return lo - 1;
  });

  /* Keep the current line 40% of the way down. A short glide, or a jump under reduced motion. */
  function scrollTo(viewport: HTMLDivElement, top: number) {
    cancelAnimationFrame(glide);
    const from = viewport.scrollTop;
    const to = Math.max(0, Math.min(top, viewport.scrollHeight - viewport.clientHeight));
    const set = (value: number) => { viewport.scrollTop = value; scrollTarget = viewport.scrollTop; };
    if (Math.abs(to - from) < 2 || matchMedia('(prefers-reduced-motion: reduce)').matches) return set(to);
    const began = performance.now();
    const step = (now: number) => {
      if (!following || scroll !== viewport) return;
      const t = Math.min(1, (now - began) / 220);
      set(from + (to - from) * (1 - (1 - t) ** 3));
      if (t < 1) glide = requestAnimationFrame(step);
    };
    glide = requestAnimationFrame(step);
  }
  $effect(() => {
    if (!following || !scroll || current < 0) return;
    const viewport = scroll;
    const index = current;
    void variant;
    void tick().then(() => {
      if (!following || scroll !== viewport || current !== index) return;
      const line = viewport.querySelector<HTMLElement>('[aria-current="true"]');
      if (line) scrollTo(viewport, line.offsetTop + line.offsetHeight / 2 - viewport.clientHeight * 0.4);
    });
  });

  function pauseFollow() {
    if (!lyrics?.synced) return;
    following = false;
    cancelAnimationFrame(glide);
    clearTimeout(timer);
    timer = setTimeout(() => { following = true; }, IDLE_MS);
  }
  function follow() {
    clearTimeout(timer);
    following = true;
  }

  function seek(start: number) {
    follow();
    player.seek(Math.min(player.current?.track.durationSecs ?? Infinity, Math.max(0, (start - offset) / 1000)));
  }

  /* One tab stop for all the lines: Up and Down move a cursor through them, Enter seeks. */
  let cursor = $state(-1);
  const tabStop = $derived(cursor >= 0 ? cursor : Math.max(0, current));
  function lineKeys(event: KeyboardEvent, index: number) {
    const count = lyrics?.lines.length ?? 0;
    const to = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: count - 1 }[event.key];
    if (to === undefined || to < 0 || to >= count) return;
    event.preventDefault();
    cursor = to;
    pauseFollow();
    void tick().then(() => scroll?.querySelector<HTMLElement>(`.line[data-index="${to}"]`)?.focus());
  }

  async function adjust(delta: number) {
    if (!lyrics || saving) return;
    const id = identity;
    saving = true;
    try {
      const adjustmentMs = await api.player.adjustLyrics(id, delta);
      if (identity === id && lyrics) lyrics = { ...lyrics, adjustmentMs };
      saveError = false;
    } catch {
      saveError = true;
    } finally {
      saving = false;
    }
  }
</script>

<section class={['pp-lyrics', `pp-lyrics--${variant}`]} aria-label="Lyrics" aria-busy={loading}>
  <header>
    <h2>Lyrics</h2>
    {#if lyrics && !lyrics.synced}<span class="tag">Not synced</span>{/if}
    <span class="gap"></span>
    {#if lyrics?.synced}
      <div class="timing" role="group" aria-label="Lyric timing">
        <button class="pp-icon-btn" aria-label="Delay lyrics by half a second" title="Delay lyrics by 0.5 s" aria-disabled={saving} onclick={() => adjust(-500)}><Icon name="minus" /></button>
        <output aria-label="Lyric timing adjustment">{lyrics.adjustmentMs > 0 ? '+' : ''}{(lyrics.adjustmentMs / 1000).toFixed(1)} s</output>
        <button class="pp-icon-btn" aria-label="Show lyrics half a second earlier" title="Show lyrics 0.5 s earlier" aria-disabled={saving} onclick={() => adjust(500)}><Icon name="plus" /></button>
      </div>
    {/if}
    {@render tools?.()}
  </header>
  {#if loading}
    <div class="status" role="status" aria-label="Looking for lyrics">
      <span class="pp-skel skel" style:inline-size="62%"></span><span class="pp-skel skel" style:inline-size="78%"></span><span class="pp-skel skel" style:inline-size="48%"></span>
    </div>
  {:else if loadError}
    <div class="status"><p role="status">Couldn’t load lyrics. The song carries on playing.</p><button class="pp-btn" onclick={() => reload++}>Try again</button></div>
  {:else if lyrics}
    {#if saveError}<p class="status status--inline" role="status">Couldn’t save the timing adjustment.</p>{/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (the scroll region needs keyboard scrolling) -->
    <div class="lines" bind:this={scroll} tabindex={lyrics.synced ? -1 : 0} role="region" aria-label="Lyric lines"
      onscroll={(event) => { if (scrollTarget !== event.currentTarget.scrollTop) pauseFollow(); }}
      onwheel={pauseFollow} ontouchmove={pauseFollow}
      onkeydown={(event) => { if (['PageUp', 'PageDown'].includes(event.key)) pauseFollow(); }}
      onpointerdown={(event) => { if (event.target === scroll) pauseFollow(); }}>
      {#if lyrics.synced}
        {#each lyrics.lines as line, index}
          <button class="line" dir="auto" data-index={index} aria-current={index === current ? 'true' : undefined} tabindex={index === tabStop ? 0 : -1}
            title="Seek to {clock(Math.max(0, ((line.start ?? 0) - offset) / 1000))}"
            onkeydown={(event) => lineKeys(event, index)} onfocus={() => cursor = index}
            onclick={() => seek(line.start ?? 0)}>{line.value || '♪'}</button>
        {/each}
      {:else}
        <p class="plain pp-selectable" dir="auto">{lyrics.lines.map((line) => line.value).join('\n')}</p>
      {/if}
    </div>
    {#if lyrics.synced && !following}
      <div class="follow"><button class="pp-btn" onclick={follow}><Icon name="corner-down-left" />Back to current line</button></div>
    {/if}
  {:else}
    <div class="status"><p class="status__title">No lyrics for this song</p><p>Checked the server and the file’s own tags.</p></div>
  {/if}
</section>

<style>
  .pp-lyrics { container-type: size; position: relative; display: flex; flex-direction: column; min-block-size: 0; block-size: 100%; inline-size: 100%; overflow: hidden; }
  header { display: flex; align-items: center; gap: var(--pp-space-3); min-block-size: 40px; flex: none; }
  h2 { font-size: var(--pp-text-l); font-weight: 650; }
  .gap { flex: 1; }
  .tag { font-size: var(--pp-text-xs); color: var(--md-sys-color-on-surface-variant); }
  .timing { display: flex; align-items: center; gap: var(--pp-space-1); white-space: nowrap; font-size: var(--pp-text-xs); font-variant-numeric: tabular-nums; }
  .timing output { min-inline-size: 6ch; text-align: center; }
  .lines { position: relative; overflow-y: auto; overscroll-behavior: contain; min-block-size: 0; flex: 1; scrollbar-width: thin; }
  .line {
    display: block; inline-size: 100%; text-align: start; border-radius: var(--pp-radius-s); padding: var(--pp-space-2);
    min-block-size: 36px; white-space: pre-wrap; overflow-wrap: anywhere; text-wrap: pretty;
    color: var(--pp-lyric-rest); transition: color var(--pp-dur-pop) var(--pp-ease-out);
  }
  .line:hover { background: var(--pp-state-hover); color: var(--md-sys-color-on-surface); }
  .line[aria-current="true"] { font-weight: 650; color: var(--md-sys-color-on-surface); }
  .plain { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.6; padding: var(--pp-space-2); }
  .status { display: grid; gap: var(--pp-space-2); justify-items: start; padding: var(--pp-space-4) var(--pp-space-2); color: var(--md-sys-color-on-surface-variant); }
  .status--inline { padding-block: var(--pp-space-1); }
  .status__title { color: var(--md-sys-color-on-surface); font-weight: 650; }
  .skel { display: block; block-size: 18px; }
  .follow { position: absolute; inset-block-end: var(--pp-space-3); inset-inline: 0; display: grid; justify-items: center; pointer-events: none; }
  .follow .pp-btn { pointer-events: auto; box-shadow: var(--pp-shadow-float); }

  /* The transport's popover: a small floating panel. */
  .pp-lyrics--panel { border-radius: var(--pp-radius-l); background: var(--md-sys-color-surface-container-low); padding: var(--pp-space-2) var(--pp-space-3) var(--pp-space-3); --pp-lyric-rest: var(--md-sys-color-on-surface-variant); }
  .pp-lyrics--panel .line[aria-current="true"] { color: var(--md-sys-color-primary); background: var(--md-sys-color-surface-container-high); }

  /* Split: beside the shrunk cover. Current line 28/36, the rest quieter. */
  .pp-lyrics--split { --pp-lyric-rest: color-mix(in srgb, var(--md-sys-color-on-surface) 60%, transparent); }
  .pp-lyrics--split .line { font-size: var(--pp-text-xl); line-height: 1.5; padding-block: 6px; }
  .pp-lyrics--split .line[aria-current="true"] { font-size: var(--pp-text-2xl); line-height: 1.286; font-weight: 600; }
  .pp-lyrics--split .plain { font-size: var(--pp-text-l); }

  /* Immersive: the whole window. Current line 32/44, the rest 24/36 at 55%. */
  .pp-lyrics--immersive { --pp-lyric-rest: color-mix(in srgb, var(--md-sys-color-on-surface) 55%, transparent); max-inline-size: 980px; margin-inline: auto; }
  .pp-lyrics--immersive .line { font-size: 1.5rem; line-height: 1.5; padding: var(--pp-space-2) var(--pp-space-3); font-weight: 550; }
  .pp-lyrics--immersive .line[aria-current="true"] { font-size: 2rem; line-height: 1.375; font-weight: 700; }
  .pp-lyrics--immersive .plain { font-size: var(--pp-text-xl); }
  .pp-lyrics--immersive .lines, .pp-lyrics--split .lines { padding-block: 34cqh 50cqh; mask-image: linear-gradient(transparent, var(--md-sys-color-scrim) 32px, var(--md-sys-color-scrim) calc(100% - 64px), transparent); }
</style>
