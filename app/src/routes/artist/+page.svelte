<script lang="ts">
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import type { TrackSort } from '$lib/api';
  import AlbumTile from '$lib/components/AlbumTile.svelte';
  import Cover from '$lib/components/Cover.svelte';
  import DetailState from '$lib/components/DetailState.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import SelectionBar from '$lib/components/SelectionBar.svelte';
  import TrackTable from '$lib/components/TrackTable.svelte';
  import { addToQueue, playNext } from '$lib/components/actions';
  import { listSource } from '$lib/components/tracks';
  import { counted } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { query } from '$lib/query.svelte';
  import { live } from '$lib/virtual/pages.svelte';

  const id = $derived(page.url.searchParams.get('id') ?? '');
  const detail = query(() => api.library.artist(id));
  let sort = $state<{ key: TrackSort; descending: boolean }>({ key: 'album', descending: false });
  const list = live(() => ({ ...listSource({ sort, filter: { artistId: id } }), sort }));
  const source = $derived(list.current);
  /* The tracks are asked for at once, beside the heading, not after it. */
  $effect.pre(() => void source.pages);
  let selected = $state(new Set<number>());
  let chosen = $state('');

  const onsort = (key: TrackSort, descending?: boolean) => (sort = { key, descending: descending ?? (sort.key === key ? !sort.descending : false) });
  const all = () => api.library.trackIds({ filter: { artistId: id }, sort: { key: 'album', descending: false }, limit: 500 });
</script>

<svelte:head><title>{detail.data?.artist.name ?? 'Artist'} · Patina Player</title></svelte:head>

<main class="pp-main pp-main--flush pp-main--detail">
  <DetailState source={detail} noun="artist" backHref="/artists" backLabel="Go to Artists">
    {#snippet children(data)}
      {#if selected.size > 1}<SelectionBar {source} bind:selected />{/if}
      <TrackTable {source} label="Tracks by {data.artist.name}" settingsKey="artist" sort={source.sort} {onsort} omit={['artist']} bind:selected>
        {#snippet lead()}
          <header class="pp-detail">
            <div class="pp-detail__art"><Cover coverId={data.artist.coverId} class="pp-cover--round" /></div>
            <div class="pp-detail__text">
              <p class="pp-detail__kind">Artist</p>
              <h1 class="pp-detail__title pp-selectable" title={data.artist.name}>{data.artist.name}</h1>
              <p class="pp-detail__sub">{counted(data.artist.albumCount, 'album')} · {counted(data.artist.trackCount, 'track')}</p>
              <div class="pp-detail__actions">
                <button class="pp-btn pp-btn--primary" onclick={() => player.playList({ sort: { key: 'album', descending: false }, filter: { artistId: id } }, 0)}><Icon name="play" solid />Play all</button>
                <button class="pp-btn" onclick={() => playNext(all)}><Icon name="list-start" />Play next</button>
                <button class="pp-btn" onclick={() => addToQueue(all)}><Icon name="list-end" />Add to queue</button>
              </div>
            </div>
          </header>
          {#if data.albums.length}
            <div class="pp-section-head"><h2 class="pp-section-title">Albums</h2></div>
            <div class="pp-grid pp-detail-shelf">
              {#each data.albums as album (album.id)}<AlbumTile {album} showYear selected={chosen === album.id} onselect={() => (chosen = album.id)} />{/each}
            </div>
          {/if}
          <div class="pp-section-head"><h2 class="pp-section-title">Tracks</h2></div>
        {/snippet}
        {#snippet empty()}
          <div class="pp-empty"><Icon name="music" /><p class="pp-empty__title">No tracks by this artist</p><p>The server lists the artist but none of their tracks. A rescan on the server usually fixes it.</p></div>
        {/snippet}
      </TrackTable>
    {/snippet}
  </DetailState>
</main>
