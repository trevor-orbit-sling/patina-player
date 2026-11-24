<script lang="ts">
  import { api, nativeApi } from '$lib/api';
  import Icon from '$lib/components/Icon.svelte';
  import { debug } from './debug.svelte';
  import { ipcTimings, resetIpcTimings, type IpcTiming } from './ipc';
  import { megabytes } from './report';

  /*
   * The developer overlay (Ctrl+Shift+D): frame rate, backend call timings, player event rate and
   * memory, over the top-right of the window. It measures only while it is showing, so a closed
   * overlay costs nothing but the per-call timing in lib/debug/ipc.ts. It never takes focus and
   * never animates: it is an instrument, and it must not disturb what it measures.
   */
  const ROWS = 8;
  let fps = $state(0);
  let worst = $state(0);
  let events = $state(0);
  let timings = $state.raw<IpcTiming[]>([]);
  let memory = $state.raw<{ total: number | null; parts: string } | null>(null);
  let memoryFailed = $state(false);

  debug.start();

  function onkeydown(event: KeyboardEvent) {
    if (event.ctrlKey && event.shiftKey && !event.altKey && event.key.toLowerCase() === 'd') {
      if (!debug.allowed) return;
      event.preventDefault();
      debug.toggle();
    }
  }

  $effect(() => {
    if (!debug.open) return;
    let frames = 0;
    let longest = 0;
    let last = performance.now();
    let seen = 0;
    let raf = requestAnimationFrame(function frame(now) {
      frames++;
      longest = Math.max(longest, now - last);
      last = now;
      raf = requestAnimationFrame(frame);
    });
    const count = () => { seen++; };
    const stop = [api.player.subscribe(count), nativeApi?.player.subscribePosition(count), nativeApi?.player.subscribeQueue(count)];
    let since = performance.now();
    const second = setInterval(() => {
      const now = performance.now();
      const elapsed = (now - since) / 1000;
      fps = Math.round(frames / elapsed);
      worst = Math.round(longest);
      events = Math.round(seen / elapsed);
      frames = 0; longest = 0; seen = 0; since = now;
      timings = ipcTimings();
    }, 1000);
    const readMemory = () => api.diagnostics.snapshot().then((snapshot) => {
      const processes = snapshot.memory?.processes ?? [];
      memory = {
        total: snapshot.memory?.totalPssBytes ?? (processes.length ? processes.reduce((sum, p) => sum + p.pssBytes, 0) : null),
        parts: processes.map((p) => `${p.name.replace(/^WebKit(\w+)Process$/, '$1').replace('patina-player', 'app').toLowerCase()} ${megabytes(p.pssBytes)}`).join(' · '),
      };
      memoryFailed = false;
    }).catch(() => { memoryFailed = true; });
    void readMemory();
    const slow = setInterval(readMemory, 5000);
    timings = ipcTimings();
    return () => {
      cancelAnimationFrame(raf);
      clearInterval(second);
      clearInterval(slow);
      for (const off of stop) off?.();
    };
  });

  const ms = (value: number) => (value >= 100 ? Math.round(value).toString() : value.toFixed(1));
</script>

<svelte:window {onkeydown} />

{#if debug.open}
  <aside class="pp-devlay pp-app" aria-label="Developer overlay">
    <div class="pp-devlay__head">
      <span class="pp-devlay__title">Developer</span>
      <button class="pp-devlay__btn" onclick={() => { resetIpcTimings(); timings = []; }}>Reset</button>
      <button class="pp-devlay__btn" aria-label="Hide developer overlay" title="Hide (Ctrl+Shift+D)" onclick={() => (debug.open = false)}><Icon name="x" /></button>
    </div>
    <dl class="pp-devlay__facts">
      <dt>Frames</dt><dd>{fps} fps <span class="pp-devlay__dim">· longest {worst} ms</span></dd>
      <dt>Player events</dt><dd>{events} /s</dd>
      <dt>Memory</dt>
      <dd>{#if memory?.total != null}{megabytes(memory.total)} PSS{#if memory.parts}<br /><span class="pp-devlay__dim">{memory.parts}</span>{/if}{:else if memoryFailed}<span class="pp-devlay__dim">not reported by this build</span>{:else}<span class="pp-devlay__dim">measuring</span>{/if}</dd>
    </dl>
    <table class="pp-devlay__table">
      <caption class="visually-hidden">Backend call timings, slowest first</caption>
      <thead><tr><th scope="col">Backend call</th><th scope="col">n</th><th scope="col">p50</th><th scope="col">p95 ms</th></tr></thead>
      <tbody>
        {#each timings.slice(0, ROWS) as row (row.command)}
          <tr><th scope="row" title={row.command}>{row.command}{#if row.failed}<span class="pp-devlay__bad"> {row.failed} failed</span>{/if}</th><td>{row.count}</td><td>{ms(row.p50)}</td><td>{ms(row.p95)}</td></tr>
        {:else}
          <tr><td colspan="4" class="pp-devlay__dim">No backend calls yet</td></tr>
        {/each}
      </tbody>
    </table>
    {#if timings.length > ROWS}<p class="pp-devlay__dim">and {timings.length - ROWS} faster calls</p>{/if}
  </aside>
{/if}
