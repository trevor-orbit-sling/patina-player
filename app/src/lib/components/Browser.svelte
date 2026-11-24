<script lang="ts" generics="T, K extends string">
  import type { Snippet } from 'svelte';
  import type { ListFilter, Page, PageRequest } from '$lib/api';
  import { count, counted } from '$lib/format';
  import { prefs } from '$lib/prefs.svelte';
  import { Pages, live } from '$lib/virtual/pages.svelte';
  import Virtual from '$lib/virtual/Virtual.svelte';
  import FilterField from './FilterField.svelte';
  import Icon from './Icon.svelte';
  import { menu, type MenuItem } from './menu.svelte';

  /*
   * One browse page (roadmap 1.3): heading with count, sort, grid size and the grid/list switch, a
   * filter bar, then a virtualised grid or list with its loading, empty, no-match and error states.
   * Albums, Artists, Album artists, Genres and Playlists are this component with different words.
   * The view settings are saved per page.
   */
  interface Settings { view: 'grid' | 'list'; tile: number; sort: K; descending: boolean; favourite: boolean; lossless: boolean }
  let {
    title, noun, plural = `${noun}s`, icon, settingsKey, sorts, fetch, fixedFilter, chips = [], defaultView = 'grid',
    tile, row, itemLabel, onopen, onpick, actions, emptyText, filters,
  }: {
    title: string;
    noun: string;
    plural?: string;
    icon: string;
    settingsKey: string;
    /** The first is the default. `descending` is the direction that sort starts in. */
    sorts: { key: K; label: string; descending?: boolean }[];
    fetch: (request: PageRequest<K>) => Promise<Page<T>>;
    /** A filter the page itself imposes (albums of one genre). Not saved. */
    fixedFilter?: ListFilter;
    chips?: { key: 'favourite' | 'lossless'; label: string }[];
    defaultView?: 'grid' | 'list';
    tile: Snippet<[T]>;
    row: Snippet<[T]>;
    itemLabel: (item: T) => string;
    /** Enter or double-click. */
    onopen: (item: T) => void;
    /** A single click, when that should do more than move the cursor. */
    onpick?: (item: T) => void;
    actions: (item: T) => MenuItem[];
    emptyText: string;
    /** Extra chips in the filter bar: what `fixedFilter` is, with a way to drop it. */
    filters?: Snippet;
  } = $props();

  const settings = $derived(prefs.get<Settings>(`browse:${settingsKey}`, {
    view: defaultView, tile: 160, sort: sorts[0].key, descending: sorts[0].descending ?? false, favourite: false, lossless: false,
  }));
  const set = (patch: Partial<Settings>) => prefs.set<Settings>(`browse:${settingsKey}`, patch);
  const sortKey = $derived(sorts.some((option) => option.key === settings.sort) ? settings.sort : sorts[0].key);
  let text = $state('');
  let active = $state(0);

  const filter = $derived<ListFilter>({
    ...fixedFilter, ...(text ? { text } : {}),
    ...(settings.favourite && chips.some((chip) => chip.key === 'favourite') ? { favourite: true } : {}),
    ...(settings.lossless && chips.some((chip) => chip.key === 'lossless') ? { lossless: true } : {}),
  });
  const narrowed = $derived(!!text || !!filter.favourite || !!filter.lossless);
  const list = live(() => {
    const request: PageRequest<K> = { sort: { key: sortKey, descending: settings.descending }, filter };
    return { pages: new Pages<T>((offset, limit) => fetch({ ...request, offset, limit })), narrowed };
  });
  const pages = $derived(list.current.pages);
  /** The filter the list on screen was made with: the heading must not change before the rows do. */
  const shownNarrowed = $derived(list.current.narrowed);
  $effect(() => { void pages; active = 0; });

  /* "214 of 8,000 albums" needs the unfiltered size, which the page learns the first time it shows it. */
  let whole = $state(-1);
  $effect(() => { if (!shownNarrowed && pages.total >= 0) whole = pages.total; });

  function clearFilters() {
    text = '';
    set({ favourite: false, lossless: false } as Partial<Settings>);
  }
  const viewKeys = (event: KeyboardEvent) => {
    if (!event.key.startsWith('Arrow')) return;
    event.preventDefault();
    const next = settings.view === 'grid' ? 'list' : 'grid';
    set({ view: next } as Partial<Settings>);
    (event.currentTarget as HTMLElement).parentElement?.querySelector<HTMLElement>(`[data-view="${next}"]`)?.focus();
  };
  function pickSort(key: K) {
    set({ sort: key, descending: sorts.find((option) => option.key === key)?.descending ?? false } as Partial<Settings>);
  }
  const at = (index: number) => pages.at(index);
</script>

<svelte:head><title>{title} · Patina Player</title></svelte:head>

