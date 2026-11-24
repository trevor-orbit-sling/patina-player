<script lang="ts" module>
  import type { TrackSort } from '$lib/api';

  export type ColumnId = 'index' | 'title' | 'artist' | 'album' | 'year' | 'playCount' | 'quality' | 'favourite' | 'durationSecs';
  interface Column {
    id: ColumnId;
    label: string;
    sort?: TrackSort;
    /** Fixed width in px, unless `flex` shares out the spare room. */
    width: number;
    flex?: number;
    min: number;
    num?: boolean;
    /** A smaller floor for a narrow table, so the minimum window never needs a sideways scroll. */
    tight?: number;
    /** Dropped first when the table is narrow. */
    optional?: boolean;
    /** Cannot be hidden or resized. */
    fixed?: boolean;
  }
  const COLUMNS: Column[] = [
    { id: 'index', label: '#', width: 60, min: 40, num: true },
    { id: 'title', label: 'Title', sort: 'title', width: 320, flex: 3, min: 200, tight: 160, fixed: true },
    { id: 'artist', label: 'Artist', sort: 'artist', width: 180, flex: 1.3, min: 120, tight: 100 },
    { id: 'album', label: 'Album', sort: 'album', width: 200, flex: 1.6, min: 140, tight: 110 },
    { id: 'year', label: 'Year', sort: 'year', width: 52, min: 48, num: true, optional: true },
    { id: 'playCount', label: 'Plays', sort: 'playCount', width: 72, min: 48, num: true, optional: true },
    { id: 'quality', label: 'Quality', width: 96, min: 64, optional: true },
    { id: 'favourite', label: 'Favourite', width: 28, min: 28 },
    { id: 'durationSecs', label: 'Time', sort: 'durationSecs', width: 64, min: 56, num: true },
  ];
  const BY_ID = new Map(COLUMNS.map((column) => [column.id, column]));
  const ORDER = COLUMNS.map((column) => column.id);
  interface Layout { order: ColumnId[]; widths: Partial<Record<ColumnId, number>>; hidden: ColumnId[] }
  const GAP = 12;
  const EDGE = 24;
  const HEAD = 32;
</script>

