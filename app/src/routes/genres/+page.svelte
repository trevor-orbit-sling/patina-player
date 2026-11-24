<script lang="ts">
  import { api } from '$lib/api';
  import Icon from '$lib/components/Icon.svelte';
  import PageState from '$lib/components/PageState.svelte';
  import { counted } from '$lib/format';
  import { query } from '$lib/query.svelte';

  const genres = query(() => api.library.genres());
</script>

<svelte:head><title>Genres · Patina Player</title></svelte:head>

<main class="pp-main" tabindex="-1">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">Genres</h1>
    {#if genres.data}<span class="pp-page-head__count">{counted(genres.data.total, 'genre')}</span>{/if}
  </div>
  <PageState source={genres} isEmpty={(data) => data.total === 0}>
    {#snippet loading()}
      <div class="rows">{#each { length: 8 } as _, i (i)}<div class="pp-skel" style:block-size="var(--pp-row)"></div>{/each}</div>
    {/snippet}
    {#snippet empty()}
      <div class="pp-empty"><Icon name="tags" /><p class="pp-empty__title">No genres yet</p><p>Genres come from your tracks' tags once a library has synced.</p></div>
    {/snippet}
    {#snippet children(data)}
      <ul role="list" class="rows">
        {#each data.items as genre (genre.id)}
          <li class="pp-qrow row" title={genre.name}>
            <span class="pp-jump__glyph" aria-hidden="true"><Icon name="tags" /></span>
            <span class="pp-qrow__text"><span class="pp-qrow__title">{genre.name}</span></span>
            <span class="pp-qrow__time">{counted(genre.albumCount, 'album')} · {counted(genre.trackCount, 'track')}</span>
          </li>
        {/each}
      </ul>
    {/snippet}
  </PageState>
</main>

<style>
  .rows { display: grid; gap: 2px; margin-block-start: var(--pp-space-3); max-inline-size: 720px; }
  .row { block-size: var(--pp-row-2); }
</style>
