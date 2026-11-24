<script lang="ts">
  import { api } from '$lib/api';
  import type { Id } from '$lib/api';
  import Icon from './Icon.svelte';

  /* `label` empty means decorative: the title next to it already names the album. */
  let { coverId, label = '', class: extra = '' }: { coverId: Id | null; label?: string; class?: string } = $props();
  let failedId = $state<Id | null>(null);
  /* Ask for about the size it will be drawn at (CoverApi.url): thumbs and queue rows small, tiles
     medium, the detail heading and Now Playing large. Buckets, so a resize does not refetch. */
  const edge = $derived((/--xs|--s\b|--m\b/.test(extra) ? 64 : /np__bg/.test(extra) ? 64 : 256) * Math.min(2, Math.ceil(devicePixelRatio)));
  const url = $derived(coverId && failedId !== coverId ? api.covers.url(coverId, edge) : '');
</script>

{#if url}
  <img class={['pp-cover', extra]} src={url} alt={label} draggable="false" decoding="async" onerror={() => (failedId = coverId)} />
{:else}
  <span class={['pp-cover', 'pp-cover--missing', extra]} role={label ? 'img' : undefined} aria-label={label ? `${label}: no cover art` : undefined} aria-hidden={label ? undefined : 'true'}>
    <Icon name="disc-album" />
  </span>
{/if}
