<script lang="ts" generics="T">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  /* One place for the states every data page has: failed, still loading, nothing there, loaded. */
  let { source, isEmpty, loading, empty, children }: {
    source: { data: T | undefined; error: string; slow: boolean; retry: () => void };
    isEmpty: (data: T) => boolean;
    /** Shown only once loading has taken 300 ms. Shape it like the content. */
    loading?: Snippet;
    empty: Snippet;
    children: Snippet<[T]>;
  } = $props();
</script>

{#if source.error}
  <div class="pp-banner" role="alert">
    <Icon name="triangle-alert" />
    <span class="pp-banner__text">{source.error} Nothing was changed.</span>
    <button class="pp-btn" onclick={source.retry}>Try again</button>
  </div>
{:else if source.data === undefined}
  {#if source.slow}<div aria-busy="true" aria-label="Loading">{@render loading?.()}</div>{/if}
{:else if isEmpty(source.data)}
  {@render empty()}
{:else}
  {@render children(source.data)}
{/if}
