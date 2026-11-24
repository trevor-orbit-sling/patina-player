<script lang="ts">
  import { page } from '$app/state';
  import { api, isTauriBackend } from '$lib/api';
  import { sync } from '$lib/signin/sync.svelte';
  import { count } from '$lib/format';
  import { playlistHref } from '$lib/nav';
  import { query } from '$lib/query.svelte';
  import { servers } from '$lib/signin/servers.svelte';
  import WindowControls from '$lib/window/WindowControls.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import Icon from './Icon.svelte';

  const counts = query(() => api.library.counts());
  /* A handful here; the Playlists page has them all. */
  const playlists = query(() => api.library.playlists({ limit: 5 }));
  const here = $derived(page.url.pathname.replace(/\/$/, '') || '/');
  /* Detail pages light up the list they belong to. */
  const path = $derived(({ '/album': '/albums', '/artist': '/artists', '/playlist': '/playlists' } as Record<string, string>)[here] ?? here);
  const playlistId = $derived(here === '/playlist' ? page.url.searchParams.get('id') : null);

  const library = $derived([
    { href: '/albums', label: 'Albums', icon: 'disc-3', count: counts.data?.albums },
    { href: '/artists', label: 'Artists', icon: 'mic-vocal', count: counts.data?.artists },
    { href: '/album-artists', label: 'Album artists', icon: 'users', count: counts.data?.albumArtists },
    { href: '/genres', label: 'Genres', icon: 'tags', count: counts.data?.genres },
    { href: '/tracks', label: 'Tracks', icon: 'music', count: counts.data?.tracks },
    { href: '/playlists', label: 'Playlists', icon: 'list-music', count: counts.data?.playlists },
  ]);
</script>

{#snippet item(href: string, label: string, icon: string, n?: number)}
  <li>
    <a class="pp-nav-item" {href} draggable="false" aria-current={path === href && !playlistId ? 'page' : undefined} title={label}>
      <Icon name={icon} /><span class="pp-nav-item__label">{label}</span>
      {#if n !== undefined}<span class="pp-nav-item__count">{count(n)}</span>{/if}
    </a>
  </li>
{/snippet}

<nav class="pp-sidebar" aria-label="Library">
  <div class="pp-sidebar__head" data-tauri-drag-region="deep">
    <WindowControls buttons={shell.buttons.left} />
    <p class="server" title={servers.active ? `${servers.active.username} at ${servers.active.url}` : undefined}>
      <span class={['pp-status-dot', !servers.active && 'pp-status-dot--off']} aria-hidden="true"></span><span class="pp-server__name">{servers.active?.name ?? 'No server'}</span>
    </p>
  </div>
  <div class="pp-sidebar__scroll">
    <ul role="list">{@render item('/', 'Home', 'house')}</ul>
    <h2 class="pp-nav-label">Library</h2>
    <ul role="list">{#each library as entry (entry.href)}{@render item(entry.href, entry.label, entry.icon, entry.count)}{/each}</ul>
    {#if playlists.data?.items.length}
      <h2 class="pp-nav-label">Playlists</h2>
      <ul role="list">
        {#each playlists.data.items as playlist (playlist.id)}
          <li>
            <a class="pp-nav-item" href={playlistHref(playlist.id)} draggable="false" title={playlist.name} aria-current={playlistId === playlist.id ? 'page' : undefined}>
              <Icon name="list-music" /><span class="pp-nav-item__label">{playlist.name}</span><span class="pp-nav-item__count">{count(playlist.trackCount)}</span>
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
  <div class="pp-sidebar__foot">
    <ul role="list">{@render item('/settings', 'Settings', 'settings')}</ul>
    <p class="pp-sync" role="status">
      {#if !isTauriBackend}
        <Icon name="info" /><span>Sample data. Nothing is streamed.</span>
      {:else if sync.status.status === 'running'}
        <Icon name="refresh-cw" /><span>Syncing: {count(sync.status.progress.albumsFetched)} albums so far</span>
      {:else if sync.status.status === 'error'}
        <Icon name="triangle-alert" /><span>The last sync stopped. <a class="pp-link" href="/settings?section=server">See why</a></span>
      {:else if servers.active?.lastSyncedAt}
        <Icon name="check" /><span>Synced {new Intl.DateTimeFormat('en-AU', { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(servers.active.lastSyncedAt))}</span>
      {:else}
        <Icon name="info" /><span>Not synced yet</span>
      {/if}
    </p>
  </div>
</nav>

<style>
  /* The server switcher becomes a button with a menu when servers exist (roadmap 1.1). Until then it is a label. */
  .server { display: flex; align-items: center; gap: var(--pp-space-2); min-inline-size: 0; flex: 1; block-size: var(--pp-control); padding-inline: var(--pp-space-2); font-weight: 650; pointer-events: none; }
  .pp-sidebar__head { gap: var(--pp-space-1); }
</style>
