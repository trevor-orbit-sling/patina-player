<script lang="ts" module>
  /** What the scroll benchmark needs from whichever list is on screen (lib/proof/hook.ts). */
  export interface BenchTarget {
    view: 'list' | 'grid';
    label: string;
    setup(): { columns: number; rowHeight: number; totalItems: number; viewportWidth: number; viewportHeight: number };
    move(px: number): void;
    probe(): { populated: boolean; mounted: number; scrollTop: number };
    /** Drop the page cache so the run fetches like a first visit. */
    reset(): void;
    fetched(): number;
    maxScroll(): number;
    midpoint(): number;
  }
  export const bench: { target: BenchTarget | null } = { target: null };
  let uid = 0;
</script>

<script lang="ts" generics="T">
  import { tick, untrack, type Snippet } from 'svelte';
  import type { Pages } from './pages.svelte';

  /*
   * A virtualised list or tile grid: the renderer proven in the list spike (routes/spike/list).
   * Each mounted item sits at its own fixed content coordinate, so advancing the window adds and
   * removes a few items and repaints nothing else. Rows advance three at a time, tile rows one.
   *
   * One tab stop. The list keeps focus and points at the active item with aria-activedescendant,
   * so the item under the cursor can scroll out and unmount without focus being lost.
   */
  let {
    pages, label, role = 'listbox', windowClass = '', tile, tileExtra = 56, rowHeight = 32, minWidth = 0, colcount, multiselectable = false,
    active = $bindable(0), isSelected, itemClass, itemLabel, item, placeholder, header, headerHeight = 0, lead, empty,
    onpick, onopen, onmenu, onmove, onkey, onpress,
  }: {
    pages: Pages<T>;
    label: string;
    role?: 'grid' | 'listbox';
    /** Extra class on the element that holds the items, for styles written against a parent class. */
    windowClass?: string;
    /** Smallest tile width in px. Leave out for one-column rows. */
    tile?: number;
    /** Height of the text under a tile's cover, plus its padding. */
    tileExtra?: number;
    rowHeight?: number;
    /** Rows only: below this content width the list scrolls sideways instead of squeezing. */
    minWidth?: number;
    colcount?: number;
    multiselectable?: boolean;
    active?: number;
    /** Leave out when the active item is the selection (single select). */
    isSelected?: (index: number) => boolean;
    itemClass?: (data: T | undefined, index: number) => string | false | undefined;
    itemLabel?: (data: T, index: number) => string;
    item: Snippet<[T, number]>;
    placeholder?: Snippet<[number]>;
    /** Sticks to the top of the scroller once `lead` has scrolled away. */
    header?: Snippet;
    headerHeight?: number;
    /** Scrolls with the list, above it: a detail page's heading. */
    lead?: Snippet;
    /** Shown under the header when the list has loaded and is empty. */
    empty?: Snippet;
    onpick?: (index: number, event: MouseEvent) => void;
    onopen?: (index: number, event: MouseEvent | KeyboardEvent) => void;
    onmenu?: (index: number, at: { x: number; y: number }, opener: HTMLElement) => void;
    onmove?: (index: number, event: KeyboardEvent) => void;
    onkey?: (event: KeyboardEvent, index: number) => void;
    onpress?: (index: number, event: PointerEvent) => void;
  } = $props();

  const id = `pp-v${++uid}`;
  const PAD = 16; // tiles carry 8 px of their own padding, so the page edge lands on 24 px
  let viewport = $state<HTMLDivElement>();
  let body = $state<HTMLDivElement>();
  let windowEl = $state<HTMLDivElement>();
  let height = $state(0);
  let width = $state(0);
  let top = $state(0);
  let leadHeight = $state(0);

  const grid = $derived(tile !== undefined);
  const total = $derived(Math.max(0, pages.total));
  const columns = $derived(grid && width ? Math.max(1, Math.floor((width - PAD * 2) / (tile! + 16))) : 1);
  const cell = $derived(grid && width ? Math.floor((width - PAD * 2) / columns) : 0);
  const rowH = $derived(grid ? Math.max(1, cell + tileExtra) : rowHeight);
  const rows = $derived(Math.ceil(total / columns));
  const origin = $derived((lead ? leadHeight : 0) + headerHeight);
  const overscan = $derived(grid ? 1 : 3);
  const batch = $derived(grid ? 1 : 3);
  const firstRow = $derived(Math.max(0, Math.floor(Math.max(0, top - origin) / (rowH * batch)) * batch - overscan));
  const lastRow = $derived(Math.min(rows, Math.ceil(Math.max(0, top + height - origin) / (rowH * batch)) * batch + overscan));
  const first = $derived(firstRow * columns);
  const end = $derived(Math.min(total, lastRow * columns));
  const indexes = $derived(Array.from({ length: Math.max(0, end - first) }, (_, i) => first + i));
  const cursor = $derived(Math.min(Math.max(0, active), Math.max(0, total - 1)));

  $effect(() => {
    const [a, b, cache] = [first, end, pages] as const;
    untrack(() => cache.request(a, b));
  });

  /* A different list (new sort, new filter) starts from its top. */
  let seen: Pages<T> | undefined;
  $effect(() => {
    if (seen && seen !== pages) untrack(() => move(0));
    seen = pages;
  });

  function move(position: number) {
    if (!viewport) return;
    viewport.scrollTop = position;
    // Scripted targets are pre-clamped. The native scroll event reconciles anything else, with no forced read here.
    top = position;
  }

  /** Make an item the active one and bring it into view. */
  export function go(index: number, scroll = true) {
    if (!total) return;
    active = Math.max(0, Math.min(total - 1, index));
    if (!scroll || !viewport) return;
    const row = Math.floor(active / columns);
    const y = origin + row * rowH;
    if (row === 0) move(0);
    else if (y - headerHeight < top) move(y - headerHeight);
    else if (y + rowH > top + height) move(y + rowH - height);
  }
  export function focus() { body?.focus({ preventScroll: true }); }

  const indexOf = (target: EventTarget | null) => {
    const el = target instanceof Element ? target.closest<HTMLElement>('[data-index]') : null;
    return el && windowEl?.contains(el) ? Number(el.dataset.index) : -1;
  };
  /** Links and buttons inside an item do their own thing; the item is not also picked. */
  const inner = (target: EventTarget | null) => target instanceof Element && !!target.closest('a, button');

  function onclick(event: MouseEvent) {
    const index = indexOf(event.target);
    if (index < 0 || inner(event.target)) return;
    go(index, false);
    focus();
    onpick?.(index, event);
  }
  function ondblclick(event: MouseEvent) {
    const index = indexOf(event.target);
    if (index >= 0 && !inner(event.target)) onopen?.(index, event);
  }
  function oncontextmenu(event: MouseEvent) {
    const index = indexOf(event.target);
    if (index < 0 || !onmenu || !body) return;
    event.preventDefault();
    go(index, false);
    focus();
    onmenu(index, { x: event.clientX, y: event.clientY }, body);
  }
  function onpointerdown(event: PointerEvent) {
    const index = indexOf(event.target);
    if (index >= 0 && !inner(event.target)) onpress?.(index, event);
  }

  async function keyboardMenu() {
    if (!onmenu || !body || !total) return;
    go(cursor);
    await tick();
    const box = document.getElementById(`${id}-${cursor}`)?.getBoundingClientRect();
    if (box) onmenu(cursor, { x: box.left + 24, y: Math.min(box.bottom, box.top + 40) }, body);
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.target !== body) return; // header buttons and anything in the lead handle their own keys
    const page = Math.max(1, Math.floor((height - headerHeight) / rowH)) * columns;
    const targets: Record<string, number> = {
      ArrowUp: cursor - columns, ArrowDown: cursor + columns, Home: 0, End: total - 1, PageUp: cursor - page, PageDown: cursor + page,
      ...(grid ? { ArrowLeft: cursor - 1, ArrowRight: cursor + 1 } : {}),
    };
    if (event.key in targets && !event.ctrlKey && !event.altKey && !event.metaKey) {
      event.preventDefault();
      if (!total) return;
      go(targets[event.key]);
      onmove?.(active, event);
    } else if (event.key === 'Enter' && !event.ctrlKey && !event.altKey) {
      event.preventDefault();
      if (total) onopen?.(cursor, event);
    } else if (event.key === 'ContextMenu' || (event.key === 'F10' && event.shiftKey)) {
      event.preventDefault();
      void keyboardMenu();
    } else {
      onkey?.(event, cursor);
    }
  }

  /* The scroll benchmark drives whichever list is mounted. Inspect mounted data without forcing layout. */
  function probe() {
    const items = windowEl?.children;
    const scrollTop = viewport?.scrollTop ?? 0;
    if (!items) return { populated: false, mounted: 0, scrollTop };
    const a = Math.floor(Math.max(0, scrollTop - origin) / rowH) * columns;
    const b = Math.min(total, Math.ceil(Math.max(0, scrollTop + height - origin) / rowH) * columns);
    const base = Number(items[0]?.getAttribute('data-index'));
    let populated = items.length > 0 && a >= base && b <= base + items.length;
    for (let i = a; populated && i < b; i++) populated = items[i - base].hasAttribute('data-loaded');
    return { populated, mounted: items.length, scrollTop };
  }
  $effect(() => {
    const target: BenchTarget = {
      get view() { return grid ? 'grid' as const : 'list' as const; },
      label,
      setup: () => ({ columns, rowHeight: Math.round(rowH), totalItems: total, viewportWidth: width, viewportHeight: height }),
      move, probe,
      reset: () => pages.clear(),
      fetched: () => pages.fetched,
      maxScroll: () => Math.max(0, origin + rows * rowH - height),
      midpoint: () => origin + Math.floor(rows / 2) * rowH,
    };
    bench.target = target;
    return () => { if (bench.target === target) bench.target = null; };
  });
