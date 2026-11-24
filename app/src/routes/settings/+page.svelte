<script lang="ts">
  import Icon from '$lib/components/Icon.svelte';
  import Appearance from '$lib/settings/Appearance.svelte';

  /* Only Appearance is built. The other sections belong to other roadmap items and say so. */
  const tabs = [
    { id: 'general', label: 'General', arrives: 'Start-up and language options arrive with desktop integration (roadmap 1.8).' },
    { id: 'server', label: 'Server', arrives: 'Adding and testing a server arrives with server connection (roadmap 1.1).' },
    { id: 'playback', label: 'Playback', arrives: 'Output, gapless and ReplayGain options arrive with the playback engine (roadmap 1.5).' },
    { id: 'appearance', label: 'Appearance', arrives: '' },
    { id: 'now-playing', label: 'Now Playing', arrives: 'Layout options for the Now Playing view arrive with that view (roadmap 1.6).' },
    { id: 'shortcuts', label: 'Shortcuts', arrives: 'The shortcut list arrives with desktop integration (roadmap 1.8).' },
  ] as const;
  let active = $state<(typeof tabs)[number]['id']>('appearance');
  const current = $derived(tabs.find((tab) => tab.id === active)!);

  function onkeydown(event: KeyboardEvent) {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    const at = tabs.findIndex((tab) => tab.id === active);
    const to = step ? (at + step + tabs.length) % tabs.length : event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length - 1 : -1;
    if (to < 0) return;
    event.preventDefault();
    active = tabs[to].id;
    document.getElementById(`tab-${active}`)?.focus();
  }
</script>

<svelte:head><title>Settings · Patina Player</title></svelte:head>

<main class="pp-main" tabindex="-1">
  <div class="pp-page-head"><h1 class="pp-page-head__title">Settings</h1></div>
  <div class="pp-tabs" role="tablist" aria-label="Settings sections">
    {#each tabs as tab (tab.id)}
      <button class="pp-tab" role="tab" id="tab-{tab.id}" aria-selected={tab.id === active} aria-controls="settings-panel" tabindex={tab.id === active ? 0 : -1}
        onclick={() => (active = tab.id)} {onkeydown}>{tab.label}</button>
    {/each}
  </div>
  <div role="tabpanel" id="settings-panel" aria-labelledby="tab-{active}">
    {#if active === 'appearance'}
      <Appearance />
    {:else}
      <div class="pp-empty"><Icon name="settings" /><p class="pp-empty__title">{current.label} settings are not built yet</p><p>{current.arrives}</p></div>
    {/if}
  </div>
</main>
