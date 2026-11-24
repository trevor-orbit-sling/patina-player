<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { api } from '$lib/api';
  import type { Album, AlbumSort } from '$lib/api';
  import Browser from '$lib/components/Browser.svelte';
  import Cover from '$lib/components/Cover.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import { albumActions } from '$lib/components/actions';
  import { counted, span } from '$lib/format';
  import { albumHref, artistHref } from '$lib/nav';
  import { player } from '$lib/player/player.svelte';
  import { query } from '$lib/query.svelte';

  const sorts: { key: AlbumSort; label: string; descending?: boolean }[] = [
    { key: 'recently-added', label: 'Recently added', descending: true }, { key: 'title', label: 'Title' }, { key: 'artist', label: 'Artist' }, { key: 'year', label: 'Year', descending: true },
  ];
  /* Genres link here with ?genre=<id>: the same page, narrowed, with a chip that drops the filter. */
  const genreId = $derived(page.url.searchParams.get('genre'));
  /* Single click opens the album (Trevor's call); the hover badge and menu still play. */
  const openAlbum = (album: Album) => void goto(albumHref(album.id));
  const genre = query(() => (genreId ? api.library.genre(genreId) : Promise.resolve(null)));
</script>

<Browser title="Albums" noun="album" icon="disc-3" settingsKey="albums" {sorts} fetch={(request) => api.library.albums(request)}
  fixedFilter={genreId ? { genreId } : undefined} chips={[{ key: 'favourite', label: 'Favourites' }, { key: 'lossless', label: 'Lossless' }]}
  itemLabel={(album: Album) => `${album.title} by ${album.artist}`} onopen={openAlbum} onpick={openAlbum} actions={albumActions}
  emptyText="Albums appear here once a server is connected and its library has synced.">
  {#snippet filters()}
    {#if genreId}
      <a class="pp-chip is-on" href="/albums" title="Show albums of every genre"><Icon name="tags" />{genre.data?.name ?? 'One genre'}<Icon name="x" /><span class="visually-hidden">Remove genre filter</span></a>
    {/if}
  {/snippet}
  {#snippet tile(album: Album)}
    <div class="pp-tile" title="{album.title} · {album.artist}">
      <span class="pp-tile__art">
        <Cover coverId={album.coverId} />
        <button class="pp-tile__play" tabindex="-1" aria-label="Play {album.title}" onclick={() => player.playAlbum(album.id)}><Icon name="play" solid /></button>
        {#if album.favourite}<span class="pp-tile__badge" role="img" aria-label="Favourite"><Icon name="heart" solid /></span>{/if}
      </span>
      <a class="pp-tile__title" href={albumHref(album.id)} tabindex="-1" draggable="false">{album.title}</a>
      <a class="pp-tile__sub" href={artistHref(album.artistId)} tabindex="-1" draggable="false">{album.artist}{album.year ? ` · ${album.year}` : ''}</a>
    </div>
  {/snippet}
  {#snippet row(album: Album)}
    <div class="pp-qrow" title="{album.title} · {album.artist}">
      <Cover coverId={album.coverId} class="pp-cover--s" />
      <span class="pp-qrow__text">
        <span class="pp-qrow__title"><a class="pp-link" href={albumHref(album.id)} tabindex="-1" draggable="false">{album.title}</a></span>
        <span class="pp-qrow__sub"><a class="pp-link" href={artistHref(album.artistId)} tabindex="-1" draggable="false">{album.artist}</a></span>
      </span>
      {#if album.favourite}<span class="pp-fav" role="img" aria-label="Favourite"><Icon name="heart" solid /></span>{/if}
      <span class="pp-qrow__meta pp-qrow__meta--year">{album.year ?? ''}</span>
      <span class="pp-qrow__meta pp-qrow__meta--wide">{counted(album.trackCount, 'track')} · {span(album.durationSecs)}</span>
    </div>
  {/snippet}
</Browser>
