<script lang="ts">
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import type { Playlist, PlaylistSort } from '$lib/api';
  import Browser from '$lib/components/Browser.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import { playlistActions } from '$lib/components/actions';
  import { counted, span } from '$lib/format';
  import { playlistHref } from '$lib/nav';

  const sorts: { key: PlaylistSort; label: string; descending?: boolean }[] = [
    { key: 'name', label: 'Name' }, { key: 'trackCount', label: 'Tracks', descending: true }, { key: 'durationSecs', label: 'Length', descending: true },
  ];
  const open = (playlist: Playlist) => void goto(playlistHref(playlist.id));
</script>

<Browser title="Playlists" noun="playlist" icon="list-music" settingsKey="playlists" defaultView="list" {sorts} fetch={(request) => api.library.playlists(request)}
  itemLabel={(playlist: Playlist) => playlist.name} onopen={open} onpick={open} actions={playlistActions}
  emptyText="Playlists from your server appear here once it is connected.">
  {#snippet tile(playlist: Playlist)}
    <div class="pp-tile" title={playlist.name}>
      <span class="pp-tile__glyph"><Icon name="list-music" /></span>
      <span class="pp-tile__title">{playlist.name}</span>
      <span class="pp-tile__sub">{counted(playlist.trackCount, 'track')}</span>
    </div>
  {/snippet}
  {#snippet row(playlist: Playlist)}
    <div class="pp-qrow" title={playlist.name}>
      <span class="pp-jump__glyph" aria-hidden="true"><Icon name="list-music" /></span>
      <span class="pp-qrow__text"><span class="pp-qrow__title">{playlist.name}</span></span>
      <span class="pp-qrow__meta pp-qrow__meta--wide">{counted(playlist.trackCount, 'track')} · {span(playlist.durationSecs)}</span>
    </div>
  {/snippet}
</Browser>
