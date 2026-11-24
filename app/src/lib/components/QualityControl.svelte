<script lang="ts">
  import { tick } from 'svelte';
  import type { TrackSource } from '$lib/api';
  import { player } from '$lib/player/player.svelte';
  import { ORIGINAL, streamFacts, streamLabel, trackSource } from '$lib/player/quality';
  import { appPrefs } from '$lib/settings/appPrefs.svelte';
  import { servers } from '$lib/signin/servers.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import Icon from './Icon.svelte';
  import QualityPanel from './QualityPanel.svelte';

  /*
   * The stream chip: what is reaching the speakers right now ("FLAC 16/44.1", "Opus 192"), read
   * from the decoder. Clicking it opens the quality picker in a popover (ui-craft S3.26): placed
   * beside the chip, flipped when there is no room, focus moved in and handed back.
   */
  let { compact = false }: { compact?: boolean } = $props();
  const uid = $props.id();
  const server = $derived(servers.active);
  const row = $derived(player.current);
  const stream = $derived(player.state?.stream ?? null);
  const choice = $derived(server && appPrefs.value?.transcode[server.id] || ORIGINAL);
  void appPrefs.load();

  let source = $state.raw<TrackSource | null>(null);
  $effect(() => {
    const id = row?.track.id;
    const account = server?.id;
    source = null;
    if (!id || !account) return;
    let live = true;
    void trackSource(account, id).then((found) => { if (live) source = found; });
    return () => { live = false; };
  });
  const label = $derived(streamLabel(stream, source, choice, true, !!row));

  let trigger = $state<HTMLButtonElement>();
  let panel = $state<HTMLDivElement>();
  let open = $state(false);
  let instant = $state(false);
  let wasOpen = false;

  /* Above the chip when it fits (the transport sits at the bottom of the window), else below.
     Kept 5 px inside the window, and grown from the chip's corner. */
  function place() {
    if (!trigger || !panel) return;
    const chip = trigger.getBoundingClientRect();
    const box = panel.getBoundingClientRect();
    const gap = 8, edge = 5;
    const above = chip.top - gap - box.height >= edge || chip.top > innerHeight - chip.bottom;
    const top = Math.max(edge, Math.min(innerHeight - box.height - edge, above ? chip.top - gap - box.height : chip.bottom + gap));
    const left = Math.max(edge, Math.min(innerWidth - box.width - edge, chip.right - box.width));
    panel.style.top = `${top}px`;
    panel.style.left = `${left}px`;
    panel.style.transformOrigin = `${Math.round(chip.left + chip.width / 2 - left)}px ${above ? '100%' : '0%'}`;
  }

  async function toggle(event: MouseEvent) {
    // Light dismiss already closed it on pointerdown: this click must not open it again.
    if (wasOpen) { wasOpen = false; return; }
    if (!panel) return;
    instant = event.detail === 0;
    open = true; // the panel's body renders now, so it can be measured and focused before the toggle event arrives
    await tick();
    panel.showPopover();
    place();
    await tick();
    place();
    panel.querySelector<HTMLElement>('.qp__mode[tabindex="0"]')?.focus({ preventScroll: true });
  }
  function ontoggle(event: ToggleEvent) {
    open = event.newState === 'open';
    if (!open && (panel?.contains(document.activeElement) || document.activeElement === document.body)) trigger?.focus({ preventScroll: true });
  }
  const close = () => panel?.hidePopover();
  /* The panel grows when a format is chosen and when the "now or next song" row appears. */
  $effect(() => {
    if (!open || !panel) return;
    const watch = new ResizeObserver(place);
    watch.observe(panel);
    addEventListener('resize', place);
    return () => { watch.disconnect(); removeEventListener('resize', place); };
  });
  $effect(() => { if (shell.jumpOpen || (compact && shell.nowPlaying)) close(); });
</script>

