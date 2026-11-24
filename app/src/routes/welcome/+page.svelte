<script lang="ts">
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import ChipGroup from '$lib/components/ChipGroup.svelte';
  import type { Option } from '$lib/components/chips';
  import Icon from '$lib/components/Icon.svelte';
  import { count } from '$lib/format';
  import { query } from '$lib/query.svelte';
  import ServerForm from '$lib/signin/ServerForm.svelte';
  import { onboarding, type OnboardingStep } from '$lib/signin/onboarding.svelte';
  import { servers } from '$lib/signin/servers.svelte';
  import { sync } from '$lib/signin/sync.svelte';
  import { theme } from '$lib/theme/theme.svelte';
  import type { ThemeMode } from '$lib/theme/types';
  import WindowControls from '$lib/window/WindowControls.svelte';
  import { shell } from '$lib/window/shell.svelte';

  /*
   * First run (roadmap 1.1): welcome, connect, sync, a quick appearance choice, then Home.
   * Connecting is the only step that cannot be skipped. The step is saved as you go, so a window
   * closed half-way reopens where it was. The window needs its own bar: decorations are off.
   */
  const order: OnboardingStep[] = ['welcome', 'connect', 'sync', 'appearance'];
  const names: Record<OnboardingStep, string> = { welcome: 'Welcome', connect: 'Connect', sync: 'Library', appearance: 'Appearance' };
  const step = $derived(onboarding.step);
  let heading = $state<HTMLHeadingElement>();

  /* Each step's heading takes focus when the step changes, so a keyboard or screen reader user lands on what is new. */
  let first = true;
  $effect(() => {
    void step;
    if (first) { first = false; return; }
    heading?.focus();
  });

  $effect(() => { if (step === 'sync' || step === 'appearance') sync.start(); });
  const counts = query(() => { void sync.status; return api.library.counts(); });
  const status = $derived(sync.status);
  const progress = $derived(status.status === 'running' || status.status === 'complete' ? status.progress : null);

  async function connected() {
    await servers.refresh();
    sync.start();
    await onboarding.go('sync');
  }
  async function finish() {
    await onboarding.finish();
    await goto('/', { replaceState: true });
  }

  const modes: Option<ThemeMode>[] = [
    { value: 'system-light-dark', label: 'Match the desktop', icon: 'monitor' },
    { value: 'light', label: 'Light', icon: 'sun' },
    { value: 'dark', label: 'Dark', icon: 'moon' },
    { value: 'black', label: 'Black', icon: 'moon', solidIcon: true },
  ];
  const followsCover = $derived(theme.settings ? theme.settings.nowPlaying !== 'disabled' : true);
</script>

<svelte:head><title>Set up · Patina Player</title></svelte:head>

