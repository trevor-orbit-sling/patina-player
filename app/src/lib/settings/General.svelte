<script lang="ts">
  import { api } from '$lib/api';
  import type { CacheUsage } from '$lib/api';
  import { announcer } from '$lib/announce.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import { count } from '$lib/format';
  import { query } from '$lib/query.svelte';
  import { appPrefs } from './appPrefs.svelte';

  /* Settings > General: start-up, notifications, what closing the window does, and the caches.
     Every control saves as it changes. Language is not offered yet, so it is not shown. */
  void appPrefs.load();
  const p = $derived(appPrefs.value);
  const notifications = query(() => api.prefs.notifications());
  let notify = $state<boolean | null>(null);
  $effect(() => { if (notifications.data !== undefined && notify === null) notify = notifications.data; });
  let notifyError = $state('');
  async function setNotify() {
    const next = !notify;
    notify = next;
    notifyError = '';
    try { await api.prefs.setNotifications(next); } catch { notify = !next; notifyError = 'That change wasn’t saved, so it has been put back.'; }
  }

  let usage = $state.raw<CacheUsage | null>(null);
  let usageError = $state('');
  const readUsage = () => api.prefs.cacheUsage().then((value) => { usage = value; usageError = ''; }).catch(() => (usageError = 'Can’t measure the cache right now.'));
  void readUsage();
  let confirming = $state(false);
  let clearing = $state(false);
  async function clear() {
    clearing = true;
    try {
      const before = usage;
      usage = await api.prefs.clearCache();
      announcer.say(`Cache cleared. ${size((before?.coverBytes ?? 0) + (before?.audioBytes ?? 0))} freed.`);
    } catch { usageError = 'Couldn’t clear the cache. Nothing else was touched.'; }
    clearing = false;
    confirming = false;
  }
  const size = (bytes: number) => (bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(1)} GB` : `${Math.round(bytes / 1024 ** 2)} MB`);
  const LIMITS = [256, 512, 1024, 2048, 4096, 8192];
</script>

{#snippet toggle(id: string, label: string, help: string, on: boolean, flip: () => void)}
  <div class="pp-set-row pp-set-row--switch">
    <span></span>
    <span><span class="pp-set-row__label" id="{id}-l">{label}</span><br /><span class="pp-set-row__help" id="{id}-h">{help}</span></span>
    <button type="button" class="pp-switch" role="switch" aria-checked={on} aria-labelledby="{id}-l" aria-describedby="{id}-h" onclick={flip}></button>
  </div>
{/snippet}

<div class="pp-settings pp-settings--one">
  <div>
    {#if appPrefs.error}<div class="pp-banner" role="alert" style:margin-block-end="var(--pp-space-4)"><Icon name="triangle-alert" /><span class="pp-banner__text">{appPrefs.error}</span>{#if !p}<button class="pp-btn" onclick={() => appPrefs.load()}>Try again</button>{/if}</div>{/if}
    {#if p}
      <section class="pp-set-group" aria-labelledby="g-start">
        <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="g-start">Start-up</h2></div>
        {@render toggle('g-restore', 'Pick up where you stopped', 'Put the last queue back when Patina starts, paused at the same place in the same track.', p.restoreQueue, () => appPrefs.set({ restoreQueue: !p.restoreQueue }))}
      </section>
      <section class="pp-set-group" aria-labelledby="g-desk">
        <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="g-desk">Desktop</h2></div>
        {#if notify !== null}
          {@render toggle('g-notify', 'Notify when the track changes', 'A desktop notification with the title, artist and cover. Not shown while the Patina window has focus.', notify, setNotify)}
        {/if}
        {#if notifyError}<p class="pp-field-msg pp-set-group__msg" role="alert"><Icon name="triangle-alert" /><span>{notifyError}</span></p>{/if}
        {@render toggle('g-close', 'Keep playing when the window is closed', 'With music playing, closing the window hides it and the music carries on. Open Patina again, or use the desktop’s media controls, to bring it back. With nothing playing, closing quits.', p.closeToBackground, () => appPrefs.set({ closeToBackground: !p.closeToBackground }))}
      </section>
      <section class="pp-set-group" aria-labelledby="g-cache">
        <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="g-cache">Cache</h2></div>
        <div class="pp-set-row">
          <span></span>
          <span><label class="pp-set-row__label" for="g-limit">Audio kept on disk</label><br /><span class="pp-set-row__help">Audio you have played is kept so replaying and seeking need no download. The oldest is dropped first when this fills.</span></span>
          <select class="pp-select" id="g-limit" value={String(p.audioCacheMb)} onchange={(event) => appPrefs.set({ audioCacheMb: Number(event.currentTarget.value) }).then(readUsage)}>
            {#each [...new Set([...LIMITS, p.audioCacheMb])].sort((a, b) => a - b) as mb (mb)}<option value={String(mb)}>{size(mb * 1024 ** 2)}</option>{/each}
          </select>
        </div>
        <div class="pp-set-row">
          <span></span>
          <span role="status"><span class="pp-set-row__label">In use now</span><br />
            <span class="pp-set-row__help">{#if usage}{size(usage.audioBytes)} of {size(usage.audioLimitBytes)} audio · {size(usage.coverBytes)} in {count(usage.coverFiles)} covers{:else if usageError}{usageError}{:else}Measuring…{/if}</span></span>
          {#if confirming}
            <span class="pp-cluster">
              <button class={['pp-btn', 'pp-btn--danger', clearing && 'is-busy']} aria-disabled={clearing ? 'true' : undefined} onclick={() => !clearing && clear()}>Clear</button>
              <button class="pp-btn pp-btn--quiet" onclick={() => (confirming = false)}>Keep</button>
            </span>
          {:else}
            <button class="pp-btn" onclick={() => (confirming = true)}>Clear cache…</button>
          {/if}
        </div>
        {#if confirming}<p class="pp-set-row__help pp-set-group__msg" role="status">Clears cached covers and audio. Your library, playlists and settings stay; covers and audio download again as you need them.</p>{/if}
      </section>
    {:else if !appPrefs.error}
      <div class="pp-skel" style:block-size="96px" aria-busy="true" aria-label="Loading settings"></div>
    {/if}
  </div>
</div>
