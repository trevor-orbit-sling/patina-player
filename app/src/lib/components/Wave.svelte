<script lang="ts">
  import { clock } from '$lib/format';

  /* The waveform is the seek slider: arrows seek 5 s, Page keys 30 s, Home goes to the start.
     The bars are an SVG mask over a two-colour gradient, so the played part is just a stop moving.
     Peaks are a stand-in drawn from the track id until pp-audio supplies the real analysis. */
  let { trackId, positionSecs, durationSecs, onseek, decorative = false }: {
    trackId: string; positionSecs: number; durationSecs: number; onseek?: (secs: number) => void; decorative?: boolean;
  } = $props();

  let el = $state<HTMLDivElement>();
  let width = $state(0);
  const progress = $derived(durationSecs > 0 ? Math.min(1, positionSecs / durationSecs) : 0);

  function peaks(seed: string): number[] {
    let a = 2166136261;
    for (const ch of seed) a = Math.imul(a ^ ch.codePointAt(0)!, 16777619);
    const random = () => {
      a = (a + 0x6d2b79f5) | 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const [f1, f2, phase] = [2 + random() * 3, 7 + random() * 9, random() * 6];
    return Array.from({ length: 480 }, (_, i) => {
      const x = i / 480;
      const envelope = Math.min(1, x * 14, (1 - x) * 9);
      const body = 0.42 + 0.26 * Math.sin(x * Math.PI * f1 + phase) + 0.14 * Math.sin(x * Math.PI * f2);
      return Math.max(0.06, Math.min(1, envelope * (body + (random() - 0.5) * 0.5)));
    });
  }

  const mask = $derived.by(() => {
    const w = Math.round(width);
    if (!w) return '';
    const all = peaks(trackId);
    const [bar, step] = [2, 4];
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

  function seekTo(event: PointerEvent) {
    const box = el!.getBoundingClientRect();
    onseek?.(Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) * durationSecs);
  }
  function onpointerdown(event: PointerEvent) {
    if (event.button !== 0) return;
    el!.setPointerCapture(event.pointerId);
    seekTo(event);
  }
  function onkeydown(event: KeyboardEvent) {
    const step = { ArrowRight: 5, ArrowUp: 5, ArrowLeft: -5, ArrowDown: -5, PageUp: 30, PageDown: -30 }[event.key];
    if (step) { event.preventDefault(); onseek?.(Math.min(durationSecs, Math.max(0, positionSecs + step))); }
    else if (event.key === 'Home') { event.preventDefault(); onseek?.(0); }
    else if (event.key === 'End') { event.preventDefault(); onseek?.(durationSecs); }
  }
</script>

{#if decorative}
  <div bind:this={el} class="pp-wave" style:--pp-progress={progress.toFixed(4)} style:--pp-wave-mask={mask}><div class="pp-wave__bars"></div></div>
{:else}
  <div bind:this={el} class="pp-wave" role="slider" tabindex="0" aria-label="Seek" aria-valuemin="0" aria-valuemax={Math.round(durationSecs)}
    aria-valuenow={Math.round(positionSecs)} aria-valuetext="{clock(positionSecs)} of {clock(durationSecs)}"
    style:--pp-progress={progress.toFixed(4)} style:--pp-wave-mask={mask}
    {onpointerdown} onpointermove={(event) => el!.hasPointerCapture(event.pointerId) && seekTo(event)} {onkeydown}>
    <div class="pp-wave__bars"></div><div class="pp-wave__head"></div>
  </div>
{/if}
