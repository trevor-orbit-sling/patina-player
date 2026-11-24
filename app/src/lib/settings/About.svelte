<script lang="ts">
  import { tick } from 'svelte';
  import { api } from '$lib/api';
  import type { DiagnosticsSnapshot } from '$lib/api';
  import { announcer } from '$lib/announce.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import { debug } from '$lib/debug/debug.svelte';
  import { cacheLine, copyText, megabytes, redact, reportText, serverLine, streamLine, syncLine, versionLine } from '$lib/debug/report';
  import { servers } from '$lib/signin/servers.svelte';
  import { sync } from '$lib/signin/sync.svelte';

  /*
   * Settings > About & diagnostics: what a bug report needs, readable on one page and copyable in
   * one click. The backend's snapshot is the source; where it is silent the page falls back to what
   * the UI already knows (the active server, the sync status, the cache), so an older or failing
   * backend still gives a useful page. Nothing shown or copied is a credential.
   */
  const LINES = 200;
  let snapshot = $state.raw<DiagnosticsSnapshot | null>(null);
  let log = $state.raw<string[] | null>(null);
  let loading = $state(true);
  let failure = $state('');
  let logFailure = $state('');
  let logBox = $state<HTMLPreElement>();

  const words = (reason: unknown) => (reason instanceof Error ? reason.message : (reason as { message?: string })?.message ?? String(reason));

  async function load() {
    loading = true;
    const [snap, tail, cache] = await Promise.allSettled([api.diagnostics.snapshot(), api.diagnostics.logTail(LINES), api.prefs.cacheUsage()]);
    failure = snap.status === 'rejected' ? words(snap.reason) : '';
    logFailure = tail.status === 'rejected' ? words(tail.reason) : '';
    const base = snap.status === 'fulfilled' ? snap.value : {};
    const active = servers.active;
    const status = sync.status;
    snapshot = {
      ...base,
      server: base.server ?? (active ? { name: active.name, ...active.probe } : null),
      // A sync that is running or has just failed is told by the live status: it carries the
      // error's own words, where the backend's record of the last sync keeps only its code.
      sync: status.status === 'running' ? { status: 'running' }
        : status.status === 'error' ? { ...base.sync, status: 'error', error: status.error.message }
        : base.sync ?? {
          status: status.status,
          finishedAt: status.status === 'complete' ? new Date(status.finishedAt * 1000).toISOString() : active?.lastSyncedAt ?? null,
        },
      cache: base.cache ?? (cache.status === 'fulfilled' ? cache.value : null),
    };
    log = tail.status === 'fulfilled' ? tail.value.map(redact) : null;
    loading = false;
    // The newest line is the one that matters: start at the bottom, like a terminal.
    await tick();
    if (logBox) logBox.scrollTop = logBox.scrollHeight;
  }
  sync.start();
  void (servers.loaded ? load() : servers.refresh().then(load));

  let copied = $state<'ok' | 'failed' | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  async function copy() {
    clearTimeout(copyTimer);
    try {
      await copyText(reportText(snapshot, log));
      copied = 'ok';
      announcer.say('Diagnostics copied. Passwords and tokens are left out.');
    } catch {
      copied = 'failed';
    }
    copyTimer = setTimeout(() => (copied = null), 2400);
  }

  let folderError = $state('');
  async function openFolder() {
    folderError = '';
    try { await api.diagnostics.openLogFolder(); } catch (reason) { folderError = `Couldn’t open the log folder. ${words(reason)}`; }
  }

  /* Export: the path is offered, the user may change it, nothing is written until Export is pressed. */
  let exporting = $state<'closed' | 'asking' | 'busy'>('closed');
  let path = $state('');
  let exportError = $state('');
  let exportedTo = $state('');
  let pathField = $state<HTMLInputElement>();
  let exportButton = $state<HTMLButtonElement>();
  async function askPath() {
    exportError = '';
    exportedTo = '';
    if (!path) path = await api.diagnostics.defaultBundlePath().catch(() => '');
    exporting = 'asking';
    await tick();
    pathField?.focus();
    pathField?.setSelectionRange(path.lastIndexOf('/') + 1, path.endsWith('.zip') ? path.length - 4 : path.length);
  }
  async function closeExport() {
    exporting = 'closed';
    await tick();
    exportButton?.focus();
  }
  async function exportBundle() {
    if (exporting === 'busy') return;
    const target = path.trim();
    if (!target) { exportError = 'Enter where to save the bundle, like ~/Downloads/patina-debug.zip.'; pathField?.focus(); return; }
    exporting = 'busy';
    exportError = '';
    try {
      await api.diagnostics.exportBundle(target);
      exportedTo = target;
      path = '';
      announcer.say(`Debug bundle saved to ${target}`);
      await closeExport();
    } catch (reason) {
      exporting = 'asking';
      exportError = `Couldn’t save the bundle there. ${words(reason)} Nothing was written; choose another place and try again.`;
      await tick();
      pathField?.focus();
    }
  }

  let overlayError = $state('');
  async function flipOverlay() {
    overlayError = '';
    try { await debug.setEnabled(!debug.enabled); } catch { overlayError = 'That change wasn’t saved, so it has been put back.'; }
  }
  debug.start();
  const s = $derived(snapshot ?? {});
  /** The backend may report resident size too; the column only shows when it does. */
  const resident = $derived(s.memory?.processes?.some((process) => process.rssBytes != null) ?? false);
