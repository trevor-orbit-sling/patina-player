<script lang="ts">
  import { afterNavigate } from '$app/navigation';
  import WindowControls from '$lib/window/WindowControls.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import Icon from './Icon.svelte';
  import Kbd from './Kbd.svelte';

  /* The header bar is also the title bar: empty space drags the window, double-click maximises. */
  let at = $state(0);
  let last = $state(0);
  afterNavigate((navigation) => {
    if (navigation.type === 'popstate') at = Math.max(0, at + (navigation.delta ?? 0));
    else if (navigation.type === 'link' || navigation.type === 'goto') last = ++at;
    last = Math.max(last, at);
  });
  const canBack = $derived(at > 0);
  const canForward = $derived(at < last);
</script>

<header class="pp-headerbar" data-tauri-drag-region="deep">
  <div class="pp-headerbar__start">
    <button class="pp-icon-btn" aria-label="Back" title={canBack ? 'Back (Alt+Left)' : 'Nothing to go back to'} aria-disabled={!canBack} class:is-disabled={!canBack} onclick={() => canBack && history.back()}><Icon name="chevron-left" /></button>
    <button class="pp-icon-btn" aria-label="Forward" title={canForward ? 'Forward (Alt+Right)' : 'Nothing to go forward to'} aria-disabled={!canForward} class:is-disabled={!canForward} onclick={() => canForward && history.forward()}><Icon name="chevron-right" /></button>
  </div>
  <button class="pp-jumpfield" aria-keyshortcuts="Control+K" aria-haspopup="dialog" onclick={() => (shell.jumpOpen = true)}>
    <Icon name="search" /><span class="pp-jumpfield__label">Jump to an artist, album, track or action</span><Kbd keys="Ctrl K" />
  </button>
  <div class="pp-headerbar__end">
    <button class="pp-icon-btn" id="pp-queue-toggle" aria-label="Queue" title="Queue (Ctrl+Q)" aria-pressed={shell.queueOpen} aria-keyshortcuts="Control+Q" onclick={(event) => shell.toggleQueue(event.detail === 0)}><Icon name="panel-right" /></button>
    {#if !shell.queueAtCorner}<WindowControls buttons={shell.buttons.right} />{/if}
  </div>
</header>

<style>
  .pp-headerbar__end :global(.pp-winctl) { margin-inline-start: var(--pp-space-2); }
</style>
