<script lang="ts">
  import { api } from '$lib/api';
  import type { AlbumSort } from '$lib/api';
  import AlbumTile from '$lib/components/AlbumTile.svelte';
  import Cover from '$lib/components/Cover.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import PageState from '$lib/components/PageState.svelte';
  import { albumActions } from '$lib/components/actions';
  import { menu } from '$lib/components/menu.svelte';
  import { counted, span } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { query } from '$lib/query.svelte';

  const sorts: { key: AlbumSort; label: string }[] = [
    { key: 'recently-added', label: 'Recently added' }, { key: 'title', label: 'Title' }, { key: 'artist', label: 'Artist' }, { key: 'year', label: 'Year' },
  ];
  let sort = $state<AlbumSort>('recently-added');
  let view = $state<'grid' | 'list'>('grid');
  let tile = $state(160);
  let favouritesOnly = $state(false);
  let losslessOnly = $state(false);
  let selected = $state('');

  const albums = query(() => api.library.albums({ sort: { key: sort, descending: false } }));
  /* Filters run in the UI only while the backend is a mock; pp-library will take them as query terms. */
  const shown = $derived((albums.data?.items ?? []).filter((album) =>
    (!favouritesOnly || album.favourite) && (!losslessOnly || /^(FLAC|ALAC|DSD)/.test(album.quality ?? ''))));
  const viewKeys = (event: KeyboardEvent) => {
    if (!event.key.startsWith('Arrow')) return;
    event.preventDefault();
    view = view === 'grid' ? 'list' : 'grid';
    (event.currentTarget as HTMLElement).parentElement?.querySelector<HTMLElement>(`[data-view="${view}"]`)?.focus();
  };
</script>

<svelte:head><title>Albums · Patina Player</title></svelte:head>

<main class="pp-main" tabindex="-1">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">Albums</h1>
    {#if albums.data}<span class="pp-page-head__count" role="status">{shown.length === albums.data.total ? counted(albums.data.total, 'album') : `${shown.length} of ${counted(albums.data.total, 'album')}`}</span>{/if}
    {#if albums.data?.total}
      <div class="pp-page-head__tools">
        <label class="visually-hidden" for="album-sort">Sort albums by</label>
        <select class="pp-select" id="album-sort" bind:value={sort}>{#each sorts as option (option.key)}<option value={option.key}>{option.label}</option>{/each}</select>
        {#if view === 'grid'}
          <input class="pp-slider" type="range" min="112" max="240" step="8" bind:value={tile} aria-label="Grid size" style:--pp-fill="{((tile - 112) / 128) * 100}%" />
        {/if}
        <div class="pp-seg" role="radiogroup" aria-label="View">
          <button class="pp-seg__opt" role="radio" data-view="grid" aria-checked={view === 'grid'} aria-label="Grid" title="Grid" tabindex={view === 'grid' ? 0 : -1} onclick={() => (view = 'grid')} onkeydown={viewKeys}><Icon name="layout-grid" /></button>
          <button class="pp-seg__opt" role="radio" data-view="list" aria-checked={view === 'list'} aria-label="List" title="List" tabindex={view === 'list' ? 0 : -1} onclick={() => (view = 'list')} onkeydown={viewKeys}><Icon name="list" /></button>
        </div>
      </div>
    {/if}
  </div>
  {#if albums.data?.total}
    <div class="pp-filterbar" role="group" aria-label="Filters">
      <button class="pp-chip" aria-pressed={favouritesOnly} onclick={() => (favouritesOnly = !favouritesOnly)}><Icon name="check" class="pp-chip__check" />Favourites</button>
      <button class="pp-chip" aria-pressed={losslessOnly} onclick={() => (losslessOnly = !losslessOnly)}><Icon name="check" class="pp-chip__check" />Lossless</button>
    </div>
  {/if}
  <PageState source={albums} isEmpty={(data) => data.total === 0}>
    {#snippet loading()}
      <div class="pp-grid" style:--pp-tile="{tile}px">
        {#each { length: 12 } as _, i (i)}<div><div class="pp-skel pp-skel--cover"></div><div class="pp-skel pp-skel--line" style:inline-size="80%"></div><div class="pp-skel pp-skel--line" style:inline-size="50%"></div></div>{/each}
      </div>
    {/snippet}
    {#snippet empty()}
      <div class="pp-empty"><Icon name="disc-3" /><p class="pp-empty__title">No albums yet</p><p>Albums appear here once a server is connected and its library has synced.</p></div>
    {/snippet}
    {#snippet children()}
      {#if shown.length === 0}
        <div class="pp-empty">
          <Icon name="list-filter" />
          <p class="pp-empty__title">No albums match these filters</p>
          <p>{[favouritesOnly && 'Favourites', losslessOnly && 'Lossless'].filter(Boolean).join(' · ')}</p>
          <button class="pp-btn" onclick={() => { favouritesOnly = false; losslessOnly = false; }}>Clear filters</button>
        </div>
      {:else if view === 'grid'}
        <div class="pp-grid" style:--pp-tile="{tile}px">
          {#each shown as album (album.id)}<AlbumTile {album} showYear selected={selected === album.id} onselect={() => (selected = album.id)} />{/each}
        </div>
      {:else}
        <ul role="list" class="rows">
          {#each shown as album (album.id)}
            <li>
              <button class={['pp-qrow', 'row', selected === album.id && 'is-current']} title="{album.title} · {album.artist}" aria-pressed={selected === album.id}
                onclick={(event) => (event.detail === 0 ? void player.playAlbum(album.id) : (selected = album.id))} ondblclick={() => player.playAlbum(album.id)}
                oncontextmenu={(event) => menu.open(event, `Actions for ${album.title}`, albumActions(album))}>
                <Cover coverId={album.coverId} class="pp-cover--s" />
                <span class="pp-qrow__text"><span class="pp-qrow__title">{album.title}</span><span class="pp-qrow__sub">{album.artist}</span></span>
                {#if album.year}<span class="pp-qrow__time">{album.year}</span>{/if}
                <span class="pp-qrow__time meta">{counted(album.trackCount, 'track')}{album.durationSecs ? ` · ${span(album.durationSecs)}` : ''}</span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/snippet}
  </PageState>
</main>

<style>
  .rows { display: grid; gap: 2px; }
  .row { inline-size: 100%; }
  .meta { min-inline-size: 16ch; text-align: end; }
</style>