</script>

<div class="pp-settings pp-settings--one pp-settings--wide">
  <div>
    {#if failure}
      <div class="pp-banner pp-banner--stack" role="alert" style:margin-block-end="var(--pp-space-4)">
        <Icon name="triangle-alert" />
        <div class="pp-banner__text">
          <span>The diagnostics couldn’t be read. What the window already knows is shown below; the versions, memory and audio rows are missing until it works.</span>
          <span class="pp-mono">{failure}</span>
        </div>
        <button class="pp-btn" onclick={load}>Try again</button>
      </div>
    {/if}

    <section class="pp-set-group" aria-labelledby="ab-report">
      <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="ab-report">Report a problem</h2></div>
      <div class="pp-set-row">
        <span></span>
        <span><span class="pp-set-row__label">Diagnostics</span><br /><span class="pp-set-row__help">Everything on this page as text, with the last {LINES} log lines. Passwords, tokens and the server address are left out.</span></span>
        <button class="pp-btn pp-btn--primary" onclick={copy}><Icon name={copied === 'ok' ? 'check' : 'copy'} />{copied === 'ok' ? 'Copied' : 'Copy diagnostics'}</button>
      </div>
      {#if copied === 'failed'}<p class="pp-field-msg pp-set-group__msg" role="alert"><Icon name="triangle-alert" /><span>The clipboard refused the text. Export a debug bundle instead.</span></p>{/if}
      <div class="pp-set-row">
        <span></span>
        <span><span class="pp-set-row__label">Debug bundle</span><br /><span class="pp-set-row__help">A zip of the log files and these diagnostics, redacted the same way, to attach to a bug report.</span></span>
        <button class="pp-btn" bind:this={exportButton} aria-expanded={exporting !== 'closed'} aria-controls="ab-export" onclick={() => (exporting === 'closed' ? askPath() : closeExport())}><Icon name="download" />Export a debug bundle…</button>
      </div>
      {#if exporting !== 'closed'}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -- Esc closes the form from any of its controls -->
        <form class="pp-form pp-set-group__msg" id="ab-export" novalidate onsubmit={(event) => { event.preventDefault(); void exportBundle(); }}
          onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); void closeExport(); } }}>
          <div class="pp-form__row">
            <label class="pp-label" for="ab-path">Save as</label>
            <div class={['pp-field', exportError && 'is-invalid']}>
              <input id="ab-path" type="text" class="pp-mono" bind:this={pathField} bind:value={path} spellcheck="false" autocomplete="off" autocapitalize="off"
                aria-invalid={exportError ? 'true' : undefined} aria-describedby="ab-path-msg" oninput={() => (exportError = '')} />
            </div>
            <p class="pp-field-msg" id="ab-path-msg" aria-live="polite">{#if exportError}<Icon name="triangle-alert" /><span>{exportError}</span>{/if}</p>
          </div>
          <div class="pp-form__actions">
            <button type="button" class="pp-btn pp-btn--quiet" onclick={closeExport}>Cancel</button>
            <button type="submit" class={['pp-btn', 'pp-btn--primary', exporting === 'busy' && 'is-busy']} aria-disabled={exporting === 'busy' ? 'true' : undefined}>Export</button>
          </div>
        </form>
      {:else if exportedTo}
        <p class="pp-set-row__help pp-set-group__msg" role="status"><Icon name="check" class="pp-inline-icon" />Saved to <span class="pp-mono">{exportedTo}</span></p>
      {/if}
    </section>

    {#if loading && !snapshot}
      <div class="pp-skel" style:block-size="220px" aria-busy="true" aria-label="Loading diagnostics"></div>
    {:else}
      <section class="pp-set-group" aria-labelledby="ab-about">
        <div class="pp-set-group__head">
          <h2 class="pp-set-group__title" id="ab-about">About</h2>
          <button class={['pp-btn', 'pp-btn--quiet', loading && 'is-busy']} aria-disabled={loading ? 'true' : undefined} onclick={() => !loading && load()}><Icon name="refresh-cw" />Refresh</button>
        </div>
        <div class="pp-set-group__body">
          <dl class="pp-facts pp-facts--report">
            <dt>Patina Player</dt><dd>{versionLine(s)}</dd>
            <dt>WebKitGTK</dt><dd>{s.runtime?.webkitGtk ?? 'Not reported'}</dd>
            <dt>GTK</dt><dd>{s.runtime?.gtk ?? 'Not reported'}</dd>
            <dt>Server</dt><dd>{serverLine(s.server)}{#if s.server?.name}{' '}<span class="pp-facts__aside">· {s.server.name}</span>{/if}</dd>
            {#if s.server}
              <dt>Subsonic API</dt><dd>{s.server.apiVersion ?? 'Not reported'}{s.server.openSubsonic ? ' · OpenSubsonic' : ''}</dd>
              <dt>Extensions</dt>
              <dd>{#if s.server.extensions?.length}<span class="pp-tags">{#each s.server.extensions as extension (extension.name)}<span class="pp-tag">{extension.name}</span>{/each}</span>{:else}None reported{/if}</dd>
            {/if}
            <dt>Last sync</dt>
            <dd>{syncLine(s.sync)}{#if s.sync?.error}<span class="pp-report-error" role="alert"><Icon name="triangle-alert" /><span class="pp-mono">{s.sync.error}</span></span>{/if}</dd>
            <dt>Cache</dt><dd>{cacheLine(s.cache)}</dd>
            <dt>Audio output</dt><dd>{s.audio?.output ?? 'Not reported'}</dd>
            <dt>Stream</dt><dd>{streamLine(s.audio)}</dd>
          </dl>
        </div>
      </section>

      <section class="pp-set-group" aria-labelledby="ab-memory">
        <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="ab-memory">Memory</h2></div>
        <div class="pp-set-group__body">
          {#if s.memory?.processes?.length}
            <table class="pp-report-table">
              <caption class="visually-hidden">Memory used by Patina Player and its web processes</caption>
              <thead><tr><th scope="col">Process</th><th scope="col" class="is-num">In use (PSS)</th>{#if resident}<th scope="col" class="is-num">Resident (RSS)</th>{/if}</tr></thead>
              <tbody>
                {#each s.memory.processes as process (process.pid)}
                  <tr><th scope="row">{process.name} <span class="pp-facts__aside">{process.pid}</span></th><td class="is-num">{megabytes(process.pssBytes)}</td>{#if resident}<td class="is-num">{megabytes(process.rssBytes)}</td>{/if}</tr>
                {/each}
              </tbody>
              <tfoot><tr><th scope="row">Total</th><td class="is-num">{megabytes(s.memory.totalPssBytes ?? s.memory.processes.reduce((sum, p) => sum + p.pssBytes, 0))}</td>{#if resident}<td></td>{/if}</tr></tfoot>
            </table>
            <p class="pp-help" style:margin-block-start="var(--pp-space-2)">PSS counts shared memory once across processes, so the total is what Patina really costs.{resident ? ' RSS counts it in every process.' : ''}</p>
          {:else}
            <p class="pp-help">Not reported.</p>
          {/if}
        </div>
      </section>

      <section class="pp-set-group" aria-labelledby="ab-log">
        <div class="pp-set-group__head">
          <h2 class="pp-set-group__title" id="ab-log">Log</h2>
          <button class="pp-btn pp-btn--quiet" onclick={openFolder}><Icon name="folder-plus" />Open log folder</button>
        </div>
        <div class="pp-set-group__body">
          {#if folderError}<p class="pp-field-msg" role="alert" style:margin-block-end="var(--pp-space-2)"><Icon name="triangle-alert" /><span>{folderError}</span></p>{/if}
          {#if logFailure}
            <p class="pp-help">The log can’t be read from here. <span class="pp-mono">{logFailure}</span></p>
          {:else if !log?.length}
            <p class="pp-help">No log lines yet. They appear here as the app works; Refresh reads them again.</p>
          {:else}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -- a scrolling region must be reachable by keyboard -->
            <pre class="pp-log" bind:this={logBox} tabindex="0" role="region" aria-label="Last {log.length} log lines">{log.join('\n')}</pre>
            <p class="pp-help" style:margin-block-start="var(--pp-space-2)">The last {log.length} lines{s.logDir ? ` of the files in ${s.logDir}` : ''}.</p>
          {/if}
        </div>
      </section>
    {/if}

    <section class="pp-set-group" aria-labelledby="ab-dev">
      <div class="pp-set-group__head"><h2 class="pp-set-group__title" id="ab-dev">Developer</h2></div>
      <div class="pp-set-row pp-set-row--switch">
        <span></span>
        <span><span class="pp-set-row__label" id="ab-overlay-l">Developer overlay</span><br />
          <span class="pp-set-row__help" id="ab-overlay-h">Frame rate, how long each backend call takes, player events and memory, in a corner of the window. Ctrl+Shift+D shows and hides it.{debug.devBuild ? ' Always available in this development build.' : ''}</span></span>
        <button type="button" class="pp-switch" role="switch" aria-checked={debug.allowed} aria-disabled={debug.devBuild ? 'true' : undefined} aria-labelledby="ab-overlay-l" aria-describedby="ab-overlay-h"
          onclick={() => !debug.devBuild && flipOverlay()}></button>
      </div>
      {#if overlayError}<p class="pp-field-msg pp-set-group__msg" role="alert"><Icon name="triangle-alert" /><span>{overlayError}</span></p>{/if}
      {#if debug.allowed}
        <div class="pp-set-row">
          <span></span>
          <span class="pp-set-row__help">{debug.open ? 'The overlay is showing.' : 'The overlay is hidden.'}</span>
          <button class="pp-btn" aria-pressed={debug.open} onclick={() => debug.toggle()}>{debug.open ? 'Hide overlay' : 'Show overlay'}</button>
        </div>
      {/if}
    </section>
  </div>
</div>