<div class="pp-welcome">
  <header class="pp-welcome__bar" data-tauri-drag-region="deep">
    <WindowControls buttons={shell.buttons.left} /><span></span><WindowControls buttons={shell.buttons.right} />
  </header>
  <main class="pp-welcome__body">
    <div class="pp-card pp-onboard">
      <ol class="pp-steps" aria-label="Set-up steps">
        {#each order as name, i (name)}
          <li class={['pp-steps__step', name === step && 'is-current', order.indexOf(step) > i && 'is-done']} aria-current={name === step ? 'step' : undefined}>
            <span class="pp-steps__mark" aria-hidden="true">{#if order.indexOf(step) > i}<Icon name="check" />{:else}{i + 1}{/if}</span>{names[name]}
          </li>
        {/each}
      </ol>

      {#if step === 'welcome'}
        <div>
          <h1 class="pp-card__title" tabindex="-1" bind:this={heading}>Welcome to Patina Player</h1>
          <p class="pp-card__lede">A desktop player for the music on your Navidrome or other Subsonic server. Set-up takes about a minute: connect your server, let the library sync, pick how it looks.</p>
        </div>
        <ul class="pp-onboard__points" role="list">
          <li><Icon name="server" /><span>Your library stays on your server. Patina keeps a local index so browsing and search are instant.</span></li>
          <li><Icon name="check" /><span>Nothing on the server is changed unless you turn that on later, in Settings.</span></li>
          <li><Icon name="palette" /><span>The window takes its colours from the cover that is playing.</span></li>
        </ul>
        <div class="pp-form__actions">
          <!-- svelte-ignore a11y_autofocus -->
          <button class="pp-btn pp-btn--primary" autofocus onclick={() => onboarding.go('connect')}>Connect a server</button>
        </div>
      {:else if step === 'connect'}
        <div>
          <h1 class="pp-card__title" tabindex="-1" bind:this={heading}>Connect to your music server</h1>
          <p class="pp-card__lede">Sign in once and Patina reconnects by itself. Test the connection first if you like; nothing is saved until you connect.</p>
        </div>
        <ServerForm showName onsaved={connected} oncancel={() => onboarding.go('welcome')} cancelLabel="Back" />
      {:else if step === 'sync'}
        <div>
          <h1 class="pp-card__title" tabindex="-1" bind:this={heading}>
            {status.status === 'complete' ? 'Your library is ready' : status.status === 'error' ? 'The sync stopped' : 'Syncing your library'}
          </h1>
          <p class="pp-card__lede">
            {#if status.status === 'complete'}Everything on {servers.active?.name ?? 'your server'} is indexed. Later syncs only fetch what changed.
            {:else if status.status === 'error'}What was fetched so far is kept and you can use it now.
            {:else}Patina is reading {servers.active?.name ?? 'your server'}. You can carry on: the app works while this finishes, and albums appear as they arrive.{/if}
          </p>
        </div>
        <div class="pp-syncbox" role="status" aria-live="polite">
          {#if status.status === 'error'}
            <div class="pp-banner" role="alert"><Icon name="triangle-alert" /><span class="pp-banner__text">{status.error.message}</span><button class="pp-btn" onclick={sync.now}>Try again</button></div>
          {:else}
            {@const seen = progress?.albumsSeen ?? 0}
            {@const fetched = progress?.albumsFetched ?? 0}
            <!-- The server lists albums a page at a time, so the total is not known until the end: the bar
                 shows activity, the numbers show progress. -->
            <div class={['pp-progress', status.status !== 'complete' && 'is-waiting']} role="progressbar" aria-label="Library sync"
              aria-valuetext={status.status === 'complete' ? 'Finished' : `${count(fetched)} albums and ${count(progress?.tracksFetched ?? 0)} tracks fetched so far`}>
              <div class="pp-progress__fill" style:--pp-fill="{status.status === 'complete' ? 100 : 35}%"></div>
            </div>
            <dl class="pp-facts pp-syncbox__facts">
              <dt>Found on the server</dt><dd>{seen ? `${count(seen)} albums${status.status === 'complete' ? '' : ' so far'}` : 'Looking…'}</dd>
              <dt>Fetched this sync</dt><dd>{count(fetched)} albums · {count(progress?.tracksFetched ?? 0)} tracks</dd>
              <dt>In your library now</dt><dd>{counts.data ? `${count(counts.data.albums)} albums · ${count(counts.data.artists)} artists · ${count(counts.data.tracks)} tracks` : '…'}</dd>
            </dl>
          {/if}
        </div>
        <div class="pp-form__actions">
          <button class="pp-btn pp-btn--quiet" onclick={finish}>Skip the rest</button>
          <button class="pp-btn pp-btn--primary" onclick={() => onboarding.go('appearance')}>{status.status === 'complete' ? 'Continue' : 'Continue while it syncs'}</button>
        </div>
      {:else}
        <div>
          <h1 class="pp-card__title" tabindex="-1" bind:this={heading}>How should it look?</h1>
          <p class="pp-card__lede">Both can be changed at any time in Settings, along with everything else about the colours.</p>
        </div>
        {#if theme.settings}
          <div class="pp-form">
            <div class="pp-form__row">
              <span class="pp-label" id="ob-mode">Light or dark</span>
              <ChipGroup label="Light or dark" options={modes} value={theme.settings.mode === 'system-light-black' ? 'system-light-dark' : theme.settings.mode} onchange={(mode) => theme.set({ mode })} />
            </div>
            <div class="pp-form__switch">
              <button type="button" class="pp-switch" role="switch" aria-checked={followsCover} aria-labelledby="ob-cover" aria-describedby="ob-cover-help"
                onclick={() => theme.set({ nowPlaying: followsCover ? 'disabled' : 'material' })}></button>
              <span class="pp-help"><strong class="pp-label" id="ob-cover">Follow the cover</strong><br />
                <span id="ob-cover-help">The window takes its colours from the track that is playing. When nothing is playing, or with this off, it uses verdigris green.</span></span>
            </div>
          </div>
        {/if}
        {#if sync.running}<p class="pp-help" role="status"><Icon name="refresh-cw" class="pp-inline-icon" />Still syncing: {count(progress?.albumsFetched ?? 0)} albums fetched so far. It carries on in the background.</p>{/if}
        <div class="pp-form__actions">
          <button class="pp-btn pp-btn--quiet" onclick={() => onboarding.go('sync')}>Back</button>
          <button class="pp-btn pp-btn--primary" onclick={finish}>Open my library</button>
        </div>
      {/if}
    </div>
  </main>
</div>
