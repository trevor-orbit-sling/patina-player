<script lang="ts">
  import { api } from '$lib/api';
  import { clock } from '$lib/format';

  /* The waveform is the seek slider: arrows seek 5 s, Page keys 30 s, Home goes to the start.
     The bars are an SVG mask over a two-colour gradient, so the played part is just a stop moving. */
  let { trackId, queueId = trackId, positionSecs, durationSecs, onseek, decorative = false, class: extra = '' }: {
    trackId: string; queueId?: string; positionSecs: number; durationSecs: number; onseek?: (secs: number) => void; decorative?: boolean; class?: string;
  } = $props();

  let el = $state<HTMLDivElement>();
  let width = $state(0);
  let drag = $state<{ pointer: number; queueId: string; seconds: number } | null>(null);
  const dragging = $derived(drag?.queueId === queueId);
  const displayed = $derived(dragging && drag ? drag.seconds : positionSecs);
  const progress = $derived(durationSecs > 0 ? Math.min(1, displayed / durationSecs) : 0);

  /* Until analysis finishes, the same slider renders a plain progress bar. */
  let all = $state.raw<number[] | null>(null);
  $effect(() => {
    const id = queueId;
    let live = true;
    let received = false;
    all = null;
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

  const mask = $derived.by(() => {
    const w = Math.round(width);
    if (!w || !all?.length) return '';
    const bar = extra.includes("pp-wave--xl") ? 3 : 2;
    const step = bar + 2;
    const n = Math.floor(w / step);
    let rects = '';
    for (let i = 0; i < n; i++) {
      const from = Math.floor((i / n) * all.length);
      const to = Math.max(from + 1, Math.floor(((i + 1) / n) * all.length));
      const h = Math.max(4, Math.max(...all.slice(from, to)) * 100);
      rects += `<rect x="${i * step}" y="${(50 - h / 2).toFixed(1)}" width="${bar}" height="${h.toFixed(1)}"/>`;
    }
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} 100" preserveAspectRatio="none">${rects}</svg>`;
    return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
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
    drag = { pointer: event.pointerId, queueId, seconds: pointerSeconds(event) };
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

{#if decorative}
  <div bind:this={el} class={['pp-wave', extra, !mask && 'is-loading']} style:--pp-progress={progress.toFixed(4)} style:--pp-wave-mask={mask}>{#key !!mask}<div class="pp-wave__bars"></div>{/key}</div>
{:else}
  <div bind:this={el} class={['pp-wave', extra, !mask && 'is-loading', dragging && 'is-dragging']} role="slider" tabindex="0" aria-label="Seek" aria-valuemin="0" aria-valuemax={Math.round(durationSecs)}
    aria-valuenow={Math.round(displayed)} aria-valuetext="{clock(displayed)} of {clock(durationSecs)}"
    style:--pp-progress={progress.toFixed(4)} style:--pp-wave-mask={mask}
    {onpointerdown} {onpointermove} {onpointerup} onpointercancel={cancel} onlostpointercapture={cancel} {onkeydown}>
    {#key !!mask}<div class="pp-wave__bars"></div>{/key}<div class="pp-wave__head"></div>
  </div>
{/if}
