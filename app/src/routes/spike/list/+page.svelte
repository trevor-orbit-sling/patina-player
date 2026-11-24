<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { LibraryPages, type View } from '$lib/spike-list/pages.svelte';
  import { calibrate, measure, nextFrame, type Saved } from '$lib/spike-list/timing';
  import '$lib/spike-list/tokens.css';

  let view = $state<View>('list');
  let library = $state.raw(new LibraryPages('list'));
  let viewport: HTMLDivElement;
  let windowEl: HTMLDivElement;
  let height = $state(0);
  let width = $state(0);
  let top = $state(0);
  let selected = $state(0);
  let idle: number[] | undefined;
  let calibrating = $state(false);
  let running = $state(false);
  let saved = $state.raw<Saved>();
  let failure = $state('');
  let lifetime = new AbortController();

  let grid = $derived(view === 'grid');
  let columns = $derived(grid ? Math.max(1, Math.floor(width / 180)) : 1);
  let cover = $derived(Math.max(1, Math.floor(width / columns) - 20));
  let rowHeight = $derived(grid ? cover + 66 : 36);
  let rows = $derived(Math.ceil(library.total / columns));
  let overscan = $derived(grid ? 1 : 3);
  let batch = $derived(grid ? 1 : 3);
  let firstRow = $derived(Math.max(0, Math.floor(top / (rowHeight * batch)) * batch - overscan));
  let lastRow = $derived(Math.min(rows, Math.ceil((top + height) / (rowHeight * batch)) * batch + overscan));
  let first = $derived(firstRow * columns);
  let end = $derived(Math.min(library.total, lastRow * columns));
  let indexes = $derived(Array.from({ length: Math.max(0, end - first) }, (_, i) => first + i));
  $effect(() => {
    const [a, b, cache] = [first, end, library] as const;
    untrack(() => cache.request(a, b));
  });

  onMount(() => {
    const params = new URLSearchParams(location.search);
    const autorun = params.get('bench');
    switchView(autorun === 'grid' || params.get('view') === 'grid' ? 'grid' : 'list');
    if (autorun === 'grid' || autorun === 'list') void benchmark();
    return () => lifetime.abort();
  });

  function move(position: number) {
    viewport.scrollTop = position;
    // Scripted targets are pre-clamped. Let the native scroll event reconcile
    // any clamping on jumps, without a forced read after the write.
    top = position;
  }

  function switchView(next: View) {
    if (running || next === view) return;
    view = next;
    library = new LibraryPages(next);
    selected = 0;
    move(0);
    saved = undefined;
    failure = '';
  }

  function choose(index: number) {
    if (running || !library.total) return;
    selected = Math.max(0, Math.min(library.total - 1, index));
    const y = Math.floor(selected / columns) * rowHeight;
    if (y < top) move(y);
    else if (y + rowHeight > top + height) move(y + rowHeight - height);
    viewport.focus({ preventScroll: true });
  }

  function keydown(event: KeyboardEvent) {
    const page = Math.max(1, Math.floor(height / rowHeight)) * columns;
    const targets: Record<string, number> = {
      ArrowUp: selected - columns, ArrowDown: selected + columns,
      ArrowLeft: selected - 1, ArrowRight: selected + 1,
      Home: 0, End: library.total - 1, PageUp: selected - page, PageDown: selected + page
    };
    if (event.key in targets) {
      event.preventDefault();
      choose(targets[event.key]);
    }
  }

  // Inspect mounted data without triggering layout. Check every visible item
  // on the previous frame so an empty but fast-scrolling viewport is detectable.
  function probe() {
    const items = windowEl.children;
    const scrollTop = viewport.scrollTop;
    const a = Math.floor(scrollTop / rowHeight) * columns;
    const b = Math.min(library.total, Math.ceil((scrollTop + height) / rowHeight) * columns);
    const base = Number(items[0]?.getAttribute('data-index'));
    let populated = items.length > 0 && a >= base && b <= base + items.length;
    for (let i = a; populated && i < b; i++) {
      populated = items[i - base].hasAttribute('data-loaded');
    }
    return { populated, mounted: items.length, scrollTop };
  }

  async function benchmark() {
    if (running) return;
    running = true;
    saved = undefined;
    failure = '';
    try {
      // Each run begins with a fresh bounded cache at the middle of the library.
      library = new LibraryPages(view);
      const deadline = performance.now() + 15_000;
      async function waitFor(ready: () => boolean) {
        while (!ready()) {
          lifetime.signal.throwIfAborted();
          if (library.error) throw new Error(library.error);
          if (performance.now() > deadline) throw new Error('Library took too long to load.');
          await nextFrame();
        }
      }
      await waitFor(() => !!library.total && height > 0 && width > 0);
      const maxPx = rows * rowHeight - height;
      move(Math.floor(rows / 2) * rowHeight);
      await tick();
      await waitFor(() => probe().populated);
      const start = viewport.scrollTop;
      const setup = { view, columns, rowHeight, totalItems: library.total,
        viewportWidth: width, viewportHeight: height };
      if (!idle) {
        calibrating = true;
        idle = await calibrate(lifetime.signal);
        calibrating = false;
      }
      const fetched = library.fetched;
      saved = await measure(setup, start, Math.min(48 * height, maxPx - start), move,
        () => {
          if (height !== setup.viewportHeight || width !== setup.viewportWidth)
            throw new Error('Window resized. Run the measurement again.');
          return probe();
        }, () => library.fetched - fetched, lifetime.signal, idle);
      selected = Math.floor(top / rowHeight) * columns;
    } catch (error) {
      failure = String(error);
    } finally {
      running = false;
      calibrating = false;
    }
  }
