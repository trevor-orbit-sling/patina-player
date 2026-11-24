<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Icon from '$lib/components/Icon.svelte';
  import type { WindowButton } from './layout';
  import { shell } from './shell.svelte';

  /* The window's own buttons, since decorations are off. Which ones, and in what order, comes from
     the desktop's button layout (lib/window/layout.ts). */
  let { buttons }: { buttons: WindowButton[] } = $props();
  const win = getCurrentWindow();
</script>

{#if buttons.length}
  <div class="pp-winctl" role="group" aria-label="Window">
    {#each buttons as button (button)}
      {#if button === 'minimize'}
        <button class="pp-winctl__btn" aria-label="Minimise" title="Minimise" onclick={() => win.minimize()}><Icon name="minus" /></button>
      {:else if button === 'maximize'}
        <button class="pp-winctl__btn" aria-label={shell.maximized ? 'Restore' : 'Maximise'} title={shell.maximized ? 'Restore' : 'Maximise'} onclick={() => win.toggleMaximize()}>
          <Icon name={shell.maximized ? 'copy' : 'square'} />
        </button>
      {:else}
        <button class="pp-winctl__btn" aria-label="Close" title="Close" onclick={() => win.close()}><Icon name="x" /></button>
      {/if}
    {/each}
  </div>
{/if}
