<script lang="ts">
  import '$lib/theme/tokens.css';
  import '$lib/theme/app.css';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { onMount } from 'svelte';
  import sprite from '$lib/icons/icons.svg?raw';
  import ContextMenu from '$lib/components/ContextMenu.svelte';
  import HeaderBar from '$lib/components/HeaderBar.svelte';
  import Jump from '$lib/components/Jump.svelte';
  import QueuePanel from '$lib/components/QueuePanel.svelte';
  import Sidebar from '$lib/components/Sidebar.svelte';
  import Transport from '$lib/components/Transport.svelte';
  import { player } from '$lib/player/player.svelte';
  import { theme } from '$lib/theme/theme.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import { page } from '$app/state';

  let { children } = $props();
  /* The scroll and list spikes are whole-window test pages with their own chrome. */
  const bare = $derived(page.url.pathname.startsWith('/spike'));

  onMount(async () => {
    // Theme first, then show the window: nobody sees the fallback colours flash. No
    // requestAnimationFrame here: a hidden window never gets a frame.
    await theme.start();
    await getCurrentWindow().show().catch(() => {});
    await shell.start();
    await player.start();
  });

  const typing = (target: EventTarget | null) =>
    target instanceof HTMLElement && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));

  function onkeydown(event: KeyboardEvent) {
    const key = event.key.toLowerCase();
    if (event.ctrlKey && !event.altKey && !event.shiftKey && key === 'k') {
      event.preventDefault();
      shell.jumpOpen = true;
    } else if (event.ctrlKey && !event.altKey && !event.shiftKey && key === 'q') {
      event.preventDefault();
      if (!shell.jumpOpen) shell.toggleQueue(true);
    } else if (event.key === 'Escape' && !shell.wide && shell.queueOpen && !shell.jumpOpen && !event.defaultPrevented) {
      shell.toggleQueue(true);
    } else if (event.key === ' ' && !event.ctrlKey && !event.altKey && !event.defaultPrevented && !shell.jumpOpen) {
      // Space plays and pauses, unless a field or a control is using it.
      const target = event.target as HTMLElement | null;
      if (typing(target) || target?.closest('button, a, [role="button"], [role="slider"], [role="radio"], [role="switch"], [role="tab"], [role="menuitem"]')) return;
      event.preventDefault();
      void player.toggle();
    }
  }

  /* No browser context menu on chrome (DESIGN.md "Never"). Text fields keep theirs: copy and paste. */
  const oncontextmenu = (event: MouseEvent) => { if (!typing(event.target)) event.preventDefault(); };
</script>

<svelte:window {onkeydown} {oncontextmenu} />
<!-- eslint-disable-next-line svelte/no-at-html-tags -- our own bundled sprite -->
{@html sprite}

{#if bare}
  {@render children()}
{:else}
  <div class={['pp-window', player.playing && 'is-playing', !shell.wide && shell.queueOpen && 'is-queue-over', shell.queueInstant && 'is-queue-instant']}
    data-queue={!shell.wide || shell.queueOpen ? 'open' : 'closed'} data-maximized={shell.maximized}>
    <div class="pp-shell" inert={shell.jumpOpen}>
      <Sidebar />
      <div class="pp-content">
        <HeaderBar />
        {@render children()}
      </div>
      <QueuePanel />
    </div>
    <Transport />
  </div>
  <Jump />
  <ContextMenu />
{/if}

<style>
  /* Keyboard toggles of the queue do not slide (DESIGN.md, Motion). */
  :global(.pp-window.is-queue-instant .pp-queue) { transition: none; }
</style>