</script>

<svelte:head><title>Library · Patina Player</title></svelte:head>

<main class="spike">
  <header>
    <div>
      <h1>Library</h1>
      <p>{library.trackCount.toLocaleString('en-US')} tracks{grid ? ' · ' + library.total.toLocaleString('en-US') + ' albums' : ''}</p>
    </div>
    <nav aria-label="Library view">
      <button aria-pressed={!grid} disabled={running} onclick={() => switchView('list')}>Tracks</button>
      <button aria-pressed={grid} disabled={running} onclick={() => switchView('grid')}>Albums</button>
    </nav>
  </header>

  {#if !grid}
    <div class="table-head table-columns" aria-hidden="true">
      <span>#</span><span>Title</span><span>Artist</span><span>Album</span><span>Duration</span>
    </div>
  {/if}

  <!-- svelte-ignore a11y_no_noninteractive_tabindex (both dynamic roles are keyboard composites) -->
  <div class="viewport" bind:this={viewport} bind:clientHeight={height} bind:clientWidth={width}
    tabindex="0" role={grid ? 'listbox' : 'grid'} aria-label={grid ? 'Albums' : 'Tracks'}
    aria-rowcount={grid ? undefined : library.total} aria-colcount={grid ? undefined : 5}
    aria-activedescendant={selected >= first && selected < end ? 'item-' + selected : undefined}
    onkeydown={keydown} onscroll={() => { top = viewport.scrollTop; }}
    onwheel={(e) => { if (running) e.preventDefault(); }}>
    <div class="extent" style:height={rows * rowHeight + 'px'}>
      <div class="window" class:tiles={grid} bind:this={windowEl}
        style:transform={grid ? undefined : 'translate3d(0,' + firstRow * rowHeight + 'px,0)'}
        style:--columns={columns} style:--row={rowHeight + 'px'} style:--cover={cover + 'px'}>
        {#each indexes as index (index)}
          {@const item = library.at(index)}
          <!-- svelte-ignore a11y_click_events_have_key_events (keyboard focus stays on the composite viewport) -->
          <div class:tile={grid} class:palette1={grid && index % 3 === 1} class:palette2={grid && index % 3 === 2}
            style:top={grid ? Math.floor(index / columns) * rowHeight + 'px' : undefined}
            style:left={grid ? (index % columns) * 100 / columns + '%' : undefined}
            style:--angle={grid ? (27 + (index % 9) * 19) + 'deg' : undefined}
            class:track={!grid} class:table-columns={!grid}
            class:selected={selected === index} role={grid ? 'option' : 'row'}
            aria-selected={selected === index} aria-rowindex={grid ? undefined : index + 1}
            aria-posinset={grid ? index + 1 : undefined} aria-setsize={grid ? library.total : undefined}
            id={'item-' + index} data-index={index} data-loaded={item ? '' : undefined}
            onclick={() => choose(index)}>
            {#if grid}
              <strong>{item?.album ?? 'Loading…'}</strong>
              <small>{item?.artist ?? ''}</small>
            {:else}
              <span role="gridcell" aria-label={'Track ' + (index + 1)}>{index + 1}</span>
              <span class="title" role="gridcell">{item?.title ?? 'Loading…'}</span>
              <span role="gridcell">{item?.artist ?? ''}</span>
              <span role="gridcell">{item?.album ?? ''}</span>
              <span role="gridcell">{item ? Math.floor(item.durationSeconds / 60) + ':' + String(item.durationSeconds % 60).padStart(2, '0') : ''}</span>
            {/if}
          </div>
        {/each}
      </div>
    </div>
  </div>

  <footer>
    <div class="readout" role="status">
      {#if library.error}
        <strong>Couldn’t load this page</strong>
        <span>{library.error}</span>
        <button onclick={() => library.retry()}>Retry</button>
      {:else if failure}
        <strong>Measurement interrupted</strong><span>{failure}</span>
      {:else if running}
        <strong>{calibrating ? 'Measuring idle cadence…' : 'Measuring scroll…'}</strong><span>10 seconds</span>
      {:else if saved}
        <strong>{saved.summary.passed ? 'Pass' : 'Fail'} · {saved.summary.onTimePercent.toFixed(2)}% on time</strong>
        <span>{saved.summary.lateFrames}/{saved.summary.frames} late · {saved.summary.rateHz.toFixed(1)} Hz · p50/p95/p99 {saved.summary.p50Ms}/{saved.summary.p95Ms}/{saved.summary.p99Ms} ms</span>
        <small title={saved.path}>{saved.path}</small>
      {:else}
        <strong>Scroll benchmark</strong><span>10-second scroll · 99% on-time target</span>
      {/if}
    </div>
    <button class="run" disabled={running || !library.total} onclick={benchmark}>Run benchmark</button>
  </footer>
</main>

<style>
  :global(body) { margin: 0; }
  .spike { height: 100dvh; overflow: hidden; box-sizing: border-box; display: flex; flex-direction: column;
    background: var(--paper); color: var(--ink); font: 14px/1.35 system-ui, sans-serif; }
  header, footer { display: flex; align-items: center; justify-content: space-between; gap: 18px; padding: 18px 24px; }
  h1 { margin: 0; font-size: 27px; font-weight: 640; letter-spacing: -.035em; }
  p { margin: 3px 0 0; color: var(--quiet); }
  nav { display: flex; border: 1px solid var(--line); border-radius: 6px; padding: 3px; }
  button { border: 0; border-radius: 4px; background: var(--paper); color: var(--quiet); padding: 7px 15px; font: inherit; cursor: pointer; }
  button[aria-pressed=true] { color: var(--ink); background: var(--selected); }
  button:hover:enabled { color: var(--ink); background: var(--line); }
  button:disabled { cursor: default; opacity: .65; }
  button:focus-visible, .viewport:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .table-columns { display: grid; align-items: center; gap: 18px; grid-template-columns: 5.5ch minmax(0, 1.25fr) minmax(0, .85fr) minmax(0, 1fr) 7ch; padding: 0 24px; }
  .table-columns > :last-child { text-align: right; }
  .table-head { flex: none; height: 33px; background: var(--panel); color: var(--quiet); font-size: 12px; border-block: 1px solid var(--line); }
  .viewport { contain: strict; overflow: auto; flex: 1; min-height: 0; position: relative; overscroll-behavior: contain; }
  .extent { position: relative; }
  .window { will-change: transform; position: absolute; inset: 0 0 auto; }
  .track { height: var(--row); color: var(--quiet); box-sizing: border-box; border-bottom: 1px solid var(--line); }
  .track, .tile, header { user-select: none; }
  .track > *, .tile > strong, .tile > small { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .track .title, .tile strong { color: var(--ink); font-weight: 540; }
  .track > :first-child, .track > :last-child, .readout { font-variant-numeric: tabular-nums; }
  .selected { background: var(--selected); box-shadow: inset 3px 0 var(--accent); }
  /* Retained albums stay at the same content coordinates as the viewport moves.
     Moving a common tile layer invalidated several screens of gradient covers. */
  .tiles { will-change: auto; }
  .tile { position: absolute; width: calc(100% / var(--columns)); box-sizing: border-box; height: var(--row); padding: 10px; }
  .tile > * { display: block; }
  .tile small { color: var(--quiet); margin-top: 2px; }
  .tile::before { content: ""; display: block; height: var(--cover); margin-bottom: 7px; border-radius: 3px;
    background: repeating-radial-gradient(ellipse at 25% 105%, var(--clear) 0 12%, var(--from) 13% 14%, var(--clear) 15% 19%),
      linear-gradient(var(--angle), var(--from), var(--to)); }
  .tile { contain: strict; --from: var(--cover-a); --to: var(--cover-b); }
  .palette1 { --from: var(--cover-c); --to: var(--cover-d); }
  .palette2 { --from: var(--cover-e); --to: var(--cover-f); }
  footer { min-height: 64px; padding-block: 8px; box-sizing: border-box; border-top: 1px solid var(--line); background: var(--panel); }
  .readout { min-width: 0; color: var(--quiet); }
  .readout strong { color: var(--ink); font-size: 13px; margin-right: 10px; }
  .readout span, .readout small { font-size: 12px; }
  .readout small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  button.run { background: var(--accent); color: var(--accent-ink); white-space: nowrap; font-weight: 600; }
</style>
