<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { api, type TrackLyrics } from '$lib/api';
  import { clock } from '$lib/format';
  import { player } from '$lib/player/player.svelte';

  let { queueId }: { queueId: string } = $props();
  const identity = $derived(queueId);
  let lyrics = $state.raw<TrackLyrics | null>(null);
  let loading = $state(true);
  let loadError = $state(false);
  let saveError = $state(false);
  let saving = $state(false);
  let reload = $state(0);
  let scroll = $state<HTMLDivElement>();
  let following = $state(true);
  let scrollTarget: number | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const position = $derived(player.positionSecs);
  const offset = $derived((lyrics?.offsetMs ?? 0) + (lyrics?.adjustmentMs ?? 0));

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
  onDestroy(() => clearTimeout(timer));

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

  $effect(() => {
    if (!following || !scroll || current < 0) return;
    const viewport = scroll;
    const index = current;
    void tick().then(() => {
      if (!following || scroll !== viewport || current !== index) return;
      const line = viewport.querySelector<HTMLElement>('[aria-current="true"]');
      if (!line) return;
      viewport.scrollTop = line.offsetTop - (viewport.clientHeight - line.offsetHeight) / 2;
      scrollTarget = viewport.scrollTop;
    });
  });

  function pauseFollow() {
    if (!lyrics?.synced) return;
    following = false;
    clearTimeout(timer);
    timer = setTimeout(() => { following = true; }, 4000);
  }

  function follow() {
    clearTimeout(timer);
    following = true;
  }

  function seek(start: number) {
    follow();
    player.seek(Math.min(player.current?.track.durationSecs ?? Infinity, Math.max(0, (start - offset) / 1000)));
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

<section class="pp-lyrics" aria-label="Lyrics" aria-busy={loading}>
  <header>
    <h2>Lyrics</h2>
    {#if lyrics?.synced}
      <div class="timing" role="group" aria-label="Lyric timing">
        <button class="pp-btn pp-btn--quiet" aria-label="Delay lyrics by half a second" title="Delay lyrics by 0.5 s" aria-disabled={saving} onclick={() => adjust(-500)}>−</button>
        <output aria-label="Lyric timing adjustment">{lyrics.adjustmentMs > 0 ? '+' : ''}{(lyrics.adjustmentMs / 1000).toFixed(1)} s</output>
        <button class="pp-btn pp-btn--quiet" aria-label="Show lyrics half a second earlier" title="Show lyrics 0.5 s earlier" aria-disabled={saving} onclick={() => adjust(500)}>+</button>
      </div>
    {/if}
  </header>
  {#if loading}
    <p class="status" role="status">Looking for lyrics…</p>
  {:else if loadError}
    <div class="status"><p role="status">Can’t load lyrics for this track.</p><button class="pp-btn" onclick={() => reload++}>Try again</button></div>
  {:else if lyrics}
    {#if saveError}<p class="status" role="status">Couldn’t save the timing adjustment.</p>{/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (the scroll region needs keyboard scrolling) -->
    <div class="lines" bind:this={scroll} tabindex="0" role="region" aria-label="Lyric lines"
      onscroll={(event) => {
        if (scrollTarget === event.currentTarget.scrollTop) scrollTarget = null;
        else pauseFollow();
      }}
      onwheel={pauseFollow} ontouchmove={pauseFollow}
      onkeydown={(event) => { if (['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End'].includes(event.key)) pauseFollow(); }}
      onfocusin={(event) => { if ((event.target as HTMLElement).matches(':focus-visible')) pauseFollow(); }}
      onpointerdown={(event) => { if (event.target === scroll) pauseFollow(); }}>
      {#if lyrics.synced}
        {#each lyrics.lines as line, index}
          <button class="line" aria-current={index === current ? 'true' : undefined}
            title="Seek to {clock(Math.max(0, ((line.start ?? 0) - offset) / 1000))}"
            onclick={() => seek(line.start ?? 0)}>{line.value || '♪'}</button>
        {/each}
      {:else}
        <p class="plain pp-selectable">{lyrics.lines.map((line) => line.value).join('\n')}</p>
      {/if}
    </div>
    {#if lyrics.synced}
      <div class="follow"><button class="pp-btn pp-btn--quiet" aria-disabled={following} onclick={follow}>Follow playback</button></div>
    {/if}
  {:else}
    <p class="status">No lyrics for this track.</p>
  {/if}
</section>

<style>
  .pp-lyrics { display: flex; flex-direction: column; min-block-size: 0; block-size: 100%; inline-size: 100%; overflow: hidden; border-radius: var(--pp-radius-l); background: var(--md-sys-color-surface-container-low); }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--pp-space-2); padding: var(--pp-space-2) var(--pp-space-4); }
  h2 { font-size: var(--pp-text-l); font-weight: 650; }
  .timing { display: flex; align-items: center; gap: var(--pp-space-1); white-space: nowrap; font-size: var(--pp-text-xs); }
  .timing output { min-inline-size: 5ch; text-align: center; }
  .lines { position: relative; overflow: auto; overscroll-behavior: contain; min-block-size: 0; flex: 1; padding: var(--pp-space-2) var(--pp-space-4); }
  .line { display: block; inline-size: 100%; text-align: start; border: 0; border-radius: var(--pp-radius-s); background: none; padding: var(--pp-space-2); color: var(--md-sys-color-on-surface-variant); min-block-size: 36px; white-space: pre-wrap; overflow-wrap: anywhere; }
  .line:hover { background: var(--pp-state-hover); }
  .line[aria-current="true"] { font-weight: 650; color: var(--md-sys-color-primary); background: var(--md-sys-color-surface-container-high); }
  .plain { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.6; }
  .status { padding: var(--pp-space-4); color: var(--md-sys-color-on-surface-variant); }
  .status button { margin-block-start: var(--pp-space-2); }
  .follow { display: flex; justify-content: end; padding: var(--pp-space-1) var(--pp-space-2); }
</style>
