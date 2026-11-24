<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import Icon from '$lib/components/Icon.svelte';
  import ServerSettings from '$lib/signin/ServerSettings.svelte';
  import About from '$lib/settings/About.svelte';
  import Appearance from '$lib/settings/Appearance.svelte';
  import General from '$lib/settings/General.svelte';
  import Playback from '$lib/settings/Playback.svelte';

  /* General, Server, Playback, Appearance and About (about and diagnostics; the short label keeps seven tabs on one line) are built. The other sections belong to other roadmap items and say so. */
  const tabs = [
    { id: 'general', label: 'General', arrives: '' },
    { id: 'server', label: 'Server', arrives: '' },
    { id: 'playback', label: 'Playback', arrives: '' },
    { id: 'appearance', label: 'Appearance', arrives: '' },
    { id: 'now-playing', label: 'Now Playing', arrives: 'Layout options for the Now Playing view arrive with its editor (roadmap 2.3).' },
    { id: 'shortcuts', label: 'Shortcuts', arrives: 'The shortcut list arrives with desktop integration (roadmap 1.8).' },
    { id: 'about', label: 'About', arrives: '' },
  ] as const;
  type TabId = (typeof tabs)[number]['id'];
  /* The open section is in the address (?section=server), so Jump and links can open one and Back returns to the last. */
  const asked = $derived(page.url.searchParams.get('section'));
  const active = $derived<TabId>(tabs.some((tab) => tab.id === asked) ? (asked as TabId) : 'appearance');
  const current = $derived(tabs.find((tab) => tab.id === active)!);
  const show = (id: TabId) => goto(`/settings?section=${id}`, { replaceState: true, keepFocus: true, noScroll: true });

  function onkeydown(event: KeyboardEvent) {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    const at = tabs.findIndex((tab) => tab.id === active);
    const to = step ? (at + step + tabs.length) % tabs.length : event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length - 1 : -1;
    if (to < 0) return;
    event.preventDefault();
    void show(tabs[to].id).then(() => document.getElementById(`tab-${tabs[to].id}`)?.focus());
  }
</script>

<svelte:head><title>Settings · Patina Player</title></svelte:head>

<main class="pp-main" tabindex="-1">
  <div class="pp-page-head"><h1 class="pp-page-head__title">Settings</h1></div>
  <div class="pp-tabs" role="tablist" aria-label="Settings sections">
    {#each tabs as tab (tab.id)}
      <button class="pp-tab" role="tab" id="tab-{tab.id}" aria-selected={tab.id === active} aria-controls="settings-panel" tabindex={tab.id === active ? 0 : -1}
        onclick={() => show(tab.id)} {onkeydown}>{tab.label}</button>
    {/each}
  </div>
  <div role="tabpanel" id="settings-panel" aria-labelledby="tab-{active}">
    {#if active === 'appearance'}
      <Appearance />
    {:else if active === 'server'}
      <ServerSettings />
    {:else if active === 'general'}
      <General />
    {:else if active === 'playback'}
      <Playback />
    {:else if active === 'about'}
      <About />
    {:else}
      <div class="pp-empty"><Icon name="settings" /><p class="pp-empty__title">{current.label} settings are not built yet</p><p>{current.arrives}</p></div>
    {/if}
  </div>
</main>
