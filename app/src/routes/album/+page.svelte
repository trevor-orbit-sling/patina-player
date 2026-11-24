<script lang="ts">
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import type { AlbumDetail } from '$lib/api';
  import Cover from '$lib/components/Cover.svelte';
  import DetailState from '$lib/components/DetailState.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import SelectionBar from '$lib/components/SelectionBar.svelte';
  import TrackTable from '$lib/components/TrackTable.svelte';
  import { addToQueue, playNext, playNow } from '$lib/components/actions';
  import { fixedSource } from '$lib/components/tracks';
  import { counted, span } from '$lib/format';
  import { artistHref, genreHref } from '$lib/nav';
  import { player } from '$lib/player/player.svelte';
  import { query } from '$lib/query.svelte';

  const id = $derived(page.url.searchParams.get('id') ?? '');
  const wanted = $derived(page.url.searchParams.get('track'));
  const detail = query(() => api.library.album(id));
  const source = $derived(detail.data ? fixedSource(detail.data.tracks) : null);
  const genre = query(() => api.library.genres({ filter: { text: detail.data?.album.genre ?? '\0' }, limit: 5 }));
  const genreId = $derived(genre.data?.items.find((entry) => entry.name === detail.data?.album.genre)?.id);
  let selected = $state(new Set<number>());
  let active = $state(0);

  /* Arriving from a track ("Go to album", a Jump result): that track is the cursor and the selection. */
  $effect(() => {
    const at = detail.data?.tracks.findIndex((track) => track.id === wanted) ?? -1;
    if (at >= 0) { active = at; selected = new Set([at]); }
  });
  const facts = (data: AlbumDetail) => [data.album.year, counted(data.album.trackCount, 'track'), span(data.album.durationSecs), data.album.quality].filter((fact) => fact !== null).map(String);
  const ids = (data: AlbumDetail) => data.tracks.map((track) => track.id);
  function shuffled(data: AlbumDetail) {
    const list = ids(data);
    for (let i = list.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [list[i], list[j]] = [list[j], list[i]]; }
    return list;
  }
</script>

<svelte:head><title>{detail.data?.album.title ?? 'Album'} · Patina Player</title></svelte:head>

<main class="pp-main pp-main--flush pp-main--detail">
  <DetailState source={detail} noun="album" backHref="/albums" backLabel="Go to Albums">
    {#snippet children(data)}
      {#if selected.size > 1 && source}<SelectionBar {source} bind:selected />{/if}
      {#if source}
        <TrackTable {source} label="Tracks on {data.album.title}" settingsKey="album" numbering="track" omit={['album', 'year']} bind:selected bind:active>
          {#snippet lead()}
            <header class="pp-detail">
              <div class="pp-detail__art"><Cover coverId={data.album.coverId} label="Cover of {data.album.title}" /></div>
              <div class="pp-detail__text">
                <p class="pp-detail__kind">Album</p>
                <h1 class="pp-detail__title pp-selectable" title={data.album.title}>{data.album.title}</h1>
                <p class="pp-detail__sub">
                  <strong><a class="pp-link" href={artistHref(data.album.artistId)}>{data.album.artist}</a></strong>
                  {#each facts(data) as fact (fact)}<span>{' · '}{fact}</span>{/each}
                  {#if data.album.genre}<span>{' · '}{#if genreId}<a class="pp-link" href={genreHref(genreId)}>{data.album.genre}</a>{:else}{data.album.genre}{/if}</span>{/if}
                </p>
                <div class="pp-detail__actions">
                  <button class="pp-btn pp-btn--primary" onclick={() => player.playAlbum(data.album.id)}><Icon name="play" solid />Play album</button>
                  <button class="pp-btn" onclick={() => playNow(shuffled(data))}><Icon name="shuffle" />Shuffle</button>
                  <button class="pp-btn" onclick={() => playNext(ids(data))}><Icon name="list-start" />Play next</button>
                  <button class="pp-btn" onclick={() => addToQueue(ids(data))}><Icon name="list-end" />Add to queue</button>
                </div>
              </div>
            </header>
          {/snippet}
          {#snippet empty()}
            <div class="pp-empty"><Icon name="music" /><p class="pp-empty__title">This album has no tracks</p><p>The server lists the album but none of its tracks. A rescan on the server usually fixes it.</p></div>
          {/snippet}
        </TrackTable>
      {/if}
    {/snippet}
  </DetailState>
</main>
