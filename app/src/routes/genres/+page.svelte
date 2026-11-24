<script lang="ts">
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import type { Genre, GenreSort } from '$lib/api';
  import Browser from '$lib/components/Browser.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import { genreActions } from '$lib/components/actions';
  import { counted } from '$lib/format';
  import { genreHref } from '$lib/nav';

  const sorts: { key: GenreSort; label: string; descending?: boolean }[] = [
    { key: 'name', label: 'Name' }, { key: 'albumCount', label: 'Albums', descending: true }, { key: 'trackCount', label: 'Tracks', descending: true },
  ];
  const open = (genre: Genre) => void goto(genreHref(genre.id));
</script>

<Browser title="Genres" noun="genre" icon="tags" settingsKey="genres" defaultView="list" {sorts} fetch={(request) => api.library.genres(request)}
  itemLabel={(genre: Genre) => genre.name} onopen={open} onpick={open} actions={genreActions}
  emptyText="Genres come from your tracks’ tags once a library has synced.">
  {#snippet tile(genre: Genre)}
    <div class="pp-tile" title={genre.name}>
      <span class="pp-tile__glyph"><Icon name="tags" /></span>
      <span class="pp-tile__title">{genre.name}</span>
      <span class="pp-tile__sub">{counted(genre.albumCount, 'album')}</span>
    </div>
  {/snippet}
  {#snippet row(genre: Genre)}
    <div class="pp-qrow" title={genre.name}>
      <span class="pp-jump__glyph" aria-hidden="true"><Icon name="tags" /></span>
      <span class="pp-qrow__text"><span class="pp-qrow__title">{genre.name}</span></span>
      <span class="pp-qrow__meta pp-qrow__meta--wide">{counted(genre.albumCount, 'album')} · {counted(genre.trackCount, 'track')}</span>
    </div>
  {/snippet}
</Browser>
