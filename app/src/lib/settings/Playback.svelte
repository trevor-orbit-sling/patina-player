<script lang="ts">
  import { api } from '$lib/api';
  import type { OutputDevice, ReplayGainMode } from '$lib/api';
  import ChipGroup from '$lib/components/ChipGroup.svelte';
  import type { Option } from '$lib/components/chips';
  import Icon from '$lib/components/Icon.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import QualityPanel from '$lib/components/QualityPanel.svelte';
  import { servers } from '$lib/signin/servers.svelte';
  import { appPrefs } from './appPrefs.svelte';

  /* Settings > Playback: where the sound goes, how loud tracks are made to match, and what each
     server is asked to send. Every control saves and takes effect as it changes. */
  void appPrefs.load();
  if (!servers.loaded) void servers.refresh();
  const p = $derived(appPrefs.value);

  /* The backend applies an output choice but does not remember it; the choice is kept with the view settings. */
  let devices = $state.raw<OutputDevice[] | null>(null);
  let deviceError = $state('');
  const chosen = $derived(prefs.get<{ id: string | null }>('output', { id: null }).id);
  const readDevices = () => api.prefs.outputDevices().then((list) => { devices = list; deviceError = ''; }).catch(() => (deviceError = 'Can’t list the audio outputs right now.'));
  void readDevices();
  async function setDevice(value: string) {
    const id = value === '' ? null : value;
    try {
      await api.prefs.setOutputDevice(id);
      prefs.set('output', { id });
      deviceError = '';
    } catch (reason) {
      deviceError = `Couldn’t switch to that output, so playback stays where it was. ${(reason as { message?: string })?.message ?? ''}`.trim();
    }
  }

  const modes: Option<ReplayGainMode>[] = [
    { value: 'off', label: 'Off' }, { value: 'track', label: 'Per track' }, { value: 'album', label: 'Per album' }, { value: 'auto', label: 'Automatic' },
  ];
  const dB = (value: number) => `${value > 0 ? '+' : ''}${value.toFixed(1)} dB`;
</script>