<main class="pp-main pp-main--flush pp-browse">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">{title}</h1>
    {#if pages.loaded}
      <span class="pp-page-head__count" role="status">{shownNarrowed && whole >= 0 ? `${count(pages.total)} of ${counted(whole, noun, plural)}` : counted(pages.total, noun, plural)}</span>
    {/if}
    <div class="pp-page-head__tools">
      <label class="visually-hidden" for="sort-{settingsKey}">Sort {plural} by</label>
      <select class="pp-select" id="sort-{settingsKey}" value={sortKey} onchange={(event) => pickSort(event.currentTarget.value as K)}>
        {#each sorts as option (option.key)}<option value={option.key}>{option.label}</option>{/each}
      </select>
      <button class="pp-icon-btn" aria-label={settings.descending ? 'Sorted descending. Switch to ascending' : 'Sorted ascending. Switch to descending'}
        title={settings.descending ? 'Descending' : 'Ascending'} onclick={() => set({ descending: !settings.descending } as Partial<Settings>)}>
        <Icon name={settings.descending ? 'arrow-down' : 'arrow-up'} />
      </button>
      {#if settings.view === 'grid'}
        <input class="pp-slider" type="range" min="112" max="240" step="8" value={settings.tile} aria-label="Grid size" title="Grid size"
          style:--pp-fill="{((settings.tile - 112) / 128) * 100}%" oninput={(event) => set({ tile: Number(event.currentTarget.value) } as Partial<Settings>)} />
      {/if}
      <div class="pp-seg" role="radiogroup" aria-label="View">
        <button class="pp-seg__opt" role="radio" data-view="grid" aria-checked={settings.view === 'grid'} aria-label="Grid" title="Grid" tabindex={settings.view === 'grid' ? 0 : -1} onclick={() => set({ view: 'grid' } as Partial<Settings>)} onkeydown={viewKeys}><Icon name="layout-grid" /></button>
        <button class="pp-seg__opt" role="radio" data-view="list" aria-checked={settings.view === 'list'} aria-label="List" title="List" tabindex={settings.view === 'list' ? 0 : -1} onclick={() => set({ view: 'list' } as Partial<Settings>)} onkeydown={viewKeys}><Icon name="list" /></button>
      </div>
    </div>
  </div>
  <div class="pp-filterbar" role="group" aria-label="Filters">
    <FilterField bind:value={text} label="Filter {plural}" placeholder="Filter {plural}" />
    {#each chips as chip (chip.key)}
      <button class="pp-chip" aria-pressed={settings[chip.key]} onclick={() => set({ [chip.key]: !settings[chip.key] } as Partial<Settings>)}><Icon name="check" class="pp-chip__check" />{chip.label}</button>
    {/each}
    {@render filters?.()}
  </div>
  <div class="pp-browse__content">
    {#if pages.error}
      <div class="pp-banner" role="alert">
        <Icon name="triangle-alert" />
        <span class="pp-banner__text">{pages.error} Nothing was changed.</span>
        <button class="pp-btn" onclick={() => pages.retry()}>Try again</button>
      </div>
    {/if}
    {#if !pages.loaded}
      {#if pages.slow}
        <div aria-busy="true" aria-label="Loading {plural}" class={settings.view === 'grid' ? 'pp-grid pp-browse__skeleton' : 'pp-browse__skeleton pp-browse__skeleton--rows'} style:--pp-tile="{settings.tile}px">
          {#if settings.view === 'grid'}
            {#each { length: 14 } as _, i (i)}<div><div class="pp-skel pp-skel--cover"></div><div class="pp-skel pp-skel--line" style:inline-size="80%"></div><div class="pp-skel pp-skel--line" style:inline-size="50%"></div></div>{/each}
          {:else}
            {#each { length: 10 } as _, i (i)}<div class="pp-skel" style:block-size="36px" style:inline-size="{92 - (i % 4) * 8}%"></div>{/each}
          {/if}
        </div>
      {/if}
    {:else if pages.total === 0 && shownNarrowed}
      <div class="pp-empty">
        <Icon name="list-filter" />
        <p class="pp-empty__title">No {plural} match</p>
        <p>{[text && `“${text}”`, ...chips.filter((chip) => settings[chip.key]).map((chip) => chip.label)].filter(Boolean).join(' · ')}</p>
        <button class="pp-btn" onclick={clearFilters}>Clear filters</button>
      </div>
    {:else if pages.total === 0}
      <div class="pp-empty"><Icon name={icon} /><p class="pp-empty__title">No {plural} yet</p><p>{emptyText}</p></div>
    {:else}
      {#key settings.view}
        <Virtual {pages} label={title} bind:active tile={settings.view === 'grid' ? settings.tile : undefined} rowHeight={48}
          item={settings.view === 'grid' ? tile : row} itemLabel={(item) => itemLabel(item)} itemClass={() => settings.view === 'list' && 'pp-virtual__item--row'}
          onopen={(index) => { const item = at(index); if (item !== undefined) onopen(item); }}
          onpick={(index) => { const item = at(index); if (item !== undefined) onpick?.(item); }}
          onmenu={(index, point, opener) => { const item = at(index); if (item !== undefined) menu.openAt(point.x, point.y, `Actions for ${itemLabel(item)}`, actions(item), opener); }} />
      {/key}
    {/if}
  </div>
</main>
