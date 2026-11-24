<script lang="ts" module>
  /** Counted so a proof can show that nothing is drawn while hidden or paused. */
  export const spectrumStats = { frames: 0, draws: 0, open: 0, last: [] as number[] };
</script>

<script lang="ts">
  import { api } from '$lib/api';
  import { theme } from '$lib/theme/theme.svelte';

  /*
   * The live spectrum (plan section 4): what is being heard, as bars. Decoration: `aria-hidden`,
   * and the waveform beside it is the progress control. One canvas at the device's pixel ratio,
   * sized by its box. It asks for frames only while it is on screen and the window is showing,
   * draws only when a frame arrives, and stops drawing once the bars have fallen to the floor.
   */
  let { bands = 56 }: { bands?: number } = $props();
  let canvas = $state<HTMLCanvasElement>();
  let width = $state(0);
  let height = $state(0);
  let showing = $state(!document.hidden);
  const usable = $derived(showing && width >= 120 && height >= 20);

  $effect(() => {
    const onchange = () => { showing = !document.hidden; };
    document.addEventListener('visibilitychange', onchange);
    return () => document.removeEventListener('visibilitychange', onchange);
  });
  $effect(() => {
    if (!canvas) return;
    const watch = new ResizeObserver(([entry]) => { width = Math.round(entry.contentRect.width); height = Math.round(entry.contentRect.height); });
    watch.observe(canvas);
    return () => watch.disconnect();
  });

  /* The two colours come from the theme: loud bars are `primary`, quiet ones lean to `primary-container`. Read again when the scheme changes. */
  type Rgb = [number, number, number];
  let loud: Rgb = [0, 0, 0];
  let quiet: Rgb = [0, 0, 0];
  let radius = 0;
  function readColours() {
    if (!canvas) return;
    const probe = canvas.getContext('2d')!;
    const style = getComputedStyle(canvas);
    const rgb = (value: string): Rgb => {
      probe.fillStyle = value.trim();
      const hex = probe.fillStyle as string; // the canvas normalises any CSS colour to #rrggbb
      return /^#[0-9a-f]{6}$/i.test(hex) ? [parseInt(hex.slice(1, 3), 16), parseInt(hex.slice(3, 5), 16), parseInt(hex.slice(5, 7), 16)] : loud;
    };
    loud = rgb(style.getPropertyValue('--md-sys-color-primary'));
    quiet = rgb(style.getPropertyValue('--md-sys-color-primary-container'));
    radius = parseFloat(style.getPropertyValue('--pp-radius-xs')) || 0;
  }

  let latest: number[] | null = null;
  let frame = 0;
  function draw() {
    frame = 0;
    const el = canvas;
    const levels = latest;
    if (!el || !levels) return;
    const ctx = el.getContext('2d')!;
    const ratio = Math.min(2, devicePixelRatio || 1);
    const w = el.width, h = el.height;
    ctx.clearRect(0, 0, w, h);
    const gap = Math.round(2.5 * ratio);
    const bar = Math.max(ratio, (w - gap * (levels.length - 1)) / levels.length);
    const floor = Math.max(2 * ratio, Math.round(h * 0.03));
    const round = Math.min(radius * ratio, bar / 2);
    // Two passes, two fills: quiet bars first, loud ones over, each bar a mix by its own level.
    for (let i = 0; i < levels.length; i++) {
      const level = levels[i] / 255;
      const tall = Math.max(floor, level * h);
      const mix = Math.min(1, level * 1.25);
      ctx.fillStyle = `rgb(${Math.round(quiet[0] + (loud[0] - quiet[0]) * mix)} ${Math.round(quiet[1] + (loud[1] - quiet[1]) * mix)} ${Math.round(quiet[2] + (loud[2] - quiet[2]) * mix)})`;
      ctx.beginPath();
      ctx.roundRect(Math.round(i * (bar + gap)), h - tall, Math.max(1, Math.round(bar)), tall, [round, round, 0, 0]);
      ctx.fill();
    }
    spectrumStats.draws++;
  }

  $effect(() => {
    if (!canvas || !usable) return;
    const ratio = Math.min(2, devicePixelRatio || 1);
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    void theme.payload; // a new scheme: new colours
    readColours();
    latest ??= new Array(bands).fill(0); // the floor is there before the first frame
    draw();
  });
  $effect(() => {
    if (!usable) return;
    const subscription = api.spectrum.subscribe(bands, (next) => {
      spectrumStats.frames++;
      spectrumStats.last = next.bands;
      // All quiet and already drawn quiet: nothing to do.
      if (latest && !next.bands.some(Boolean) && !latest.some(Boolean)) return;
      latest = next.bands;
      frame ||= requestAnimationFrame(draw);
    });
    spectrumStats.open++;
    return () => {
      spectrumStats.open--;
      cancelAnimationFrame(frame);
      frame = 0;
      void subscription.close();
    };
  });
</script>

<canvas bind:this={canvas} class="pp-spectrum" aria-hidden="true"></canvas>

<style>
  .pp-spectrum { display: block; inline-size: 100%; block-size: 100%; min-block-size: 0; }
</style>