<div class="pp-settings pp-settings--one">
  <div>
    {#if appPrefs.error}<div class="pp-banner" role="alert" style:margin-block-end="var(--pp-space-4)"><Icon name="triangle-alert" /><span class="pp-banner__text">{appPrefs.error}</span>{#if !p}<button class="pp-btn" onclick={() => appPrefs.load()}>Try again</button>{/if}</div>{/if}
    <section class="pp-set-group" aria-labelledby="p-out">
      <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="p-out">Output</h2><button class="pp-btn pp-btn--quiet" onclick={readDevices}><Icon name="refresh-cw" />Look again</button></div>
      <div class="pp-set-row">
        <Icon name="speaker" />
        <span><label class="pp-set-row__label" for="p-device">Play through</label><br /><span class="pp-set-row__help">“System default” follows whatever the desktop is set to.</span></span>
        <span></span>
        <div class="pp-set-row__opts">
          {#if devices}
            <select class="pp-select" id="p-device" value={devices.some((device) => device.id === chosen) ? chosen ?? '' : ''} onchange={(event) => setDevice(event.currentTarget.value)}>
              {#each devices as device (device.id ?? '')}<option value={device.id ?? ''}>{device.name}</option>{/each}
            </select>
          {:else if !deviceError}<span class="pp-skel" style:inline-size="160px" style:block-size="32px"></span>{/if}
        </div>
      </div>
      {#if deviceError}<p class="pp-field-msg pp-set-group__msg" role="alert"><Icon name="triangle-alert" /><span>{deviceError}</span></p>{/if}
    </section>

    {#if p}
      <section class="pp-set-group" aria-labelledby="p-gain">
        <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="p-gain">Volume matching (ReplayGain)</h2>
          <button class="pp-btn pp-btn--quiet" onclick={() => appPrefs.set({ gainMode: 'off', gainPreampDb: 0, gainFallbackDb: 0, gainPreventClipping: true })}>Restore defaults</button></div>
        <div class="pp-set-row">
          <Icon name="audio-lines" />
          <span><span class="pp-set-row__label">Match loudness</span><br /><span class="pp-set-row__help">Uses the ReplayGain tags in your files. Automatic uses album values while an album plays through and track values otherwise.</span></span><span></span>
          <ChipGroup label="Match loudness" options={modes} value={p.gainMode} onchange={(gainMode) => appPrefs.set({ gainMode })} />
        </div>
        <div class="pp-set-row">
          <span></span>
          <span><label class="pp-set-row__label" for="p-preamp">Preamp</label><br /><span class="pp-set-row__help">Added to every matched track. Raise it if matched music is too quiet.</span></span>
          <span class="pp-cluster"><input class="pp-slider" id="p-preamp" type="range" min="-15" max="15" step="0.5" value={p.gainPreampDb} aria-valuetext={dB(p.gainPreampDb)} disabled={p.gainMode === 'off'}
            style:--pp-fill="{((p.gainPreampDb + 15) / 30) * 100}%" onchange={(event) => appPrefs.set({ gainPreampDb: Number(event.currentTarget.value) })} /><span class="pp-time pp-db">{dB(p.gainPreampDb)}</span></span>
        </div>
        <div class="pp-set-row">
          <span></span>
          <span><label class="pp-set-row__label" for="p-fallback">Tracks without tags</label><br /><span class="pp-set-row__help">Applied instead when a file has no ReplayGain tags, so untagged tracks are not far louder than the rest.</span></span>
          <span class="pp-cluster"><input class="pp-slider" id="p-fallback" type="range" min="-15" max="15" step="0.5" value={p.gainFallbackDb} aria-valuetext={dB(p.gainFallbackDb)} disabled={p.gainMode === 'off'}
            style:--pp-fill="{((p.gainFallbackDb + 15) / 30) * 100}%" onchange={(event) => appPrefs.set({ gainFallbackDb: Number(event.currentTarget.value) })} /><span class="pp-time pp-db">{dB(p.gainFallbackDb)}</span></span>
        </div>
        <div class="pp-set-row pp-set-row--switch">
          <span></span>
          <span><span class="pp-set-row__label" id="p-clip-l">Prevent clipping</span><br /><span class="pp-set-row__help" id="p-clip-h">Holds the gain back when a track’s peak would otherwise distort.</span></span>
          <button type="button" class="pp-switch" role="switch" aria-checked={p.gainPreventClipping} aria-labelledby="p-clip-l" aria-describedby="p-clip-h" onclick={() => appPrefs.set({ gainPreventClipping: !p.gainPreventClipping })}></button>
        </div>
        {#if p.gainMode === 'off'}<p class="pp-set-row__help pp-set-group__msg">Preamp and the untagged value take effect once matching is on.</p>{/if}
      </section>

      <section class="pp-set-group" aria-labelledby="p-trans">
        <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="p-trans">Stream quality</h2></div>
        <p class="pp-set-row__help pp-quality-help">Each server has its own default. “Original” plays exactly what is on the server. Converting saves data on a slow or metered link. A change starts with the next song.</p>
        {#each servers.list as server (server.id)}
          <div class="pp-quality-server">
            <h3 class="pp-quality-server__name" title={server.name}><Icon name="server" /><span>{server.name}</span>{#if server.active}<span class="pp-quality-server__tag">In use</span>{/if}</h3>
            <QualityPanel {server} />
          </div>
        {:else}
          <div class="pp-empty"><Icon name="server" /><p class="pp-empty__title">No server yet</p><a class="pp-btn" href="/settings?section=server">Open server settings</a></div>
        {/each}
      </section>
    {:else if !appPrefs.error}
      <div class="pp-skel" style:block-size="96px" aria-busy="true" aria-label="Loading settings"></div>
    {/if}
  </div>
</div>

<style>
  .pp-quality-help { padding: 0 var(--pp-space-4) var(--pp-space-3); }
  .pp-quality-server { display: grid; gap: var(--pp-space-3); padding: var(--pp-space-3) var(--pp-space-4) var(--pp-space-4); }
  .pp-quality-server + .pp-quality-server { box-shadow: inset 0 1px 0 var(--md-sys-color-outline-variant); }
  .pp-quality-server__name { display: flex; align-items: center; gap: var(--pp-space-2); font-size: var(--pp-text-m); font-weight: 650; min-inline-size: 0; }
  .pp-quality-server__name span:first-of-type { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-inline-size: 0; }
  .pp-quality-server__tag { flex: none; font-size: var(--pp-text-xs); font-weight: 550; color: var(--md-sys-color-on-surface-variant); }
</style>
