<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { api } from '$lib/api';
  import type { ConnectionError, ServerAccount, ServerDraft, ServerProbe } from '$lib/api';
  import Icon from '$lib/components/Icon.svelte';
  import { serverName } from './words';

  /*
   * Sign in to a server (roadmap 1.1). Used by the first-run welcome card and by Settings > Server.
   * The connection is tested inline before anything is saved. Each failure is one of the backend's
   * classified errors: it is put into words here, tied to the field at fault (aria-describedby,
   * aria-invalid) and focus moves to that field. The password leaves this form only inside the
   * request to the backend.
   */
  let { server, showName = false, saveLabel = 'Save and connect', onsaved, oncancel, cancelLabel = 'Cancel' }: {
    /** Editing a saved server. Its password stays in the keyring unless a new one is typed. */
    server?: ServerAccount;
    showName?: boolean;
    saveLabel?: string;
    onsaved: (server: ServerAccount) => void;
    oncancel?: () => void;
    cancelLabel?: string;
  } = $props();

  const uid = $props.id();
  /* The form edits a copy: the fields start from the saved server and are the user's from then on. */
  const saved = untrack(() => server);
  let name = $state(saved?.name ?? '');
  let url = $state(saved?.url ?? '');
  let username = $state(saved?.username ?? '');
  let password = $state('');
  let reveal = $state(false);
  let allowPlainHttp = $state(saved?.allowPlainHttp ?? false);
  let trustedFingerprint = $state<string | null>(null);

  let busy = $state<'test' | 'save' | null>(null);
  let probe = $state.raw<ServerProbe | null>(null);
  let failure = $state.raw<ConnectionError | null>(null);
  /** Problems found before asking the server: a field left empty. */
  let missing = $state<Partial<Record<'url' | 'username' | 'password', string>>>({});
  const isHttp = $derived(/^\s*http:\/\//i.test(url));
  /** What the server is called when no name is given: its host, as the backend derives it. */
  const hostName = $derived.by(() => {
    const typed = url.trim();
    if (!typed) return '';
    try { return new URL(typed.includes('://') ? typed : `https://${typed}`).host; } catch { return ''; }
  });

  const WORDS: Record<ConnectionError['kind'], string> = {
    unreachable: 'Can’t reach a server at this address. Check the address and that the server is running, then test again.',
    auth: 'The server rejected this username or password. Check both and try again.',
    certificate: 'This server’s certificate isn’t trusted by this computer. If it is your own server with a self-signed certificate, compare the fingerprint below with the one on the server, then trust it.',
    tls: 'Couldn’t make a secure connection to this server. Its TLS settings may be too old. Nothing was sent.',
    'plain-http': 'This address uses plain HTTP, which sends your password unencrypted. Use https://, or turn on “Allow plain HTTP” if the server is on your own network.',
    protocol: 'This doesn’t look like a Subsonic server. Check the address: it usually ends at the host name or port, like https://music.example.net.',
    server: 'The server answered with an error. Try again in a moment.',
    keyring: 'Couldn’t save the password in your keyring. Unlock the keyring and try again. Nothing was saved.',
    'api-key-required': 'This server wants an API key instead of a password. Paste a key issued by the server into the password field.',
  };
  /* A certificate problem is explained once, in the panel that also holds the fingerprint; the field only points at it. */
  const fieldMessage = (field: 'url' | 'username' | 'password') => missing[field]
    ?? (failure?.field !== field ? '' : failure.kind === 'certificate' ? 'This server’s certificate needs your approval. See below.' : WORDS[failure.kind]);
  /** A failure that belongs to no field is shown above the buttons instead. */
  const general = $derived(failure && (!failure.field || failure.kind === 'certificate') ? failure : null);

  const draft = (): ServerDraft => ({ id: server?.id, name, url, username, password, allowPlainHttp, trustedFingerprint });
  function edited() {
    probe = null;
    failure = null;
  }
  async function focusField(field: string) {
    await tick();
    document.getElementById(`${uid}-${field}`)?.focus();
  }
  function validate(): boolean {
    missing = {
      ...(url.trim() ? {} : { url: 'Enter the server address, like https://music.example.net.' }),
      ...(username.trim() ? {} : { username: 'Enter the username you use on this server.' }),
      ...(password || server ? {} : { password: 'Enter your password.' }),
    };
    const first = (['url', 'username', 'password'] as const).find((field) => missing[field]);
    if (first) void focusField(first);
    return !first;
  }
  async function submit(kind: 'test' | 'save') {
    if (busy || !validate()) return;
    busy = kind;
    probe = null;
    failure = null;
    try {
      const result = kind === 'test' ? await api.server.test(draft()) : await api.server.save(draft());
      if (!result.ok) {
        failure = result.error;
        if (result.error.field) void focusField(result.error.field);
      } else if ('server' in result) {
        password = '';
        onsaved(result.server);
      } else {
        probe = result.probe;
      }
    } catch (reason) {
      failure = { kind: 'server', field: null, detail: reason instanceof Error ? reason.message : String(reason), fingerprint: null };
    } finally {
      busy = null;
    }
  }
  function trust() {
    trustedFingerprint = failure?.fingerprint ?? null;
    void submit('test');
  }
  const groups = (hex: string) => hex.match(/.{1,4}/g)?.join(' ') ?? hex;
</script>

<form class="pp-form" novalidate onsubmit={(event) => { event.preventDefault(); void submit('save'); }}>
  <div class="pp-form__row">
    <label class="pp-label" for="{uid}-url">Server address</label>
    <div class={['pp-field', fieldMessage('url') && 'is-invalid']}>
      <!-- svelte-ignore a11y_autofocus -->
      <input id="{uid}-url" type="url" bind:value={url} placeholder="https://music.example.net" autocomplete="url" autocapitalize="off" spellcheck="false" required
        autofocus={!server} aria-invalid={fieldMessage('url') ? 'true' : undefined} aria-describedby="{uid}-url-msg" oninput={() => { edited(); missing.url = undefined; trustedFingerprint = null; }} />
    </div>
    <p class="pp-field-msg" id="{uid}-url-msg" aria-live="polite">{#if fieldMessage('url')}<Icon name="triangle-alert" /><span>{fieldMessage('url')}</span>{/if}</p>
  </div>
  {#if isHttp}
    <div class="pp-form__switch">
      <button type="button" class="pp-switch" role="switch" id="{uid}-http" aria-checked={allowPlainHttp} aria-labelledby="{uid}-http-label" aria-describedby="{uid}-http-help"
        onclick={() => { allowPlainHttp = !allowPlainHttp; edited(); }}></button>
      <span class="pp-help"><strong class="pp-label" id="{uid}-http-label">Allow plain HTTP</strong><br /><span id="{uid}-http-help">Your password would cross the network unencrypted. Only turn this on for a server on your own network.</span></span>
    </div>
  {/if}
  <div class="pp-form__pair">
    <div class="pp-form__row">
      <label class="pp-label" for="{uid}-username">Username</label>
      <div class={['pp-field', fieldMessage('username') && 'is-invalid']}>
        <input id="{uid}-username" type="text" bind:value={username} autocomplete="username" autocapitalize="off" spellcheck="false" required
          aria-invalid={fieldMessage('username') ? 'true' : undefined} aria-describedby="{uid}-username-msg" oninput={() => { edited(); missing.username = undefined; }} />
      </div>
      <p class="pp-field-msg" id="{uid}-username-msg" aria-live="polite">{#if fieldMessage('username')}<Icon name="triangle-alert" /><span>{fieldMessage('username')}</span>{/if}</p>
    </div>
    <div class="pp-form__row">
      <label class="pp-label" for="{uid}-password">Password</label>
      <div class={['pp-field', fieldMessage('password') && 'is-invalid']}>
        <input id="{uid}-password" type={reveal ? 'text' : 'password'} bind:value={password} autocomplete="current-password" spellcheck="false" required={!server}
          placeholder={server ? 'Unchanged' : ''} aria-invalid={fieldMessage('password') ? 'true' : undefined} aria-describedby="{uid}-password-msg" oninput={() => { edited(); missing.password = undefined; }} />
        <button type="button" class="pp-field__action" aria-label="Show password" aria-pressed={reveal} onclick={() => (reveal = !reveal)}>{reveal ? 'Hide' : 'Show'}</button>
      </div>
      <p class="pp-field-msg" id="{uid}-password-msg" aria-live="polite">{#if fieldMessage('password')}<Icon name="triangle-alert" /><span>{fieldMessage('password')}</span>{/if}</p>
    </div>
  </div>
  <p class="pp-help">The password is kept in your desktop keyring, never in a settings file.</p>
  {#if showName}
    <div class="pp-form__row">
      <label class="pp-label" for="{uid}-name">Name <span class="pp-label__aside">optional</span></label>
      <div class="pp-field"><input id="{uid}-name" type="text" bind:value={name} maxlength="80" placeholder={hostName || 'music.example.net'} autocomplete="off" spellcheck="false" aria-describedby="{uid}-name-help" /></div>
      <p class="pp-help" id="{uid}-name-help">Shown at the top of the sidebar. Leave it empty to use {hostName || 'the server’s host name'}. You can rename it there later.</p>
    </div>
  {/if}

  {#if general}
    <div class="pp-banner pp-banner--stack" role="alert">
      <Icon name="triangle-alert" />
      <div class="pp-banner__text">
        <span>{WORDS[general.kind]}</span>
        {#if general.detail}<span>The server said: “{general.detail}”</span>{/if}
        {#if general.kind === 'certificate' && general.fingerprint}
          <span>SHA-256 fingerprint</span>
          <code class="pp-mono">{groups(general.fingerprint)}</code>
          <span><button type="button" class="pp-btn" onclick={trust}>Trust this certificate and test again</button></span>
        {/if}
      </div>
    </div>
  {/if}
  {#if probe}
    <div class="pp-probe" role="status">
      <p class="pp-probe__head"><Icon name="check" />Connected. Nothing is saved yet.</p>
      <dl class="pp-facts">
        <dt>Server</dt><dd>{serverName(probe)}</dd>
        <dt>Subsonic API</dt><dd>{probe.apiVersion}{probe.openSubsonic ? ' · OpenSubsonic' : ''}</dd>
        <dt>Sign-in</dt><dd>{probe.authMode === 'api-key' ? 'API key' : 'Salted token (the password itself is never sent)'}</dd>
        <dt>Extensions</dt>
        <dd>{#if probe.extensions.length}<span class="pp-tags">{#each probe.extensions as extension (extension.name)}<span class="pp-tag">{extension.name}</span>{/each}</span>{:else}None reported{/if}</dd>
      </dl>
    </div>
  {/if}

  <div class="pp-form__actions">
    {#if oncancel}<button type="button" class="pp-btn pp-btn--quiet" onclick={oncancel}>{cancelLabel}</button>{/if}
    <button type="button" class={['pp-btn', busy === 'test' && 'is-busy']} aria-disabled={busy ? 'true' : undefined} onclick={() => submit('test')}>Test connection</button>
    <button type="submit" class={['pp-btn', 'pp-btn--primary', busy === 'save' && 'is-busy']} aria-disabled={busy ? 'true' : undefined}>{saveLabel}</button>
  </div>
  <p class="visually-hidden" role="status">{busy === 'test' ? 'Testing the connection' : busy === 'save' ? 'Connecting and saving' : ''}</p>
</form>
