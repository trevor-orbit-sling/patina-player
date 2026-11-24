<script lang="ts">
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import DetailState from '$lib/components/DetailState.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import SelectionBar from '$lib/components/SelectionBar.svelte';
  import TrackTable from '$lib/components/TrackTable.svelte';
  import { addToQueue, playNext } from '$lib/components/actions';
  import { listSource } from '$lib/components/tracks';
  import { counted, span } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { query } from '$lib/query.svelte';

  const id = $derived(page.url.searchParams.get('id') ?? '');
  const detail = query(() => api.library.playlist(id));
  /* No sort: a playlist plays in its own order. */
  const source = $derived(listSource({ filter: { playlistId: id } }));
  /* The tracks are asked for at once, beside the heading, not after it. */
  $effect.pre(() => void source.pages);
  let selected = $state(new Set<number>());
  const all = () => api.library.trackIds({ filter: { playlistId: id }, limit: 500 });
</script>

<svelte:head><title>{detail.data?.name ?? 'Playlist'} · Patina Player</title></svelte:head>

<main class="pp-main pp-main--flush pp-main--detail">
  <DetailState source={detail} noun="playlist" backHref="/playlists" backLabel="Go to Playlists">
    {#snippet children(playlist)}
      {#if selected.size > 1}<SelectionBar {source} bind:selected />{/if}
      <TrackTable {source} label="Tracks in {playlist.name}" settingsKey="playlist" bind:selected>
        {#snippet lead()}
          <header class="pp-detail">
            <div class="pp-detail__art"><span class="pp-tile__glyph"><Icon name="list-music" /></span></div>
            <div class="pp-detail__text">
              <p class="pp-detail__kind">Playlist</p>
              <h1 class="pp-detail__title pp-selectable" title={playlist.name}>{playlist.name}</h1>
              <p class="pp-detail__sub">{counted(playlist.trackCount, 'track')} · {span(playlist.durationSecs)}</p>
              <div class="pp-detail__actions">
                <button class="pp-btn pp-btn--primary" onclick={() => player.playList({ filter: { playlistId: id } }, 0)}><Icon name="play" solid />Play playlist</button>
                <button class="pp-btn" onclick={() => playNext(all)}><Icon name="list-start" />Play next</button>
                <button class="pp-btn" onclick={() => addToQueue(all)}><Icon name="list-end" />Add to queue</button>
              </div>
            </div>
          </header>
        {/snippet}
        {#snippet empty()}
          <div class="pp-empty"><Icon name="list-music" /><p class="pp-empty__title">This playlist is empty</p><p>Add tracks to it on the server; they appear here after the next sync.</p></div>
        {/snippet}
      </TrackTable>
    {/snippet}
  </DetailState>
</main>
