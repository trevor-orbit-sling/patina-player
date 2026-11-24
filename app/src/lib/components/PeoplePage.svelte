<script lang="ts">
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import type { Artist, ArtistSort } from '$lib/api';
  import { counted } from '$lib/format';
  import { artistHref } from '$lib/nav';
  import { artistActions } from './actions';
  import Browser from './Browser.svelte';
  import Cover from './Cover.svelte';

  /* Artists and Album artists: the same page over two lists. */
  let { kind }: { kind: 'artists' | 'album-artists' } = $props();
  const sorts: { key: ArtistSort; label: string; descending?: boolean }[] = [
    { key: 'name', label: 'Name' }, { key: 'albumCount', label: 'Albums', descending: true }, { key: 'trackCount', label: 'Tracks', descending: true },
  ];
  const open = (artist: Artist) => void goto(artistHref(artist.id));
</script>

<Browser title={kind === 'artists' ? 'Artists' : 'Album artists'} noun={kind === 'artists' ? 'artist' : 'album artist'} icon={kind === 'artists' ? 'mic-vocal' : 'users'}
  settingsKey={kind} {sorts} fetch={(request) => (kind === 'artists' ? api.library.artists(request) : api.library.albumArtists(request))}
  itemLabel={(artist: Artist) => artist.name} onopen={open} onpick={open} actions={artistActions}
  emptyText="They appear here once a server is connected and its library has synced.">
  {#snippet tile(artist: Artist)}
    <div class="pp-tile pp-tile--person" title={artist.name}>
      <span class="pp-tile__art"><Cover coverId={artist.coverId} class="pp-cover--round" /></span>
      <span class="pp-tile__title">{artist.name}</span>
      <span class="pp-tile__sub">{counted(artist.albumCount, 'album')} · {counted(artist.trackCount, 'track')}</span>
    </div>
  {/snippet}
  {#snippet row(artist: Artist)}
    <div class="pp-qrow" title={artist.name}>
      <Cover coverId={artist.coverId} class="pp-cover--s pp-cover--round" />
      <span class="pp-qrow__text"><span class="pp-qrow__title">{artist.name}</span></span>
      <span class="pp-qrow__meta pp-qrow__meta--wide">{counted(artist.albumCount, 'album')} · {counted(artist.trackCount, 'track')}</span>
    </div>
  {/snippet}
</Browser>
