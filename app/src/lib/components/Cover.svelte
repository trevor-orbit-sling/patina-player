<script lang="ts">
  import { api } from '$lib/api';
  import type { Id } from '$lib/api';
  import Icon from './Icon.svelte';

  /* `label` empty means decorative: the title next to it already names the album. */
  /* `size` is the edge it is drawn at, in CSS pixels, when the class does not say (the big Now Playing
     cover). `ratio` reports the picture's own width over height once it has loaded: 1 until then. */
  let { coverId, label = '', class: extra = '', size, ratio = $bindable(1) }: { coverId: Id | null; label?: string; class?: string; size?: number; ratio?: number } = $props();
  $effect(() => { void coverId; ratio = 1; });
  let failedId = $state<Id | null>(null);
  /* Ask for about the size it will be drawn at (CoverApi.url): thumbs and queue rows small, tiles
     medium, the detail heading and Now Playing large. Buckets, so a resize does not refetch. */
  const edge = $derived((size ?? (/--xs|--s\b|--m\b/.test(extra) ? 64 : /np__bg/.test(extra) ? 64 : 256)) * Math.min(2, Math.ceil(devicePixelRatio)));
  const url = $derived(coverId && failedId !== coverId ? api.covers.url(coverId, edge) : '');
</script>

{#if url}
  <img class={['pp-cover', extra]} src={url} alt={label} draggable="false" decoding="async" onerror={() => (failedId = coverId)}
    onload={(event) => { const img = event.currentTarget as HTMLImageElement; if (img.naturalWidth && img.naturalHeight) ratio = img.naturalWidth / img.naturalHeight; }} />
{:else}
  <span class={['pp-cover', 'pp-cover--missing', extra]} role={label ? 'img' : undefined} aria-label={label ? `${label}: no cover art` : undefined} aria-hidden={label ? undefined : 'true'}>
    <Icon name="disc-album" />
  </span>
{/if}
