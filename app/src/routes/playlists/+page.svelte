<script lang="ts">
  import { api } from '$lib/api';
  import Icon from '$lib/components/Icon.svelte';
  import PageState from '$lib/components/PageState.svelte';
  import { counted, span } from '$lib/format';
  import { query } from '$lib/query.svelte';

  const playlists = query(() => api.library.playlists());
</script>

<svelte:head><title>Playlists · Patina Player</title></svelte:head>

<main class="pp-main" tabindex="-1">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">Playlists</h1>
    {#if playlists.data}<span class="pp-page-head__count">{counted(playlists.data.total, 'playlist')}</span>{/if}
  </div>
  <PageState source={playlists} isEmpty={(data) => data.total === 0}>
    {#snippet loading()}
      <div class="rows">{#each { length: 5 } as _, i (i)}<div class="pp-skel" style:block-size="var(--pp-row-2)"></div>{/each}</div>
    {/snippet}
    {#snippet empty()}
      <div class="pp-empty"><Icon name="list-music" /><p class="pp-empty__title">No playlists yet</p><p>Playlists from your server appear here once it is connected.</p></div>
    {/snippet}
    {#snippet children(data)}
      <ul role="list" class="rows">
        {#each data.items as playlist (playlist.id)}
          <li class="pp-qrow" title={playlist.name}>
            <span class="pp-jump__glyph" aria-hidden="true"><Icon name="list-music" /></span>
            <span class="pp-qrow__text"><span class="pp-qrow__title">{playlist.name}</span></span>
            <span class="pp-qrow__time">{counted(playlist.trackCount, 'track')} · {span(playlist.durationSecs)}</span>
          </li>
        {/each}
      </ul>
    {/snippet}
  </PageState>
</main>

<style>
  .rows { display: grid; gap: 2px; margin-block-start: var(--pp-space-3); max-inline-size: 720px; }
</style>
