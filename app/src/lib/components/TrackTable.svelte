<script lang="ts">
  import type { Track, TrackSort } from '$lib/api';
  import { clock, count } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { trackActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { menu } from './menu.svelte';

  /* An ARIA grid. Click selects, Ctrl and Shift extend, arrows move, Enter or double-click plays.
     Rows are not virtualised yet: the 100k-row windowing proven in the list spike lands with
     roadmap 1.3, on top of this markup. */
  let { tracks, total, sort, onsort, selected = $bindable() }: {
    tracks: Track[]; total: number;
    sort: { key: TrackSort; descending: boolean };
    onsort: (key: TrackSort) => void;
    selected: Set<string>;
  } = $props();

  let focusId = $state<string | null>(null);
  let anchor = -1;
  let body = $state<HTMLDivElement>();
  const tabStop = $derived(tracks.some((track) => track.id === focusId) ? focusId : tracks[0]?.id);
  const playingId = $derived(player.current?.track.id);
  const columns: { key: TrackSort; label: string; cls?: string }[] = [
    { key: 'title', label: 'Title' }, { key: 'artist', label: 'Artist' }, { key: 'album', label: 'Album' },
    { key: 'year', label: 'Year', cls: 'pp-col-opt pp-th--num' }, { key: 'playCount', label: 'Plays', cls: 'pp-col-opt pp-th--num' },
  ];

  const playFrom = (index: number) => void player.playNow(tracks.map((track) => track.id), index);

  function select(index: number, event: { ctrlKey: boolean; shiftKey: boolean }) {
    const id = tracks[index].id;
    if (event.shiftKey && anchor >= 0) {
      const [from, to] = [Math.min(anchor, index), Math.max(anchor, index)];
      selected = new Set(tracks.slice(from, to + 1).map((track) => track.id));
    } else if (event.ctrlKey) {
      const next = new Set(selected);
      if (!next.delete(id)) next.add(id);
      selected = next;
      anchor = index;
    } else {
      selected = new Set([id]);
      anchor = index;
    }
    focusId = id;
  }

  function onkeydown(event: KeyboardEvent, index: number) {
    const to = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: tracks.length - 1, PageDown: index + 10, PageUp: index - 10 }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      const next = Math.min(tracks.length - 1, Math.max(0, to));
      select(next, { ctrlKey: false, shiftKey: event.shiftKey });
      body?.querySelectorAll<HTMLElement>('.pp-table__row')[next]?.focus();
    } else if (event.key === 'Enter') {
      event.preventDefault();
      playFrom(index);
    } else if (event.key === 'a' && event.ctrlKey) {
      event.preventDefault();
      selected = new Set(tracks.map((track) => track.id));
    } else if (event.key === 'Escape' && selected.size) {
      event.preventDefault();
      selected = new Set();
    }
  }

  function oncontextmenu(event: MouseEvent, index: number) {
    const track = tracks[index];
    if (!selected.has(track.id)) select(index, { ctrlKey: false, shiftKey: false });
    const ids = selected.size > 1 ? tracks.filter((t) => selected.has(t.id)).map((t) => t.id) : [track.id];
    menu.open(event, ids.length > 1 ? `Actions for ${ids.length} tracks` : `Actions for ${track.title}`,
      trackActions(ids, ids.length > 1 ? undefined : () => playFrom(index)));
  }
</script>

{#snippet header(key: TrackSort, label: string, cls = '')}
  <span role="columnheader" class={cls} aria-sort={sort.key === key ? (sort.descending ? 'descending' : 'ascending') : 'none'}>
    <button class={['pp-th', cls.includes('num') && 'pp-th--num']} title="Sort by {label.toLowerCase()}" onclick={() => onsort(key)}>
      {label}{#if sort.key === key}<Icon name={sort.descending ? 'arrow-down' : 'arrow-up'} />{/if}
    </button>
  </span>
{/snippet}

<div class="pp-table" role="grid" aria-label="Tracks" aria-multiselectable="true" aria-rowcount={total + 1}>
  <div class="pp-table__row pp-table__head" role="row" aria-rowindex="1">
    <span role="columnheader" class="pp-td--idx">#</span>
    {#each columns as column (column.key)}{@render header(column.key, column.label, column.cls)}{/each}
    <span role="columnheader" class="pp-col-opt">Quality</span>
    <span role="columnheader"><span class="visually-hidden">Favourite</span></span>
    {@render header('durationSecs', 'Time', 'pp-th--num')}
  </div>
  <div class="pp-table__body" role="rowgroup" bind:this={body}>
    {#each tracks as track, index (track.id)}
      <div class={['pp-table__row', track.id === playingId && 'is-current']} role="row" aria-rowindex={index + 2} aria-selected={selected.has(track.id)}
        tabindex={track.id === tabStop ? 0 : -1} onclick={(event) => select(index, event)} ondblclick={() => playFrom(index)}
        onkeydown={(event) => onkeydown(event, index)} oncontextmenu={(event) => oncontextmenu(event, index)} onfocus={() => (focusId = track.id)}>
        <span class="pp-td pp-td--idx" role="gridcell">{index + 1}</span>
        <span class="pp-td pp-td--title" role="gridcell" title={track.title}><Cover coverId={track.coverId} class="pp-cover--xs" /><span>{track.title}</span></span>
        <span class="pp-td" role="gridcell" title={track.artist}>{track.artist}</span>
        <span class="pp-td" role="gridcell" title={track.album}>{track.album}</span>
        <span class="pp-td pp-td--num pp-col-opt" role="gridcell">{track.year ?? ''}</span>
        <span class="pp-td pp-td--num pp-col-opt" role="gridcell">{count(track.playCount)}</span>
        <span class="pp-td pp-quality pp-col-opt" role="gridcell" title={track.quality}>{track.quality ?? ''}</span>
        <span class="pp-td" role="gridcell">{#if track.favourite}<span class="pp-fav" role="img" aria-label="Favourite"><Icon name="heart" solid /></span>{/if}</span>
        <span class="pp-td pp-td--num" role="gridcell">{clock(track.durationSecs)}</span>
      </div>
    {/each}
  </div>
</div>
