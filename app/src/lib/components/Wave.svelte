<script lang="ts">
  import { api } from '$lib/api';
  import { clock } from '$lib/format';

  /* The waveform is the seek slider: arrows seek 5 s, Page keys 30 s, Home goes to the start.
     A shared SVG gradient tints the bars up to the playhead. `plain` draws the same slider as a
     4 px bar and asks for no waveform at all (Settings > Appearance > Progress bar style). */
  let { trackId, queueId = trackId, positionSecs, durationSecs, onseek, decorative = false, plain = false, class: extra = '' }: {
    trackId: string; queueId?: string; positionSecs: number; durationSecs: number; onseek?: (secs: number) => void; decorative?: boolean; plain?: boolean; class?: string;
  } = $props();

  let el = $state<HTMLDivElement>();
  let width = $state(0);
  let drag = $state<{ pointer: number; queueId: string; seconds: number } | null>(null);
  const identity = $derived(queueId);
  const dragging = $derived(drag?.queueId === identity);
  const displayed = $derived(dragging && drag ? drag.seconds : positionSecs);
  const progress = $derived(durationSecs > 0 ? Math.min(1, displayed / durationSecs) : 0);

  /* Until analysis finishes, the same slider renders a plain progress bar. */
  let all = $state.raw<number[] | null>(null);
  $effect(() => {
    const id = identity;
    let live = true;
    let received = false;
    all = null;
    if (plain) return;
    const unsubscribe = api.player.subscribeWaveform(({ queueId, waveform }) => {
      if (id !== queueId) return;
      received = true;
      all = waveform?.peaks ?? null;
    });
    void api.player.waveform(id).then((wave) => {
      if (live && !received) all = wave?.peaks ?? null;
    }).catch(() => { /* the plain bar still seeks */ });
    return () => { live = false; unsubscribe(); };
  });

  const gradientId = $props.id();
  const bars = $derived.by(() => {
    const peaks = all;
    if (!peaks?.length) return [];
    const bar = extra.includes('pp-wave--xl') ? 3 : 2;
    const step = bar + 2;
    const count = Math.floor(width / step);
    return Array.from({ length: count }, (_, index) => {
      const from = Math.floor((index / count) * peaks.length);
      const to = Math.max(from + 1, Math.floor(((index + 1) / count) * peaks.length));
      const height = Math.max(4, Math.max(...peaks.slice(from, to)) * 100);
      return { x: index * step, y: (100 - height) / 2, width: bar, height };
    });
  });

  $effect(() => {
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => (width = entry.contentRect.width));
    observer.observe(el);
    return () => observer.disconnect();
  });

  function pointerSeconds(event: PointerEvent) {
    const box = el!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) * durationSecs;
  }
  function onpointerdown(event: PointerEvent) {
    if (event.button !== 0 || drag || durationSecs <= 0) return;
    el!.setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, queueId: identity, seconds: pointerSeconds(event) };
  }
  function onpointermove(event: PointerEvent) {
    if (dragging && drag?.pointer === event.pointerId) drag.seconds = pointerSeconds(event);
  }
  function onpointerup(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    if (dragging) onseek?.(pointerSeconds(event));
    drag = null;
  }
  function cancel(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) drag = null;
  }
  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && drag) {
      drag = null;
      event.stopPropagation();
      return;
    }
    if (dragging || durationSecs <= 0) return;
    const step = { ArrowRight: 5, ArrowUp: 5, ArrowLeft: -5, ArrowDown: -5, PageUp: 30, PageDown: -30 }[event.key];
    if (step) { event.preventDefault(); onseek?.(Math.min(durationSecs, Math.max(0, positionSecs + step))); }
    else if (event.key === 'Home') { event.preventDefault(); onseek?.(0); }
    else if (event.key === 'End') { event.preventDefault(); onseek?.(durationSecs); }
  }
</script>

{#snippet shape()}
  {#if bars.length}
    <svg class="pp-wave__bars" viewBox="0 0 {width} 100" preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id={gradientId} x1="0" x2={width} y1="0" y2="0" gradientUnits="userSpaceOnUse">
          <stop offset="0" class="pp-wave__played" />
          <stop offset={progress} class="pp-wave__played" />
          <stop offset={progress} class="pp-wave__rest" />
          <stop offset="1" class="pp-wave__rest" />
        </linearGradient>
      </defs>
      <g fill="url(#{gradientId})">
        {#each bars as bar}
          <rect {...bar} />
        {/each}
      </g>
    </svg>
  {:else}
    <div class="pp-wave__bars"></div>
  {/if}
{/snippet}

{#if decorative}
  <div bind:this={el} class={['pp-wave', extra, !bars.length && 'is-loading', plain && 'pp-wave--bar']} style:--pp-progress={progress}>
    {@render shape()}
  </div>
{:else}
  <div bind:this={el} class={['pp-wave', extra, !bars.length && 'is-loading', plain && 'pp-wave--bar', dragging && 'is-dragging']} role="slider" tabindex="0" aria-label="Seek" aria-valuemin="0" aria-valuemax={Math.round(durationSecs)}
    aria-valuenow={Math.round(displayed)} aria-valuetext="{clock(displayed)} of {clock(durationSecs)}"
    style:--pp-progress={progress}
    {onpointerdown} {onpointermove} {onpointerup} onpointercancel={cancel} onlostpointercapture={cancel} {onkeydown}>
    {@render shape()}<div class="pp-wave__head"></div>
  </div>
{/if}
