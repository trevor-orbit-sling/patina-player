<script lang="ts">
  import { api } from '$lib/api';
  import type { ConnectionResult, ServerAccount } from '$lib/api';
  import { serverName } from './words';
  import { announcer } from '$lib/announce.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import ServerForm from './ServerForm.svelte';
  import { servers } from './servers.svelte';

  /* Settings > Server (roadmap 1.1): the saved servers with what each one told us about itself,
     an inline connection test, and the same form as the welcome card to add or edit one. */
  let editing = $state<string | null>(null); // a server id, or 'new'
  let removing = $state<string | null>(null);
  let testing = $state<string | null>(null);
  let tested = $state.raw<Record<string, ConnectionResult>>({});

  $effect(() => { if (!servers.loaded) void servers.refresh(); });

  async function test(server: ServerAccount) {
    testing = server.id;
    const result = await api.server.test({ id: server.id, name: server.name, url: server.url, username: server.username, password: '', allowPlainHttp: server.allowPlainHttp, trustedFingerprint: null })
      .catch((): ConnectionResult => ({ ok: false, error: { kind: 'server', field: null, detail: null, fingerprint: null } }));
    tested = { ...tested, [server.id]: result };
    testing = null;
    announcer.say(result.ok ? `${server.name} is reachable` : `${server.name} could not be reached`);
  }
  async function remove(server: ServerAccount) {
    await api.server.remove(server.id);
    removing = null;
    await servers.refresh();
    announcer.say(`${server.name} removed`);
  }
  async function saved(server: ServerAccount) {
    editing = null;
    await servers.refresh();
    announcer.say(`${server.name} saved`);
  }
  const synced = (iso: string | null) => (iso ? new Intl.DateTimeFormat('en-AU', { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(iso)) : 'Not synced yet');
</script>

<div class="pp-settings pp-settings--one">
  <div>
    <section class="pp-set-group" aria-labelledby="servers-title">
      <div class="pp-set-group__head">
        <h2 class="pp-set-group__title" id="servers-title">Servers</h2>
        {#if editing !== 'new'}<button class="pp-btn pp-btn--quiet" onclick={() => (editing = 'new')}><Icon name="plus" />Add server</button>{/if}
      </div>
      {#if servers.error}
        <div class="pp-set-group__body"><div class="pp-banner" role="alert"><Icon name="triangle-alert" /><span class="pp-banner__text">Can’t read the saved servers. {servers.error}</span><button class="pp-btn" onclick={() => servers.refresh()}>Try again</button></div></div>
      {:else if !servers.loaded}
        <div class="pp-set-group__body" aria-busy="true" aria-label="Loading servers"><div class="pp-skel" style:block-size="48px"></div></div>
      {:else if servers.list.length === 0 && editing !== 'new'}
        <div class="pp-empty"><Icon name="server" /><p class="pp-empty__title">No server yet</p><p>Add your Navidrome or other Subsonic server to see your library here.</p>
          <button class="pp-btn pp-btn--primary" onclick={() => (editing = 'new')}>Add server</button></div>
      {/if}
      {#each servers.list as server (server.id)}
        {@const result = tested[server.id]}
        <div class="pp-server-row">
          <Icon name="server" />
          <div style:min-inline-size="0">
            <p class="pp-server-row__name" title={server.name}>{server.name}{#if server.active}<span class="pp-tag" style:margin-inline-start="var(--pp-space-2)">In use</span>{/if}</p>
            <p class="pp-set-row__help pp-server-row__name" title="{server.username} at {server.url}">{server.username} at {server.url}</p>
          </div>
          <div class="pp-server-row__tools">
            {#if removing === server.id}
              <span class="pp-help">Remove {server.name}? Its downloaded library goes too.</span>
              <button class="pp-btn pp-btn--danger" onclick={() => remove(server)}>Remove</button>
              <button class="pp-btn pp-btn--quiet" onclick={() => (removing = null)}>Keep</button>
            {:else}
              <button class={['pp-btn', testing === server.id && 'is-busy']} aria-disabled={testing ? 'true' : undefined} onclick={() => !testing && test(server)}>Test connection</button>
              <button class="pp-btn pp-btn--quiet" onclick={() => (editing = editing === server.id ? null : server.id)} aria-expanded={editing === server.id}>Edit</button>
              <button class="pp-btn pp-btn--quiet" onclick={() => (removing = server.id)}>Remove…</button>
            {/if}
          </div>
          <dl class="pp-facts">
            <dt>Server</dt><dd>{serverName(server.probe)}</dd>
            <dt>Subsonic API</dt><dd>{server.probe.apiVersion}{server.probe.openSubsonic ? ' · OpenSubsonic' : ''}</dd>
            <dt>Extensions</dt>
            <dd>{#if server.probe.extensions.length}<span class="pp-tags">{#each server.probe.extensions as extension (extension.name)}<span class="pp-tag">{extension.name}</span>{/each}</span>{:else}None reported{/if}</dd>
            <dt>Last synced</dt><dd>{synced(server.lastSyncedAt)}</dd>
            {#if result}
              <dt>Test</dt>
              <dd role="status">{result.ok ? `Reachable just now. ${serverName(result.probe)}` : 'Can’t reach this server right now. Your library is still here; streaming needs the server.'}</dd>
            {/if}
          </dl>
          {#if editing === server.id}
            <div style:grid-column="2 / -1" style:margin-block-start="var(--pp-space-3)">
              <ServerForm {server} showName saveLabel="Save changes" onsaved={saved} oncancel={() => (editing = null)} />
            </div>
          {/if}
        </div>
      {/each}
      {#if editing === 'new'}
        <div class="pp-set-group__body"><ServerForm showName saveLabel="Save and connect" onsaved={saved} oncancel={() => (editing = null)} /></div>
      {/if}
    </section>
  </div>
</div>