<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Id, Track } from '$lib/api';
  import { announcer } from '$lib/announce.svelte';
  import { drag } from '$lib/drag/drag.svelte';
  import { clock, count, counted } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import Virtual from '$lib/virtual/Virtual.svelte';
  import { trackActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { SEPARATOR, menu, type MenuItem } from './menu.svelte';
  import { idsOf, type TrackSource } from './tracks';

  /*
   * The track table: an ARIA grid over a virtualised list. Click selects, Ctrl and Shift extend,
   * arrows move, Enter or double-click plays, right-click (or the Menu key) has the rest, and rows
   * drag to the queue. Columns resize by their right edge, reorder by dragging the heading, and
   * both are also on each heading's menu and keys, so nothing needs a mouse. The layout is saved.
   *
   * The selection is a set of row numbers, not ids: a 100,000-row list is never loaded row by row,
   * and Shift+End must not need it to be.
   */
  let {
    source, label, settingsKey, sort, onsort, selected = $bindable(new Set<number>()), active = $bindable(0),
    numbering = 'row', omit = [], lead, empty,
  }: {
    source: TrackSource;
    label: string;
    /** View settings are saved per table under this name. */
    settingsKey: string;
    sort?: { key: TrackSort; descending: boolean };
    /** Leave out for a list with one fixed order (an album). */
    onsort?: (key: TrackSort, descending?: boolean) => void;
    selected?: Set<number>;
    active?: number;
    /** `track` shows the track's own number (album pages); `row` its place in this list. */
    numbering?: 'row' | 'track';
    /** Columns that would only repeat the page heading. */
    omit?: ColumnId[];
    lead?: Snippet;
    empty?: Snippet;
  } = $props();

  let root = $state<HTMLDivElement>();
  let list = $state<ReturnType<typeof Virtual<Track>>>();
  let width = $state(0);
  let anchor = -1;
  const playingId = $derived(player.current?.track.id);

  /* ---------- Columns ---------- */
  const key = $derived(`table:${settingsKey}`);
  const layout = $derived(prefs.get<Layout>(key, { order: ORDER, widths: {}, hidden: [] }));
  /** Saved orders from an older build may miss a column or name one that is gone. */
  const order = $derived([...layout.order.filter((id) => BY_ID.has(id)), ...ORDER.filter((id) => !layout.order.includes(id))]);
  const widthOf = (column: Column) => layout.widths[column.id];
  /** The narrowest a set of columns can be drawn: fixed widths, the floors of the flexible ones, gaps and edges. */
  const need = (columns: Column[], tight: boolean) =>
    columns.reduce((sum, column) => sum + (widthOf(column) ?? (column.flex ? (tight ? column.tight ?? column.min : column.min) : column.width)), 0) + GAP * (columns.length - 1) + EDGE * 2;
  const wanted = $derived(order.map((id) => BY_ID.get(id)!).filter((column) => !omit.includes(column.id) && !layout.hidden.includes(column.id)));
  /* Year, Plays and Quality fold away when the table cannot fit them, and the flexible columns give
     up some of their floor before the table ever scrolls sideways. That is left for a user who has
     set widths that truly do not fit. */
  const narrow = $derived(width > 0 && width < need(wanted, false));
  const shown = $derived(narrow ? wanted.filter((column) => !column.optional) : wanted);
  const cramped = $derived(narrow && width < need(shown, false));
  const floor = (column: Column) => (cramped ? column.tight ?? column.min : column.min);
  const template = $derived(shown.map((column) => {
    const set = widthOf(column);
    return set ? `${set}px` : column.flex ? `minmax(${floor(column)}px, ${column.flex}fr)` : `${column.width}px`;
  }).join(' '));
  const minWidth = $derived(need(shown, cramped));
  const save = (patch: Partial<Layout>) => prefs.set<Layout>(key, patch);

  function resize(column: Column, to: number, say = false) {
    const next = Math.round(Math.max(column.min, Math.min(900, to)));
    save({ widths: { ...layout.widths, [column.id]: next } });
    if (say) announcer.say(`${column.label} column ${next} pixels wide`);
  }
  const currentWidth = (column: Column) => root?.querySelector<HTMLElement>(`[data-col="${column.id}"]`)?.getBoundingClientRect().width ?? column.width;
  function place(column: Column, before: ColumnId | null) {
    const rest = order.filter((id) => id !== column.id);
    const at = before ? rest.indexOf(before) : -1;
    rest.splice(at >= 0 ? at : rest.length, 0, column.id);
    save({ order: rest });
  }
  function shift(column: Column, step: 1 | -1) {
    const at = shown.indexOf(column);
    const to = at + step;
    if (to < 0 || to >= shown.length) return;
    place(column, step < 0 ? shown[to].id : shown[to + 1]?.id ?? null);
    announcer.say(`${column.label} column moved to position ${to + 1} of ${shown.length}`);
    void refocus(column.id);
  }
  async function refocus(id: ColumnId) {
    headFocus = id;
    await Promise.resolve();
    requestAnimationFrame(() => root?.querySelector<HTMLElement>(`[data-col="${id}"] .pp-th`)?.focus());
  }

  /* Resize by the right edge. Pointer capture keeps the drag alive outside the heading. */
  function gripDown(event: PointerEvent, column: Column) {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const grip = event.currentTarget as HTMLElement;
    const [startX, startWidth] = [event.clientX, currentWidth(column)];
    grip.setPointerCapture(event.pointerId);
    grip.classList.add('is-active');
    const move = (e: PointerEvent) => resize(column, startWidth + e.clientX - startX);
    const up = () => {
      grip.classList.remove('is-active');
      grip.removeEventListener('pointermove', move);
      grip.removeEventListener('pointerup', up);
      grip.removeEventListener('pointercancel', up);
    };
    grip.addEventListener('pointermove', move);
    grip.addEventListener('pointerup', up);
    grip.addEventListener('pointercancel', up);
  }
  const resetWidth = (column: Column) => {
    const { [column.id]: _, ...rest } = layout.widths;
    save({ widths: rest });
  };

  /* Reorder by dragging a heading sideways. The marker shows where it will land. */
  let moving = $state<ColumnId | null>(null);
  let dropBefore = $state<ColumnId | null | undefined>(undefined);
  let dragged = false;
  function headDown(event: PointerEvent, column: Column) {
    if (event.button !== 0) return;
    const startX = event.clientX;
    const cells = () => shown.map((c) => ({ id: c.id, box: root!.querySelector<HTMLElement>(`[data-col="${c.id}"]`)!.getBoundingClientRect() }));
    const move = (e: PointerEvent) => {
      if (!moving && Math.abs(e.clientX - startX) < 6) return;
      moving = column.id;
      const target = cells().find(({ box }) => e.clientX < box.left + box.width / 2);
      dropBefore = target ? target.id : null;
    };
    const up = () => {
      removeEventListener('pointermove', move, true);
      removeEventListener('pointerup', up, true);
      removeEventListener('pointercancel', up, true);
      if (moving && dropBefore !== undefined && dropBefore !== column.id) { place(column, dropBefore); dragged = true; setTimeout(() => (dragged = false), 0); }
      moving = null;
      dropBefore = undefined;
    };
    addEventListener('pointermove', move, true);
    addEventListener('pointerup', up, true);
    addEventListener('pointercancel', up, true);
  }

  function columnMenu(column: Column): MenuItem[] {
    const at = shown.indexOf(column);
    const hidden = COLUMNS.filter((c) => layout.hidden.includes(c.id) && !omit.includes(c.id));
    const items: MenuItem[] = [];
    if (column.sort && onsort) {
      items.push({ label: 'Sort ascending', icon: 'arrow-up', run: () => onsort(column.sort!, false) }, { label: 'Sort descending', icon: 'arrow-down', run: () => onsort(column.sort!, true) }, SEPARATOR);
    }
    if (at > 0) items.push({ label: 'Move left', icon: 'chevron-left', hint: 'Alt ←', run: () => shift(column, -1) });
    if (at < shown.length - 1) items.push({ label: 'Move right', icon: 'chevron-right', hint: 'Alt →', run: () => shift(column, 1) });
    if (column.id !== 'favourite') {
      items.push({ label: 'Wider', icon: 'plus', hint: 'Shift →', run: () => resize(column, currentWidth(column) + 24, true) },
        { label: 'Narrower', icon: 'minus', hint: 'Shift ←', run: () => resize(column, currentWidth(column) - 24, true) });
      if (widthOf(column)) items.push({ label: 'Reset width', icon: 'rotate-ccw', run: () => resetWidth(column) });
    }
    if (!column.fixed) items.push({ label: `Hide ${column.label}`, icon: 'x', run: () => { save({ hidden: [...layout.hidden, column.id] }); void refocus('title'); } });
    if (hidden.length) items.push(SEPARATOR, ...hidden.map((c): MenuItem => ({ label: `Show ${c.label}`, icon: 'plus', run: () => save({ hidden: layout.hidden.filter((id) => id !== c.id) }) })));
    items.push(SEPARATOR, { label: 'Reset columns', icon: 'rotate-ccw', run: () => save({ order: ORDER, widths: {}, hidden: [] }) });
    return items;
  }

  /* One tab stop for the whole heading row; arrows walk it. */
  let headFocus = $state<ColumnId>('title');
  const headStop = $derived(shown.some((column) => column.id === headFocus) ? headFocus : shown[0]?.id);
  function headKeys(event: KeyboardEvent, column: Column) {
    const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    const at = shown.indexOf(column);
    if (step && event.altKey) { event.preventDefault(); shift(column, step); }
    else if (step && event.shiftKey) { event.preventDefault(); if (column.id !== 'favourite') resize(column, currentWidth(column) + step * 16, true); }
    else if (step || event.key === 'Home' || event.key === 'End') {
      const to = step ? at + step : event.key === 'Home' ? 0 : shown.length - 1;
      if (to < 0 || to >= shown.length) return;
      event.preventDefault();
      void refocus(shown[to].id);
    } else if (event.key === 'ArrowDown') { event.preventDefault(); list?.focus(); }
  }
  function headClick(event: MouseEvent, column: Column) {
    if (dragged) return;
    if (column.sort && onsort) onsort(column.sort);
    else menu.open(event, `${column.label} column`, columnMenu(column));
  }

  /* ---------- Selection ---------- */
  let seen: TrackSource | undefined;
  $effect(() => {
    if (seen && seen !== source) { selected = new Set(); anchor = -1; active = 0; }
    seen = source;
  });

  function select(index: number, event: { ctrlKey: boolean; shiftKey: boolean }) {
    if (event.shiftKey && anchor >= 0) {
      const [from, to] = [Math.min(anchor, index), Math.max(anchor, index)];
      selected = new Set(Array.from({ length: to - from + 1 }, (_, i) => from + i));
    } else if (event.ctrlKey) {
      const next = new Set(selected);
      if (!next.delete(index)) next.add(index);
      selected = next;
      anchor = index;
    } else {
      selected = new Set([index]);
      anchor = index;
    }
  }
  function onkey(event: KeyboardEvent) {
    if (event.key.toLowerCase() === 'a' && event.ctrlKey && !event.shiftKey && !event.altKey) {
      event.preventDefault();
      selected = new Set(Array.from({ length: source.pages.total }, (_, i) => i));
      announcer.say(`${counted(selected.size, 'track')} selected`);
    } else if (event.key === 'Escape' && selected.size) {
      event.preventDefault();
      selected = new Set();
    } else if (event.key === 'ArrowUp' && event.altKey) {
      event.preventDefault();
      void refocus(headStop);
    }
  }
  function onmenu(index: number, at: { x: number; y: number }, opener: HTMLElement) {
    if (!selected.has(index)) select(index, { ctrlKey: false, shiftKey: false });
    const track = source.pages.at(index);
    const many = selected.size > 1;
    const rows = new Set(selected);
    const ids: Id[] | (() => Promise<Id[]>) = many || !track ? () => idsOf(source, rows) : [track.id];
    menu.openAt(at.x, at.y, many ? `Actions for ${counted(rows.size, 'track')}` : `Actions for ${track?.title ?? 'this track'}`,
      trackActions(ids, many ? undefined : () => source.play(index), many ? undefined : track), opener);
  }
  function onpress(index: number, event: PointerEvent) {
    if (event.ctrlKey || event.shiftKey) return;
    drag.arm(event, () => {
      if (!selected.has(index)) select(index, { ctrlKey: false, shiftKey: false });
      const rows = new Set(selected);
      const title = source.pages.at(index)?.title;
      return { kind: 'tracks', label: rows.size === 1 && title ? title : counted(rows.size, 'track'), trackIds: () => idsOf(source, rows) };
    });
  }
  const rowLabel = (track: Track, index: number) =>
    `${numbering === 'track' ? track.trackNumber ?? index + 1 : index + 1}. ${track.title}, ${track.artist}, ${track.album}, ${clock(track.durationSecs)}${track.id === playingId ? ', now playing' : ''}`;
</script>

{#snippet head()}
  <div class="pp-table__row pp-table__head" role="row" aria-rowindex="1">
    {#each shown as column (column.id)}
      {@const sorted = !!sort && column.sort === sort.key}
      <span class={['pp-th-cell', moving === column.id && 'is-moving', dropBefore === column.id && 'is-drop-before', dropBefore === null && moving && column === shown[shown.length - 1] && 'is-drop-after']}
        role="columnheader" data-col={column.id} aria-sort={column.sort && onsort ? (sorted ? (sort!.descending ? 'descending' : 'ascending') : 'none') : undefined}>
        <button class={['pp-th', column.num && 'pp-th--num']} tabindex={column.id === headStop ? 0 : -1}
          aria-label={column.sort && onsort ? `${column.label}, ${sorted ? (sort!.descending ? 'sorted descending' : 'sorted ascending') : 'not sorted'}. Menu key for column options` : `${column.label} column options`}
          title={column.sort && onsort ? `Sort by ${column.label.toLowerCase()}. Right-click for column options` : `${column.label}: column options`}
          onclick={(event) => headClick(event, column)} onkeydown={(event) => headKeys(event, column)} onfocus={() => (headFocus = column.id)}
          onpointerdown={(event) => headDown(event, column)} oncontextmenu={(event) => menu.open(event, `${column.label} column`, columnMenu(column))}>
          {#if column.id === 'favourite'}<Icon name="heart" />{:else}<span class="pp-th__label">{column.label}</span>{/if}
          {#if sorted}<Icon name={sort!.descending ? 'arrow-down' : 'arrow-up'} />{/if}
        </button>
        {#if column.id !== 'favourite'}
          <span class="pp-th__grip" aria-hidden="true" onpointerdown={(event) => gripDown(event, column)} ondblclick={() => resetWidth(column)}></span>
        {/if}
      </span>
    {/each}
  </div>
{/snippet}

{#snippet row(track: Track, index: number)}
  {#each shown as column (column.id)}
    {#if column.id === 'index'}
      <span class="pp-td pp-td--num pp-td--idx" role="gridcell">{numbering === 'track' ? track.trackNumber ?? index + 1 : count(index + 1)}</span>
    {:else if column.id === 'title'}
      <span class="pp-td pp-td--title" role="gridcell" title={track.title}><Cover coverId={track.coverId} class="pp-cover--xs" /><span>{track.title}</span></span>
    {:else if column.id === 'artist'}
      <span class="pp-td" role="gridcell" title={track.artist}>{track.artist}</span>
    {:else if column.id === 'album'}
      <span class="pp-td" role="gridcell" title={track.album}>{track.album}</span>
    {:else if column.id === 'year'}
      <span class="pp-td pp-td--num" role="gridcell">{track.year ?? ''}</span>
    {:else if column.id === 'playCount'}
      <span class="pp-td pp-td--num" role="gridcell">{count(track.playCount)}</span>
    {:else if column.id === 'quality'}
      <span class="pp-td pp-quality" role="gridcell" title={track.quality}>{track.quality ?? ''}</span>
    {:else if column.id === 'favourite'}
      <span class="pp-td" role="gridcell">{#if track.favourite}<span class="pp-fav" role="img" aria-label="Favourite"><Icon name="heart" solid /></span>{/if}</span>
    {:else}
      <span class="pp-td pp-td--num" role="gridcell">{clock(track.durationSecs)}</span>
    {/if}
  {/each}
{/snippet}

<div class="pp-table pp-table--virtual" bind:this={root} bind:clientWidth={width} style:--pp-table-cols={template}>
  <Virtual bind:this={list} pages={source.pages} {label} role="grid" windowClass="pp-table__body" colcount={shown.length} multiselectable
    rowHeight={32} {minWidth} header={head} headerHeight={HEAD} {lead} {empty} bind:active
    isSelected={(index) => selected.has(index)} itemClass={(track) => `pp-table__row${track && track.id === playingId ? ' is-current' : ''}`} itemLabel={rowLabel} item={row}
    onpick={(index, event) => select(index, event)} onmove={(index, event) => select(index, { ctrlKey: false, shiftKey: event.shiftKey })}
    onopen={(index) => source.play(index)} {onkey} {onmenu} {onpress} />
</div>
