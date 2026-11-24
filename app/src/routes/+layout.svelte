<script lang="ts">
  import '$lib/log';
  import '$lib/theme/tokens.css';
  import '$lib/theme/app.css';
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { announcer } from '$lib/announce.svelte';
  import sprite from '$lib/icons/icons.svg?raw';
  import ContextMenu from '$lib/components/ContextMenu.svelte';
  import InfoPopover from '$lib/components/InfoPopover.svelte';
  import HeaderBar from '$lib/components/HeaderBar.svelte';
  import Jump from '$lib/components/Jump.svelte';
  import NowPlaying from '$lib/components/NowPlaying.svelte';
  import QueuePanel from '$lib/components/QueuePanel.svelte';
  import Sidebar from '$lib/components/Sidebar.svelte';
  import Transport from '$lib/components/Transport.svelte';
  import { menu } from '$lib/components/menu.svelte';
  import DevOverlay from '$lib/debug/Overlay.svelte';
  import DragGhost from '$lib/drag/DragGhost.svelte';
  import { player } from '$lib/player/player.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import { installProofHook } from '$lib/proof/hook';
  import { onboarding } from '$lib/signin/onboarding.svelte';
  import { servers } from '$lib/signin/servers.svelte';
  import { sync } from '$lib/signin/sync.svelte';
  import { theme } from '$lib/theme/theme.svelte';
  import { appWindow, shell } from '$lib/window/shell.svelte';

  let { children } = $props();
  const path = $derived(page.url.pathname.replace(/\/$/, '') || '/');
  /* Whole-window views with their own chrome: the scroll spikes, the first-run card, the mini-player. */
  const bare = $derived(path.startsWith('/spike') || path === '/welcome' || path === '/mini');
  /** Saved view settings are in hand, and we know whether a server exists: pages may render. */
  let ready = $state(false);

  onMount(async () => {
    // Theme first, then show the window: nobody sees the fallback colours flash. No
    // requestAnimationFrame here: a hidden window never gets a frame.
    await theme.start();
    await appWindow()?.show().catch(() => {});
    await Promise.all([shell.start(), prefs.start(), servers.refresh()]);
    // First run, or a set-up that was closed half-way: the onboarding card is the only thing to show (roadmap 1.1).
    if (servers.loaded && !servers.error && !path.startsWith('/spike') && path !== '/mini') {
      const wanted = await onboarding.load(servers.list.length > 0);
      if (wanted && path !== '/welcome') await goto('/welcome', { replaceState: true });
      else if (!wanted && path === '/welcome') await goto('/', { replaceState: true });
    }
    sync.start();
    ready = true;
    await player.start();
    installProofHook();
  });

  const typing = (target: EventTarget | null) =>
    target instanceof HTMLElement && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));

  function onkeydown(event: KeyboardEvent) {
    const key = event.key.toLowerCase();
    const ctrl = event.ctrlKey && !event.altKey && !event.shiftKey;
    if (path === '/welcome' || path.startsWith('/spike')) return;
    if (event.target instanceof HTMLElement && event.target.closest('dialog[open]')) return;
    // An open popover (stream quality, lyrics) takes Escape for itself: it must not also close what is underneath.
    if (event.key === 'Escape' && document.querySelector('[popover]:popover-open')) return;
    if (path === '/mini') {
      if (event.key === ' ' && !typing(event.target) && !(event.target as HTMLElement | null)?.closest('button, [role="slider"]')) { event.preventDefault(); void player.toggle(); }
      return;
    }
    if (ctrl && key === 'k') {
      event.preventDefault();
      shell.jumpOpen = true;
    } else if (ctrl && key === 'q') {
      event.preventDefault();
      if (!shell.jumpOpen && !shell.nowPlaying) shell.toggleQueue(true);
    } else if (ctrl && key === 'n') {
      event.preventDefault();
      if (shell.jumpOpen) return;
      if (shell.nowPlaying) shell.closeNowPlaying(); else shell.openNowPlaying(true);
    } else if (key === 'l' && !event.ctrlKey && !event.altKey && !event.metaKey && !event.defaultPrevented && !shell.jumpOpen && !menu.request && !typing(event.target) && player.current) {
      // L shows and hides lyrics wherever you are. From the keyboard: no animation.
      event.preventDefault();
      shell.toggleLyrics(true);
    } else if (event.key === 'Escape' && !event.defaultPrevented && !shell.jumpOpen && !menu.request) {
      // Innermost first: Now Playing's queue, then Now Playing, then the slide-over queue.
      if (shell.nowPlayingQueue) shell.nowPlayingQueue = false;
      else if (shell.nowPlaying) shell.closeNowPlaying();
      else if (!shell.wide && shell.queueOpen) shell.toggleQueue(true);
    } else if (event.key === ' ' && !event.ctrlKey && !event.altKey && !event.defaultPrevented && !shell.jumpOpen) {
      // Space plays and pauses, unless a field or a control is using it.
      const target = event.target as HTMLElement | null;
      if (typing(target) || target?.closest('button, a, [role="button"], [role="slider"], [role="radio"], [role="switch"], [role="tab"], [role="menuitem"], [role="menuitemcheckbox"]')) return;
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
  {#if ready || path.startsWith('/spike')}{@render children()}{/if}
  <ContextMenu />
{:else}
  <div class={['pp-window', player.playing && 'is-playing', !shell.wide && shell.queueOpen && 'is-queue-over', shell.queueInstant && 'is-queue-instant']}
    data-queue={!shell.wide || shell.queueOpen ? 'open' : 'closed'} data-maximized={shell.maximized}>
    <div class="pp-shell" inert={shell.jumpOpen || shell.nowPlaying}>
      <Sidebar />
      <div class="pp-content">
        <HeaderBar />
        {#if ready}{@render children()}{:else}<main class="pp-main" aria-busy="true"></main>{/if}
      </div>
      <QueuePanel />
    </div>
    <Transport />
    {#if shell.nowPlaying}<NowPlaying />{/if}
  </div>
  <Jump />
  <ContextMenu />
  <InfoPopover />
  <DragGhost />
{/if}
<DevOverlay />
<p class="visually-hidden" role="status" aria-live="polite">{announcer.message}</p>

<style>
  /* Keyboard toggles of the queue do not slide (DESIGN.md, Motion). */
  :global(.pp-window.is-queue-instant .pp-queue) { transition: none; }
</style>
