<script lang="ts">
  import { goto } from '$app/navigation';
  import type { Album } from '$lib/api';
  import { albumHref, artistHref } from '$lib/nav';
  import { player } from '$lib/player/player.svelte';
  import { albumActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { menu } from './menu.svelte';

  /* A tile that is its own tab stop (Home shelves, an artist's albums). Click selects, double-click
     or Enter plays, the hover badge plays, a click on the title or artist goes there, and
     right-click (or the Menu key) has everything, including "Open album". */
  let { album, showYear = false, selected = false, onselect }: { album: Album; showYear?: boolean; selected?: boolean; onselect?: () => void } = $props();
  const play = () => void player.playAlbum(album.id);
  const sub = $derived(showYear && album.year ? `${album.artist} · ${album.year}` : album.artist);

  function onclick(event: MouseEvent) {
    const target = event.target as Element;
    const href = target.closest<HTMLElement>('[data-href]')?.dataset.href;
    if (target.closest('.pp-tile__play') || event.detail === 0) play(); // detail 0: Enter or Space
    else if (href) void goto(href);
    else onselect?.();
  }
</script>

<button class={['pp-tile', selected && 'is-selected']} title="{album.title} · {album.artist}" aria-pressed={onselect ? selected : undefined}
  {onclick} ondblclick={(event) => !(event.target as Element).closest('[data-href]') && play()} oncontextmenu={(event) => menu.open(event, `Actions for ${album.title}`, albumActions(album))}>
  <span class="pp-tile__art">
    <Cover coverId={album.coverId} />
    <span class="pp-tile__play" aria-hidden="true"><Icon name="play" solid /></span>
    {#if album.favourite}<span class="pp-tile__badge" role="img" aria-label="Favourite"><Icon name="heart" solid /></span>{/if}
  </span>
  <span class="pp-tile__title" data-href={albumHref(album.id)}>{album.title}</span>
  <span class="pp-tile__sub" data-href={artistHref(album.artistId)}>{sub}</span>
</button>
