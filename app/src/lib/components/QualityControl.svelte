<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { api, nativeApi } from '$lib/api';
  import type { ServerAccount, Transcode } from '$lib/api';
  import { player } from '$lib/player/player.svelte';
  import { ORIGINAL, QUALITY_RATES, probeQuality, qualityFormats, qualityValue, streamLabel } from '$lib/player/quality';
  import { appPrefs } from '$lib/settings/appPrefs.svelte';
  import { servers } from '$lib/signin/servers.svelte';
  import Icon from './Icon.svelte';

  let { compact = false, account }: { compact?: boolean; account?: ServerAccount } = $props();
  const server = $derived(account ?? servers.active);
  const rowId = $derived(player.current?.queueId);
  const trackId = $derived(player.current?.track.id);
  let negotiated = $state.raw<NonNullable<Transcode['format']>[] | null>(null);
  $effect(() => {
    const id = rowId;
    void trackId;
    const row = untrack(() => player.current);
    const active = server;
    negotiated = null;
    if (!id || !row || !active?.active) return;
    let live = true;
    void probeQuality(active, row).then((formats) => { if (live) negotiated = formats; });
    return () => { live = false; };
  });
  const choice = $derived(server && appPrefs.value?.transcode[server.id] || ORIGINAL);
  const actual = $derived(streamLabel(server?.active ? player.state?.stream ?? null : null));
  const options = $derived(server ? qualityFormats(server, choice, negotiated) : []);
  let select = $state<HTMLSelectElement>();
  const dialogTitle = $props.id();
  let dialog = $state<HTMLDialogElement>();
  let offer = $state<{ queueId: string; selected: string } | null>(null);
  let saving = $state(false);
  let applying = $state<{ queueId: string; revision: number; acknowledged: boolean } | null>(null);
  let error = $state('');

  void appPrefs.load();
  $effect(() => {
    if (!applying) return;
    return nativeApi?.player.subscribeError((failure) => {
      if (failure.code !== 'seek') return;
      applying = null;
      error = 'Couldn’t switch this track’s quality.';
    });
  });
  $effect(() => {
    if (!applying?.acknowledged) return;
    const state = player.state;
    if (state && (state.current?.queueId !== applying.queueId
      || (state.seekRevision >= applying.revision && !state.seekPending))) applying = null;
  });
  $effect(() => {
    if (offer && player.current?.queueId !== offer.queueId) dialog?.close();
  });

  async function change(value: string) {
    if (!server || saving) return;
    const current = player.current?.queueId;
    const [format, rate] = value.split(':');
    const quality: Transcode = { format: (format || null) as Transcode['format'], maxBitRate: Number(rate) || null };
    if (qualityValue(quality) === qualityValue(choice)) return;
    saving = true;
    error = '';
    const saved = await appPrefs.setQuality(server.id, quality);
    saving = false;
    if (!saved) {
      error = 'Couldn’t save stream quality.';
      if (select) select.value = qualityValue(choice);
      return;
    }
    if (server.active && current && current === player.current?.queueId
      && player.state?.status !== 'stopped' && player.state?.stream) {
      const selected = [...(select?.options ?? [])].find((option) => option.value === value)?.textContent ?? '';
      offer = { queueId: current, selected };
      await tick();
      dialog?.showModal();
    }
  }

  async function applyNow() {
    const id = offer?.queueId;
    dialog?.close();
    if (!id) return;
    applying = { queueId: id, revision: 0, acknowledged: false };
    try {
      const state = await api.player.applyQuality(id);
      if (applying) applying = state.seekPending && state.current?.queueId === id
        ? { queueId: id, revision: state.seekRevision, acknowledged: true }
        : null;
    } catch {
      applying = null;
      error = 'Couldn’t switch this track’s quality.';
    }
  }
</script>

{#if server && appPrefs.value}
  <div class={['pp-quality-control', compact && 'compact']}>
    {#if actual}<span class="actual" title="Playing {actual}"><Icon name="audio-lines" />{actual}</span>{/if}
    <select bind:this={select} class="pp-select" aria-label={account ? `Stream quality for ${server.name}` : "Stream quality"} title="Stream quality for {server.name}"
      value={qualityValue(choice)} disabled={saving || !!applying} onchange={(event) => change(event.currentTarget.value)}>
      <option value="">Original</option>
      {#each options as format (format.value)}
        <optgroup label={format.label}>
          {#if choice.format === format.value && (!choice.maxBitRate || !QUALITY_RATES.includes(choice.maxBitRate) || format.value === 'flac')}
            <option value={qualityValue(choice)}>{format.label} {choice.maxBitRate ?? '· Server’s choice'}</option>
          {/if}
          {#if format.value !== 'flac'}
            {#each QUALITY_RATES as rate (rate)}
              <option value="{format.value}:{rate}">{format.label} ≤{rate}</option>
            {/each}
          {/if}
        </optgroup>
      {/each}
    </select>
    {#if error}<p class="quality-error" role="alert">{error}</p>{/if}
  </div>
{/if}

<dialog bind:this={dialog} aria-labelledby={dialogTitle}
  onclose={() => { offer = null; select?.focus({ preventScroll: true }); }}>
  {#if offer}
    <h2 id={dialogTitle}>Apply {offer.selected} now?</h2>
    <p>The current track will restart at the same position.</p>
    <div class="actions">
      <button class="pp-btn" onclick={() => dialog?.close()}>Next track</button>
      <button class="pp-btn pp-btn--primary" onclick={applyNow}>Apply now</button>
    </div>
  {/if}
</dialog>

<style>
  .pp-quality-control { display: inline-flex; align-items: center; gap: var(--pp-space-2); position: relative; }
  .compact { gap: var(--pp-space-1); }
  .compact select { max-inline-size: 130px; padding-inline: var(--pp-space-2); }
  .actual { display: inline-flex; align-items: center; gap: var(--pp-space-1); white-space: nowrap; font-size: var(--pp-text-xs); color: var(--md-sys-color-on-surface-variant); }
  .quality-error { position: absolute; inset-block-end: calc(100% + var(--pp-space-2)); inset-inline-end: 0; z-index: 2; inline-size: max-content; max-inline-size: 240px; padding: var(--pp-space-2); background: var(--md-sys-color-error-container); color: var(--md-sys-color-on-error-container); border-radius: var(--pp-radius-s); }
  dialog { inline-size: min(400px, calc(100% - 32px)); padding: var(--pp-space-5); border: 0; border-radius: var(--pp-radius-l); background: var(--md-sys-color-surface-container-high); color: var(--md-sys-color-on-surface); box-shadow: var(--pp-shadow-float); }
  dialog::backdrop { background: var(--pp-scrim); }
  h2 { font-size: var(--pp-text-l); margin-block-end: var(--pp-space-2); }
  .actions { display: flex; justify-content: end; gap: var(--pp-space-2); margin-block-start: var(--pp-space-5); }
</style>
