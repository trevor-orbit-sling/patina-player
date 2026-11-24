<script lang="ts">
  import { api } from '$lib/api';
  import { player } from '$lib/player/player.svelte';
  import WindowControls from '$lib/window/WindowControls.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import Icon from './Icon.svelte';
  import QueueList from './QueueList.svelte';

  /* Docked beside the browser from 1200 px; below that it slides over it (CSS container query). */
  const queue = $derived(player.queue);
  const hidden = $derived(!shell.queueOpen);
  let closer = $state<HTMLButtonElement>();
  let panel = $state<HTMLElement>();

  /* As a slide-over it covers the header bar's right end, so it takes focus when it opens and gives
     it back to the Queue button when it closes. A click outside closes it. */
  let wasOver = false;
  $effect(() => {
    const over = shell.queueOver;
    if (over && closer) closer.focus({ preventScroll: true });
    // The Hide button leaves the DOM as the panel closes, so focus may already have dropped to <body>.
    else if (!over && wasOver && (panel?.contains(document.activeElement) || document.activeElement === document.body)) document.getElementById('pp-queue-toggle')?.focus();
    wasOver = over;
  });
  function outside(event: PointerEvent) {
    // A menu opened from a queue row is in the top layer, outside the panel: using it is not a click outside.
    if (shell.queueOver && panel && !panel.contains(event.target as Node) && !(event.target as Element).closest?.('.pp-menu')) shell.toggleQueue(false);
  }

</script>

<svelte:window onpointerdown={outside} />

<aside class="pp-queue" aria-label="Queue" inert={hidden} bind:this={panel}>
  <div class="pp-queue__head" data-tauri-drag-region="deep">
    <h2 class="pp-queue__title">Queue</h2>
    <span class="pp-queue__meta"></span>
    {#if queue.length}
      <button class="pp-icon-btn" aria-label="Clear queue" title="Clear queue" onclick={() => api.player.clearQueue()}><Icon name="trash-2" /></button>
    {/if}
    {#if shell.queueOver}
      <button class="pp-icon-btn" bind:this={closer} aria-label="Hide queue" title="Hide queue (Esc)" onclick={(event) => shell.toggleQueue(event.detail === 0)}><Icon name="panel-right" /></button>
    {/if}
    {#if shell.queueAtCorner}<WindowControls buttons={shell.buttons.right} />{/if}
  </div>
  <QueueList />
</aside>
