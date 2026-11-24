<script lang="ts" module>
  import type { Transcode } from '$lib/api';

  /* The song that is playing keeps the stream it started with. When the choice changes under it,
     this remembers what that stream was asked for, so every copy of the panel (transport, Now
     Playing, Settings) offers the same "now or next song" decision until it is made. */
  const held = $state<{ row: { queueId: string; playing: Transcode } | null }>({ row: null });
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import { api, nativeApi } from '$lib/api';
  import type { FormatOffers, ServerAccount, TrackSource } from '$lib/api';
  import { announcer } from '$lib/announce.svelte';
  import { player } from '$lib/player/player.svelte';
  import {
    DEFAULT_RATE, FORMATS, ORIGINAL, RATES, RATE_WORDS, formatName, perHour, sameChoice, serverFormats, sourceFacts, streamLabel, trackSource,
    type Format,
  } from '$lib/player/quality';
  import { appPrefs } from '$lib/settings/appPrefs.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import Icon from './Icon.svelte';
  import Segmented, { type Segment } from './Segmented.svelte';

  /*
   * The stream quality picker's body: Original, or one of the formats the server converts to, and
   * a bitrate. It saves as it changes, as every setting does. The popover on the transport chip and
   * Settings > Playback both show this one component, so a server's default is edited the same way
   * in both places.
   */
  let { server, ondone, settingsLink = false }: { server: ServerAccount; ondone?: () => void; settingsLink?: boolean } = $props();
  const uid = $props.id();

  void appPrefs.load();
  const choice = $derived(appPrefs.value?.transcode[server.id] ?? ORIGINAL);
  const row = $derived(server.active ? player.current : null);
  const stream = $derived(server.active ? player.state?.stream ?? null : null);

  /* ---- What the server can make: asked once per server, then remembered. ---- */
  let offers = $state.raw<FormatOffers | null>(null);
  let checking = $state(false);
  let checkError = $state('');
  function check(refresh = false) {
    const asked = server;
    if (!asked.active) { offers = null; checking = false; checkError = ''; return; }
    checking = true;
    checkError = '';
    serverFormats(asked, refresh).then((found) => {
      if (server.id !== asked.id) return;
      offers = found;
      if (refresh && found) announcer.say(`Checked. ${found.formats.filter((offer) => offer.available).map((offer) => formatName(offer.format)).join(', ') || 'No formats'} available.`);
    }, (reason) => {
      if (server.id !== asked.id) return;
      offers = null;
      checkError = (reason as { message?: string })?.message || 'The server did not answer.';
    }).finally(() => { if (server.id === asked.id) checking = false; });
  }
  $effect(() => {
    void server.id; void server.active;
    untrack(() => check());
  });
  const offer = (format: Format) => offers?.formats.find((entry) => entry.format === format);
  const blocked = (format: Format) => offer(format)?.available === false;
  const refused = $derived(offers?.formats.filter((entry) => !entry.available) ?? []);

  /* ---- The playing track's own file, for the Original line. ---- */
  let source = $state.raw<TrackSource | null>(null);
  $effect(() => {
    const id = row?.track.id;
    source = null;
    if (!id) return;
    let live = true;
    void trackSource(server.id, id).then((found) => { if (live) source = found; });
    return () => { live = false; };
  });

  /* ---- Choosing ---- */
  let saveError = $state('');
  let lastRate = DEFAULT_RATE;
  async function choose(next: Transcode) {
    if (sameChoice(next, choice)) return;
    const before = choice;
    const playing = server.active && player.state?.status !== 'stopped' ? player.current?.queueId : undefined;
    saveError = '';
    if (!await appPrefs.setQuality(server.id, next)) {
      saveError = 'That choice wasn’t saved, so it has been put back.';
      return;
    }
    if (playing && playing === player.current?.queueId && held.row?.queueId !== playing) held.row = { queueId: playing, playing: before };
  }

  /* Original or Convert: two radios. Convert keeps the last format and bitrate that were in use. */
  let lastFormat: Format | null = null;
  const converting = $derived(!!choice.format);
  const anyFormat = $derived(!offers || offers.formats.some((entry) => entry.available));
  $effect(() => { if (choice.format) { lastFormat = choice.format; lastRate = choice.maxBitRate ?? lastRate; } });
  function setMode(convert: boolean) {
    if (!convert) return void choose(ORIGINAL);
    if (converting || !anyFormat) return;
    const format = lastFormat && !blocked(lastFormat) ? lastFormat : FORMATS.find((entry) => !blocked(entry));
    if (format) void choose({ format, maxBitRate: lastRate });
  }
  function modeKeys(event: KeyboardEvent) {
    if (!['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp'].includes(event.key)) return;
    event.preventDefault();
    if (!converting && !anyFormat) return;
    const to = converting ? 'original' : 'convert';
    setMode(!converting);
    (event.currentTarget as HTMLElement).parentElement?.querySelector<HTMLElement>(`[data-value="${to}"]`)?.focus();
  }
  const formatOptions = $derived(FORMATS.map((format): Segment<Format> => ({
    value: format, label: formatName(format),
    note: blocked(format) ? 'Not set up' : format === 'opus' ? 'Recommended' : undefined,
    disabledReason: blocked(format) ? offer(format)?.reason ?? 'This server does not convert to it.' : undefined,
  })));
  const rate = $derived(choice.maxBitRate ?? lastRate);
  /* Our five stops, plus a bitrate saved by an older version if it is not one of them. */
  const rateOptions = $derived([...new Set([...RATES, ...(choice.format && choice.maxBitRate ? [choice.maxBitRate] : [])])].sort((x, y) => x - y)
    .map((value): Segment<number> => ({ value, label: String(value) })));

  /* ---- This song now, or from the next one ---- */
  const waiting = $derived(!!row && held.row?.queueId === row.queueId && !sameChoice(held.row.playing, choice));
  const playingAs = $derived(streamLabel(stream, source, held.row?.playing ?? choice, true).text);
  let applying = $state<{ queueId: string; revision: number; acknowledged: boolean } | null>(null);
  $effect(() => {
    if (!applying) return;
    return nativeApi?.player.subscribeError((failure) => {
      if (failure.code !== 'seek') return;
      applying = null;
      saveError = 'Couldn’t switch this song. It carries on as it was, and the next song uses the new choice.';
    });
  });
  $effect(() => {
    if (!applying?.acknowledged) return;
    const state = player.state;
    if (state && (state.current?.queueId !== applying.queueId || (state.seekRevision >= applying.revision && !state.seekPending))) applying = null;
  });
  async function applyNow() {
    const id = row?.queueId;
    if (!id || applying) return;
    applying = { queueId: id, revision: 0, acknowledged: false };
    try {
      const state = await api.player.applyQuality(id);
      held.row = null;
      announcer.say('Switched this song to the new quality.');
      if (applying) applying = state.seekPending && state.current?.queueId === id ? { queueId: id, revision: state.seekRevision, acknowledged: true } : null;
      ondone?.();
    } catch {
      applying = null;
      saveError = 'Couldn’t switch this song. It carries on as it was, and the next song uses the new choice.';
    }
  }
  function later() {
    held.row = null;
    announcer.say('The new quality starts with the next song.');
    ondone?.();
  }
