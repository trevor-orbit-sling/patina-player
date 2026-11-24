<script lang="ts">
  import { api } from '$lib/api';
  import type { ListFilter, TrackSort } from '$lib/api';
  import FilterField from '$lib/components/FilterField.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import SelectionBar from '$lib/components/SelectionBar.svelte';
  import TrackTable from '$lib/components/TrackTable.svelte';
  import { listSource } from '$lib/components/tracks';
  import { count, counted } from '$lib/format';
  import { prefs } from '$lib/prefs.svelte';
  import { live } from '$lib/virtual/pages.svelte';

  /* All tracks: sort by column heading, filter by text and chips. Sort and chips are saved. */
  interface Settings { sort: TrackSort; descending: boolean; favourite: boolean; lossless: boolean }
  const settings = $derived(prefs.get<Settings>('browse:tracks', { sort: 'title', descending: false, favourite: false, lossless: false }));
  const set = (patch: Partial<Settings>) => prefs.set<Settings>('browse:tracks', patch);
  let text = $state('');
  let selected = $state(new Set<number>());

  const filter = $derived<ListFilter>({ ...(text ? { text } : {}), ...(settings.favourite ? { favourite: true } : {}), ...(settings.lossless ? { lossless: true } : {}) });
  const narrowed = $derived(!!text || settings.favourite || settings.lossless);
  const sort = $derived({ key: settings.sort, descending: settings.descending });
  const list = live(() => ({ ...listSource({ sort, filter }), narrowed, sort }));
  const source = $derived(list.current);
  const pages = $derived(source.pages);
  let whole = $state(-1);
  $effect(() => { if (!source.narrowed && pages.total >= 0) whole = pages.total; });

  const onsort = (key: TrackSort, descending?: boolean) =>
    set({ sort: key, descending: descending ?? (settings.sort === key ? !settings.descending : false) });
</script>

<svelte:head><title>Tracks · Patina Player</title></svelte:head>

<main class="pp-main pp-main--flush pp-browse">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">Tracks</h1>
    {#if selected.size > 1}
      <SelectionBar {source} bind:selected />
    {:else if pages.loaded}
      <span class="pp-page-head__count" role="status">{source.narrowed && whole >= 0 ? `${count(pages.total)} of ${counted(whole, 'track')}` : counted(pages.total, 'track')}</span>
    {/if}
  </div>
  <div class="pp-filterbar" role="group" aria-label="Filters">
    <FilterField bind:value={text} label="Filter tracks" placeholder="Filter tracks" />
    <button class="pp-chip" aria-pressed={settings.favourite} onclick={() => set({ favourite: !settings.favourite })}><Icon name="check" class="pp-chip__check" />Favourites</button>
    <button class="pp-chip" aria-pressed={settings.lossless} onclick={() => set({ lossless: !settings.lossless })}><Icon name="check" class="pp-chip__check" />Lossless</button>
  </div>
  <div class="pp-browse__content">
    {#if pages.error}
      <div class="pp-banner" role="alert"><Icon name="triangle-alert" /><span class="pp-banner__text">{pages.error} Nothing was changed.</span><button class="pp-btn" onclick={() => pages.retry()}>Try again</button></div>
    {/if}
    {#if !pages.loaded}
      {#if pages.slow}
        <div class="pp-browse__skeleton pp-browse__skeleton--rows" aria-busy="true" aria-label="Loading tracks">
          {#each { length: 14 } as _, i (i)}<div class="pp-skel" style:block-size="20px" style:inline-size="{90 - (i % 4) * 9}%"></div>{/each}
        </div>
      {/if}
    {:else if pages.total === 0 && source.narrowed}
      <div class="pp-empty">
        <Icon name="list-filter" />
        <p class="pp-empty__title">No tracks match</p>
        <p>{[text && `“${text}”`, settings.favourite && 'Favourites', settings.lossless && 'Lossless'].filter(Boolean).join(' · ')}</p>
        <button class="pp-btn" onclick={() => { text = ''; set({ favourite: false, lossless: false }); }}>Clear filters</button>
      </div>
    {:else if pages.total === 0}
      <div class="pp-empty"><Icon name="music" /><p class="pp-empty__title">No tracks yet</p><p>Tracks appear here once a server is connected and its library has synced.</p></div>
    {:else}
      <TrackTable {source} label="Tracks" settingsKey="tracks" sort={source.sort} {onsort} bind:selected />
    {/if}
  </div>
</main>
