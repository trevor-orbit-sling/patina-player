/**
 * Mock sign-in. It contacts nothing: the address you type decides the answer, so every message the
 * form can show is reachable by hand and from the proof scripts.
 *
 *   address contains "unreachable" or ends ".invalid"  ->  unreachable
 *   address contains "selfsigned"                      ->  certificate (until its fingerprint is trusted)
 *   address contains "oldtls"                          ->  tls
 *   address contains "notsubsonic"                     ->  protocol
 *   address contains "broken"                          ->  server (with the server's own words)
 *   address starts http:// without "Allow plain HTTP"  ->  plain-http
 *   password is "wrong", or empty for a new server     ->  auth
 *   password is "keyring" (on save only)               ->  keyring
 *   anything else                                      ->  a Navidrome with OpenSubsonic extensions
 *
 * Saved servers live in sessionStorage. The password is dropped on the floor.
 */
import type { ConnectionError, ConnectionResult, ServerAccount, ServerApi, ServerDraft, ServerProbe, ServerWrites, SyncStatus } from '../types';
import { scenario } from './scenario';

const KEY = 'pp-mock-servers';
const FINGERPRINT = '5f2a9c0e7b31d48a6c1f0e9d2b7a4c8e3f6d1a0b9c8e7f6a5d4c3b2a1f0e9d8c';
const PROBE: ServerProbe = {
  serverType: 'navidrome', serverVersion: '0.58.0 (mock)', apiVersion: '1.16.1', openSubsonic: true, authMode: 'salted-token',
  extensions: [{ name: 'transcodeOffset', versions: [1] }, { name: 'formPost', versions: [1] }, { name: 'songLyrics', versions: [1] }, { name: 'indexBasedQueue', versions: [1] }],
};
const SAMPLE: ServerAccount = {
  id: 's1', name: 'Sample library', url: 'https://music.example.net', username: 'listener', probe: PROBE,
  allowPlainHttp: false, active: true, lastSyncedAt: '2026-11-24T08:12:00+11:00',
};

function load(): ServerAccount[] {
  try {
    const stored = sessionStorage.getItem(KEY);
    if (stored) return JSON.parse(stored) as ServerAccount[];
  } catch { /* fall through to the default */ }
  return scenario === 'firstrun' ? [] : [SAMPLE];
}
let servers = load();
const store = () => sessionStorage.setItem(KEY, JSON.stringify(servers));
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
const fail = (kind: ConnectionError['kind'], field: ConnectionError['field'], extra: Partial<ConnectionError> = {}): ConnectionResult =>
  ({ ok: false, error: { kind, field, detail: null, fingerprint: null, ...extra } });

function check(draft: ServerDraft, saving: boolean): ConnectionResult {
  let url: URL;
  try { url = new URL(draft.url.trim()); } catch { return fail('protocol', 'url'); }
  if (!/^https?:$/.test(url.protocol) || !url.hostname) return fail('protocol', 'url');
  if (url.protocol === 'http:' && !draft.allowPlainHttp) return fail('plain-http', 'url');
  const host = url.hostname;
  if (host.includes('unreachable') || host.endsWith('.invalid')) return fail('unreachable', 'url');
  if (host.includes('selfsigned') && draft.trustedFingerprint !== FINGERPRINT) return fail('certificate', 'url', { fingerprint: FINGERPRINT });
  if (host.includes('oldtls')) return fail('tls', 'url');
  if (host.includes('notsubsonic')) return fail('protocol', 'url');
  if (host.includes('broken')) return fail('server', null, { detail: 'Error 0: database is locked' });
  if (!draft.username.trim()) return fail('auth', 'username');
  if (draft.password === 'wrong' || (!draft.password && !draft.id)) return fail('auth', 'password');
  if (saving && draft.password === 'keyring') return fail('keyring', null);
  return { ok: true, probe: PROBE };
}

let syncStatus: SyncStatus = { status: 'idle' };
const syncListeners = new Set<(status: SyncStatus) => void>();
const publish = (status: SyncStatus) => { syncStatus = status; for (const listener of syncListeners) listener(status); };
const writes = new Map<string, ServerWrites>();

export const server: ServerApi = {
  list: async () => servers,
  async test(draft) {
    await wait(450);
    return check(draft, false);
  },
  async save(draft) {
    await wait(450);
    const result = check(draft, true);
    if (!result.ok) return result;
    const existing = servers.find((entry) => entry.id === draft.id);
    const account: ServerAccount = {
      id: existing?.id ?? `s${Date.now().toString(36)}`, name: draft.name.trim() || new URL(draft.url.trim()).host,
      url: draft.url.trim(), username: draft.username.trim(), probe: result.probe, allowPlainHttp: draft.allowPlainHttp,
      active: existing?.active ?? servers.length === 0, lastSyncedAt: existing?.lastSyncedAt ?? null,
    };
    servers = existing ? servers.map((entry) => (entry.id === account.id ? account : entry)) : [...servers, account];
    store();
    return { ok: true, server: account };
  },
  async remove(serverId) {
    servers = servers.filter((entry) => entry.id !== serverId);
    if (servers.length && !servers.some((entry) => entry.active)) servers = servers.map((entry, i) => ({ ...entry, active: i === 0 }));
    store();
  },
  async setActive(serverId) {
    servers = servers.map((entry) => ({ ...entry, active: entry.id === serverId }));
    store();
  },
  async rename(serverId, name) {
    const existing = servers.find((entry) => entry.id === serverId);
    if (!existing) throw new Error('That music server is no longer configured.');
    const renamed = { ...existing, name: name.trim().replace(/\s+/g, ' ').slice(0, 80).trim() || new URL(existing.url).host };
    servers = servers.map((entry) => (entry.id === serverId ? renamed : entry));
    store();
    return renamed;
  },
  /* A pretend sync: counts climb for about three seconds, then it is complete. */
  async sync() {
    if (syncStatus.status === 'running') return;
    let step = 0;
    const tick = () => {
      step++;
      const progress = { albumsSeen: 8_000, albumsFetched: Math.min(8_000, step * 800), tracksFetched: Math.min(100_000, step * 10_000), tracksCompared: 0 };
      if (step < 10) { publish({ status: 'running', progress }); setTimeout(tick, 300); return; }
      servers = servers.map((entry) => (entry.active ? { ...entry, lastSyncedAt: new Date().toISOString() } : entry));
      store();
      publish({ status: 'complete', progress, finishedAt: Math.floor(Date.now() / 1000) });
    };
    tick();
  },
  syncStatus: async () => syncStatus,
  subscribeSync(listener) {
    syncListeners.add(listener);
    return () => syncListeners.delete(listener);
  },
  writes: async (serverId) => writes.get(serverId) ?? { scrobble: false, favourites: false, playlists: false, playQueue: false },
  async setWrites(serverId, next) { writes.set(serverId, { ...next }); },
};