</script>

<div class="pp-virtual" bind:this={viewport} bind:clientHeight={height} bind:clientWidth={width} onscroll={() => { top = viewport!.scrollTop; }}>
  {#if lead}<div class="pp-virtual__lead" bind:clientHeight={leadHeight}>{@render lead()}</div>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (grid and listbox are keyboard composites) -->
  <div class="pp-virtual__body" bind:this={body} {role} tabindex="0" aria-label={label}
    aria-rowcount={role === 'grid' ? total + (header ? 1 : 0) : undefined} aria-colcount={role === 'grid' ? colcount : undefined}
    aria-multiselectable={multiselectable || undefined}
    aria-activedescendant={total && cursor >= first && cursor < end ? `${id}-${cursor}` : undefined}
    style:min-inline-size={minWidth ? `${minWidth}px` : undefined} {onkeydown}>
    {#if header}<div class="pp-virtual__head" style:block-size="{headerHeight}px">{@render header()}</div>{/if}
    {#if total === 0 && pages.loaded && empty}
      {@render empty()}
    {:else if !pages.loaded}
      <!-- First page still on its way after 300 ms: shapes of what is coming (ui-craft S3.21). -->
      {#if pages.slow}
        <div class={['pp-virtual__loading', grid && 'pp-virtual__loading--tiles']} aria-busy="true" aria-label="Loading">
          {#each { length: grid ? 8 : 10 } as _, i (i)}<span class={['pp-skel', grid && 'pp-skel--cover']} style:inline-size={grid ? undefined : `${88 - (i % 4) * 9}%`}></span>{/each}
        </div>
      {/if}
    {:else}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (keyboard focus stays on the composite) -->
      <div class="pp-virtual__extent" style:block-size="{rows * rowH}px" {onclick} {ondblclick} {oncontextmenu} {onpointerdown}>
        <div class={['pp-virtual__window', windowClass]} bind:this={windowEl} style:--row="{rowH}px">
          {#each indexes as index (index)}
            {@const data = pages.at(index)}
            <div class={['pp-virtual__item', grid && 'pp-virtual__item--tile', index === cursor && 'is-active', itemClass?.(data, index)]}
              id="{id}-{index}" data-index={index} data-loaded={data === undefined ? undefined : ''}
              role={role === 'grid' ? 'row' : 'option'} aria-rowindex={role === 'grid' ? index + (header ? 2 : 1) : undefined}
              aria-posinset={role === 'listbox' ? index + 1 : undefined} aria-setsize={role === 'listbox' ? total : undefined}
              aria-selected={isSelected ? isSelected(index) : index === cursor} aria-label={data !== undefined ? itemLabel?.(data, index) : undefined}
              style:top="{Math.floor(index / columns) * rowH}px" style:left={grid ? `${PAD + (index % columns) * cell}px` : undefined}
              style:width={grid ? `${cell}px` : undefined}>
              {#if data !== undefined}
                {@render item(data, index)}
              {:else if placeholder}
                {@render placeholder(index)}
              {:else if grid}
                <span class="pp-virtual__ghost pp-virtual__ghost--cover"></span>
              {:else}
                <span class="pp-virtual__ghost"></span>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</div>
