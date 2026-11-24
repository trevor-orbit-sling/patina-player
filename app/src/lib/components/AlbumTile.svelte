<script lang="ts">
  import type { Album } from '$lib/api';
  import { player } from '$lib/player/player.svelte';
  import { albumActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { menu } from './menu.svelte';

  /* Click selects, double-click or Enter plays, the hover badge plays, right-click has the rest. */
  let { album, showYear = false, selected = false, onselect }: { album: Album; showYear?: boolean; selected?: boolean; onselect?: () => void } = $props();
  const play = () => void player.playAlbum(album.id);
  const sub = $derived(showYear && album.year ? `${album.artist} · ${album.year}` : album.artist);

  function onclick(event: MouseEvent) {
    if ((event.target as Element).closest('.pp-tile__play') || event.detail === 0) play(); // detail 0: Enter or Space
    else onselect?.();
  }
</script>

<button class={['pp-tile', selected && 'is-selected']} title="{album.title} · {album.artist}" aria-pressed={onselect ? selected : undefined}
  {onclick} ondblclick={play} oncontextmenu={(event) => menu.open(event, `Actions for ${album.title}`, albumActions(album))}>
  <span class="pp-tile__art">
    <Cover coverId={album.coverId} />
    <span class="pp-tile__play" aria-hidden="true"><Icon name="play" solid /></span>
    {#if album.favourite}<span class="pp-tile__badge" role="img" aria-label="Favourite"><Icon name="heart" solid /></span>{/if}
  </span>
  <span class="pp-tile__title">{album.title}</span>
  <span class="pp-tile__sub">{sub}</span>
</button>