{#if server && appPrefs.value}
  <button type="button" class={['q-chip', compact && 'q-chip--compact']} bind:this={trigger} aria-haspopup="dialog" aria-expanded={open} aria-controls="{uid}-pop"
    aria-busy={label.busy} aria-label="Stream quality: {label.spoken}. Change" title="Stream quality: {label.spoken}" onpointerdown={() => wasOpen = open} onclick={toggle}>
    <span class="q-chip__face"><span>{label.text}</span>{#if label.converted}<Icon name="refresh-cw" />{/if}</span>
  </button>
  <div id="{uid}-pop" class={['q-pop', instant && 'is-instant']} popover="auto" role="dialog" aria-labelledby="{uid}-title" bind:this={panel} {ontoggle}>
    <header class="q-pop__head">
      <h2 id="{uid}-title">Stream quality</h2>
      <p class="q-pop__server" title={server.name}>{server.name}</p>
    </header>
    {#if stream}<p class="q-pop__now"><Icon name="audio-lines" /><span>Playing now: <strong>{streamFacts(stream)}</strong></span></p>{/if}
    {#if open}<QualityPanel {server} ondone={close} settingsLink />{/if}
  </div>
{/if}

<style>
  /* 24 px tall to the eye, 32 px to the pointer. */
  .q-chip { display: inline-grid; place-items: center; min-block-size: var(--pp-control); flex: none; border-radius: var(--pp-radius-s); transition: transform var(--pp-dur-press) var(--pp-ease-out); }
  .q-chip__face {
    display: inline-flex; align-items: center; gap: 6px; block-size: 24px; padding-inline: var(--pp-space-2);
    border-radius: var(--pp-radius-s); white-space: nowrap; font-size: var(--pp-text-xs); font-weight: 550; font-variant-numeric: tabular-nums;
    color: var(--md-sys-color-on-surface-variant); box-shadow: inset 0 0 0 1px var(--md-sys-color-outline);
  }
  .q-chip:hover .q-chip__face, .q-chip[aria-expanded="true"] .q-chip__face { background: var(--pp-state-hover); color: var(--md-sys-color-on-surface); }
  .q-chip:active { transform: scale(0.97); }
  .q-chip :global(.pp-icon) { inline-size: 12px; block-size: 12px; flex: none; }
  .q-pop {
    position: fixed; inset: auto; margin: 0; border: 0; inline-size: min(360px, calc(100vw - 10px)); max-block-size: calc(100vh - 10px); overflow-y: auto;
    padding: var(--pp-space-4); border-radius: var(--pp-radius-l); gap: var(--pp-space-3);
    background: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface);
    box-shadow: var(--pp-shadow-float), 0 0 0 1px var(--md-sys-color-outline-variant);
    font: var(--pp-text-m)/1.43 var(--pp-font-ui);
    opacity: 0; transform: scale(0.97);
    transition: opacity var(--pp-dur-pop) var(--pp-ease-out), transform var(--pp-dur-pop) var(--pp-ease-out),
      display var(--pp-dur-pop) allow-discrete, overlay var(--pp-dur-pop) allow-discrete;
  }
  .q-pop:popover-open { display: grid; opacity: 1; transform: none; }
  @starting-style { .q-pop:popover-open { opacity: 0; transform: scale(0.97); } }
  /* Opened from the keyboard: simply there (DESIGN.md, Motion). */
  .q-pop.is-instant { transition: none; }
  @media (prefers-reduced-motion: reduce) { .q-pop { transform: none; transition-property: opacity, display, overlay; } @starting-style { .q-pop:popover-open { transform: none; } } }
  .q-pop__head { display: flex; align-items: baseline; justify-content: space-between; gap: var(--pp-space-3); }
  .q-pop__head h2 { font-size: var(--pp-text-l); font-weight: 650; }
  .q-pop__server { font-size: var(--pp-text-xs); color: var(--md-sys-color-on-surface-variant); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-inline-size: 0; }
  .q-pop__now { display: flex; align-items: center; gap: var(--pp-space-2); font-size: var(--pp-text-xs); color: var(--md-sys-color-on-surface-variant); font-variant-numeric: tabular-nums; }
  .q-pop__now :global(.pp-icon) { inline-size: 14px; block-size: 14px; flex: none; }
  .q-pop__now strong { color: var(--md-sys-color-on-surface); font-weight: 650; }
</style>
