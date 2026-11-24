<script lang="ts">
  import { api } from '$lib/api';
  import type { TrackSort } from '$lib/api';
  import Icon from '$lib/components/Icon.svelte';
  import PageState from '$lib/components/PageState.svelte';
  import TrackTable from '$lib/components/TrackTable.svelte';
  import { counted } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { query } from '$lib/query.svelte';

  let sort = $state<{ key: TrackSort; descending: boolean }>({ key: 'title', descending: false });
  let selected = $state(new Set<string>());
  const tracks = query(() => api.library.tracks({ sort }));
  const chosen = $derived((tracks.data?.items ?? []).filter((track) => selected.has(track.id)).map((track) => track.id));
  const onsort = (key: TrackSort) => (sort = { key, descending: sort.key === key ? !sort.descending : false });
</script>

<svelte:head><title>Tracks · Patina Player</title></svelte:head>

<main class="pp-main pp-main--flush">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">Tracks</h1>
    {#if chosen.length > 1}
      <div class="pp-batch" role="toolbar" aria-label="Selection">
        <span class="pp-batch__count" role="status">{chosen.length} selected</span>
        <button class="pp-btn pp-btn--tonal" onclick={() => player.playNow(chosen)}><Icon name="play" solid />Play now</button>
        <button class="pp-btn pp-btn--quiet" onclick={() => player.playNext(chosen)}>Play next</button>
        <button class="pp-btn pp-btn--quiet" onclick={() => player.addToQueue(chosen)}>Add to queue</button>
        <button class="pp-icon-btn end" aria-label="Clear selection" title="Clear selection (Esc)" onclick={() => (selected = new Set())}><Icon name="x" /></button>
      </div>
    {:else if tracks.data}
      <span class="pp-page-head__count">{counted(tracks.data.total, 'track')}</span>
    {/if}
  </div>
  <div class="gap"></div>
  <PageState source={tracks} isEmpty={(data) => data.total === 0}>
    {#snippet loading()}
      <div class="skeleton">{#each { length: 14 } as _, i (i)}<div class="pp-skel" style:block-size="20px" style:inline-size="{90 - (i % 4) * 9}%"></div>{/each}</div>
    {/snippet}
    {#snippet empty()}
      <div class="pp-empty"><Icon name="music" /><p class="pp-empty__title">No tracks yet</p><p>Tracks appear here once a server is connected and its library has synced.</p></div>
    {/snippet}
    {#snippet children(data)}
      <TrackTable tracks={data.items} total={data.total} {sort} {onsort} bind:selected />
    {/snippet}
  </PageState>
</main>

<style>
  .end { margin-inline-start: auto; }
  .gap { block-size: var(--pp-space-2); }
  .skeleton { display: grid; gap: var(--pp-space-3); padding: var(--pp-space-3) var(--pp-space-5); align-content: start; }
  main > :global(.pp-banner), main > :global(.pp-empty) { margin-inline: var(--pp-space-5); }
</style>
