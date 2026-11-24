<script lang="ts">
  import { api } from '$lib/api';
  import type { HomeShelf } from '$lib/api';
  import AlbumTile from '$lib/components/AlbumTile.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import PageState from '$lib/components/PageState.svelte';
  import { player } from '$lib/player/player.svelte';
  import { query } from '$lib/query.svelte';

  const shelves = query(() => api.library.home());
  const titles: Record<HomeShelf['id'], string> = {
    'recently-added': 'Recently added', 'recently-played': 'Recently played', 'favourite-albums': 'Favourite albums',
  };
  let selected = $state('');

  async function shuffleAll() {
    const tracks = (await api.library.tracks()).items.map((track) => track.id);
    for (let i = tracks.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [tracks[i], tracks[j]] = [tracks[j], tracks[i]];
    }
    await player.playNow(tracks);
  }
  const scrollShelf = (event: MouseEvent, direction: 1 | -1) => {
    const row = (event.currentTarget as HTMLElement).closest('.pp-shelf')?.querySelector('.pp-shelf__row');
    row?.scrollBy({ left: direction * row.clientWidth * 0.8, behavior: 'smooth' });
  };
</script>

<svelte:head><title>Home · Patina Player</title></svelte:head>

<main class="pp-main" tabindex="-1">
  <div class="pp-page-head">
    <h1 class="pp-page-head__title">Home</h1>
    {#if shelves.data?.length}
      <div class="pp-page-head__tools">
        <button class="pp-btn pp-btn--primary" onclick={shuffleAll}><Icon name="shuffle" />Shuffle all</button>
      </div>
    {/if}
  </div>
  <PageState source={shelves} isEmpty={(data) => data.length === 0}>
    {#snippet loading()}
      <section class="pp-shelf">
        <div class="pp-skel pp-skel--line" style:inline-size="160px"></div>
        <div class="pp-shelf__row" style:margin-block-start="var(--pp-space-3)">
          {#each { length: 7 } as _, i (i)}<div><div class="pp-skel pp-skel--cover"></div><div class="pp-skel pp-skel--line" style:inline-size="80%"></div><div class="pp-skel pp-skel--line" style:inline-size="50%"></div></div>{/each}
        </div>
      </section>
    {/snippet}
    {#snippet empty()}
      <div class="pp-empty">
        <Icon name="disc-3" />
        <p class="pp-empty__title">Your library is empty</p>
        <p>Albums you add, play and favourite show up here once a server is connected.</p>
      </div>
    {/snippet}
    {#snippet children(data)}
      {#each data as shelf (shelf.id)}
        <section class="pp-shelf" aria-labelledby="shelf-{shelf.id}">
          <div class="pp-shelf__head">
            <h2 class="pp-shelf__title" id="shelf-{shelf.id}">{titles[shelf.id]}</h2>
            <div class="pp-shelf__tools">
              <button class="pp-icon-btn" aria-label="Scroll {titles[shelf.id]} back" title="Scroll back" onclick={(event) => scrollShelf(event, -1)}><Icon name="chevron-left" /></button>
              <button class="pp-icon-btn" aria-label="Scroll {titles[shelf.id]} forward" title="Scroll forward" onclick={(event) => scrollShelf(event, 1)}><Icon name="chevron-right" /></button>
            </div>
          </div>
          <div class="pp-shelf__row">
            {#each shelf.albums as album (album.id)}
              <AlbumTile {album} selected={selected === `${shelf.id}/${album.id}`} onselect={() => (selected = `${shelf.id}/${album.id}`)} />
            {/each}
          </div>
        </section>
      {/each}
    {/snippet}
  </PageState>
</main>
