<script lang="ts" generics="T">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  /* The states a detail page has before its content: failed, still loading, and "that is gone". */
  let { source, noun, backHref, backLabel, children }: {
    source: { data: T | null | undefined; error: string; slow: boolean; retry: () => void };
    noun: string;
    backHref: string;
    backLabel: string;
    children: Snippet<[T]>;
  } = $props();
</script>

{#if source.error}
  <div class="pp-banner" role="alert"><Icon name="triangle-alert" /><span class="pp-banner__text">{source.error} Nothing was changed.</span><button class="pp-btn" onclick={source.retry}>Try again</button></div>
{:else if source.data === undefined}
  {#if source.slow}
    <div class="pp-detail" aria-busy="true" aria-label="Loading {noun}">
      <div class="pp-detail__art"><div class="pp-skel pp-skel--cover"></div></div>
      <div class="pp-detail__text"><div class="pp-skel pp-skel--line" style:inline-size="80px"></div><div class="pp-skel" style:block-size="28px" style:inline-size="min(360px, 70%)"></div><div class="pp-skel pp-skel--line" style:inline-size="220px"></div></div>
    </div>
  {/if}
{:else if source.data === null}
  <div class="pp-empty">
    <Icon name="cloud-off" />
    <p class="pp-empty__title">This {noun} is no longer in your library</p>
    <p>It may have been removed or renamed on the server since the last sync.</p>
    <a class="pp-btn" href={backHref}>{backLabel}</a>
  </div>
{:else}
  {@render children(source.data)}
{/if}
