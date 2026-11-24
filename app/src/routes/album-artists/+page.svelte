<script lang="ts">
  import { api } from '$lib/api';
  import Cover from '$lib/components/Cover.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import PageState from '$lib/components/PageState.svelte';
  import { counted } from '$lib/format';
  import { query } from '$lib/query.svelte';

  const artists = query(() => api.library.albumArtists());
</script>

<svelte:head><title>Album artists · Patina Player</title></svelte:head>

<main class="pp-main" tabindex="-1">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">Album artists</h1>
    {#if artists.data}<span class="pp-page-head__count">{counted(artists.data.total, 'album artist')}</span>{/if}
  </div>
  <PageState source={artists} isEmpty={(data) => data.total === 0}>
    {#snippet loading()}
      <div class="pp-grid people">{#each { length: 12 } as _, i (i)}<div><div class="pp-skel pp-skel--cover round"></div><div class="pp-skel pp-skel--line" style:inline-size="70%"></div></div>{/each}</div>
    {/snippet}
    {#snippet empty()}
      <div class="pp-empty"><Icon name="mic-vocal" /><p class="pp-empty__title">No album artists yet</p><p>They appear here once a server is connected and its library has synced.</p></div>
    {/snippet}
    {#snippet children(data)}
      <ul role="list" class="pp-grid people">
        {#each data.items as artist (artist.id)}
          <li class="person" title={artist.name}>
            <Cover coverId={artist.coverId} class="pp-cover--round" />
            <span class="pp-tile__title">{artist.name}</span>
            <span class="pp-tile__sub">{counted(artist.albumCount, 'album')} · {counted(artist.trackCount, 'track')}</span>
          </li>
        {/each}
      </ul>
    {/snippet}
  </PageState>
</main>

<style>
  .people { --pp-tile: 144px; margin-block-start: var(--pp-space-4); }
  .person { min-inline-size: 0; text-align: center; }
  .round { border-radius: var(--pp-radius-full); }
</style>