</script>

<div class="qp" aria-busy={checking}>
  <div class="qp__modes" role="radiogroup" aria-label="Stream quality for {server.name}">
    <button type="button" class="qp__mode" role="radio" data-value="original" aria-checked={!converting}
      tabindex={converting ? -1 : 0} onkeydown={modeKeys} onclick={() => setMode(false)}>
      <span class="qp__mark" aria-hidden="true"></span>
      <span class="qp__text">
        <span class="qp__name">Original</span>
        {#if source}
          <span class="qp__sub">{sourceFacts(source, false)}</span>
          <span class="qp__sub">{[source.lossless ? 'Lossless' : 'The file as it is, not converted', source.bitRateKbps ? `about ${perHour(source.bitRateKbps)}` : null].filter(Boolean).join(' · ')}</span>
        {:else}
          <span class="qp__sub">The file exactly as it is on the server. Nothing is converted.</span>
        {/if}
      </span>
    </button>
    <button type="button" class="qp__mode" role="radio" data-value="convert" aria-checked={converting}
      aria-disabled={!anyFormat && !converting ? 'true' : undefined} aria-describedby={!anyFormat ? `${uid}-none` : undefined}
      tabindex={converting ? 0 : -1} onkeydown={modeKeys} onclick={() => setMode(true)}>
      <span class="qp__mark" aria-hidden="true"></span>
      <span class="qp__text">
        <span class="qp__name">Convert on the server</span>
        <span class="qp__sub">A smaller stream for a slow or metered connection.</span>
      </span>
    </button>
  </div>

  <div class="qp__convert">
    {#if checking && !offers}
      <div class="pp-skel qp__skel" role="status" aria-label="Checking which formats this server converts to"></div>
    {:else}
      <Segmented label="Format" size="l" options={formatOptions} value={choice.format} disabled={!converting}
        onchange={(format) => choose({ format, maxBitRate: rate })} />
    {/if}
    <Segmented label="Bitrate, kilobits per second" options={rateOptions} value={converting ? rate : null} disabled={!converting}
      describedby="{uid}-cost" onchange={(maxBitRate) => choice.format && choose({ format: choice.format, maxBitRate })} />
    <p class="qp__cost" id="{uid}-cost">
      {#if converting}<strong>{rate} kbps</strong>{` · about ${perHour(rate)}${RATE_WORDS[rate] ? ` · ${RATE_WORDS[rate]}` : ''}`}{:else}Bitrates in kbps. Choose “Convert on the server” to use them.{/if}
    </p>
    {#each refused as entry (entry.format)}
      <p class="qp__note"><Icon name="info" /><span>{entry.reason}</span></p>
    {/each}
    {#if !anyFormat}<p class="qp__note" id="{uid}-none"><Icon name="info" /><span>This server isn’t set up to convert audio, so only Original is on offer.</span></p>{/if}
    {#if checkError}
      <p class="qp__note qp__note--bad" role="alert"><Icon name="triangle-alert" /><span>Couldn’t check which formats this server supports. {checkError} You can still choose one.</span>
        <button type="button" class="pp-btn" onclick={() => check(true)}>Check again</button></p>
    {:else if !server.active}
      <p class="qp__note"><Icon name="info" /><span>Formats are checked against a server while it is the one in use.</span></p>
    {/if}
  </div>

  {#if saveError}<p class="qp__note qp__note--bad" role="alert"><Icon name="triangle-alert" /><span>{saveError}</span></p>{/if}

  {#if waiting}
    <div class="qp__apply" role="group" aria-labelledby="{uid}-apply">
      <p id="{uid}-apply">Apply the change. This song is still playing as <strong>{playingAs}</strong>.</p>
      <div class="qp__actions">
        <button type="button" class={['pp-btn', applying && 'is-busy']} aria-disabled={applying ? 'true' : undefined} onclick={applyNow}>This song now</button>
        <button type="button" class="pp-btn pp-btn--primary" onclick={later}>From the next song</button>
      </div>
    </div>
  {/if}

  <p class="qp__foot">
    <span>{server.active && offers ? 'Formats were checked against this server. ' : ''}The bitrate steps are Patina’s own list; the server takes any value.</span>
    {#if settingsLink}<a class="pp-btn pp-btn--quiet" href="/settings?section=playback" onclick={() => { ondone?.(); shell.closeNowPlaying(); }}>Server default…</a>{/if}
  </p>
</div>

<style>
  .qp { display: grid; gap: var(--pp-space-3); min-inline-size: 0; }
  .qp__modes { display: grid; gap: var(--pp-space-1); }
  .qp__mode {
    display: flex; align-items: start; gap: var(--pp-space-3); min-block-size: 44px; min-inline-size: 0; padding: var(--pp-space-2);
    border-radius: var(--pp-radius-s); text-align: start; color: var(--md-sys-color-on-surface);
  }
  .qp__mode:hover { background: var(--pp-state-hover); }
  .qp__mode[aria-disabled="true"] { color: var(--pp-ink-disabled); background: none; }
  /* A radio: a ring, and a dot inside it when chosen. Shape, not only colour. */
  .qp__mark { flex: none; inline-size: 16px; block-size: 16px; margin-block-start: 2px; border-radius: var(--pp-radius-full); border: 2px solid var(--md-sys-color-outline); display: grid; place-items: center; }
  .qp__mode[aria-checked="true"] .qp__mark { border-color: var(--md-sys-color-primary); }
  .qp__mode[aria-checked="true"] .qp__mark::after { content: ""; inline-size: 8px; block-size: 8px; border-radius: var(--pp-radius-full); background: var(--md-sys-color-primary); }
  .qp__mode[aria-disabled="true"] .qp__mark { border-color: var(--pp-ink-disabled); }
  .qp__text { display: grid; min-inline-size: 0; flex: 1; }
  .qp__name { font-weight: 650; }
  .qp__sub { font-size: var(--pp-text-xs); line-height: 1.5; color: var(--md-sys-color-on-surface-variant); font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
  .qp__mode[aria-disabled="true"] .qp__sub { color: inherit; }
  /* The format and bitrate rows belong to "Convert": indented under its label. */
  .qp__convert { display: grid; gap: var(--pp-space-2); padding-inline-start: calc(var(--pp-space-2) + 16px + var(--pp-space-3)); }
  .qp__skel { block-size: 48px; border-radius: var(--pp-radius-s); }
  .qp__cost { font-size: var(--pp-text-xs); color: var(--md-sys-color-on-surface-variant); font-variant-numeric: tabular-nums; }
  .qp__cost strong, .qp__apply strong { color: var(--md-sys-color-on-surface); font-weight: 650; }
  .qp__note { display: flex; align-items: start; gap: var(--pp-space-2); font-size: var(--pp-text-xs); line-height: 1.5; color: var(--md-sys-color-on-surface-variant); flex-wrap: wrap; }
  .qp__note :global(.pp-icon) { flex: none; inline-size: 14px; block-size: 14px; margin-block-start: 2px; }
  .qp__note span { flex: 1; min-inline-size: 0; }
  .qp__note--bad { color: var(--md-sys-color-error); }
  .qp__apply { display: grid; gap: var(--pp-space-2); padding: var(--pp-space-3); border-radius: var(--pp-radius-s); background: var(--md-sys-color-surface-container-highest); font-size: var(--pp-text-s); }
  .qp__apply strong { font-variant-numeric: tabular-nums; }
  .qp__actions { display: flex; justify-content: end; gap: var(--pp-space-2); flex-wrap: wrap; }
  .qp__apply .pp-btn:not(.pp-btn--primary) { background: var(--md-sys-color-surface-container-high); }
  .qp__foot { display: flex; align-items: center; justify-content: space-between; gap: var(--pp-space-3); font-size: var(--pp-text-xs); line-height: 1.5; color: var(--md-sys-color-on-surface-variant); }
  .qp__foot span { flex: 1; min-inline-size: 0; }
  .qp__foot .pp-btn { flex: none; font-size: var(--pp-text-s); }
</style>
