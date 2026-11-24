/** The library sync as the UI sees it: the backend's latest status, and a way to start one. */
import { api } from '$lib/api';
import type { SyncStatus } from '$lib/api';
import { servers } from './servers.svelte';

class Sync {
  status = $state.raw<SyncStatus>({ status: 'idle' });
  #started = false;

  /** Idempotent. The first caller subscribes; everyone reads `status`. */
  start(): void {
    if (this.#started) return;
    this.#started = true;
    api.server.subscribeSync((status) => {
      this.status = status;
      // A finished sync moves "last synced": everyone showing the server list reads it again.
      if (status.status === 'complete') void servers.refresh();
    });
    void api.server.syncStatus().then((status) => (this.status = status)).catch(() => {});
  }

  get running() { return this.status.status === 'running'; }
  now = () => api.server.sync();
}

export const sync = new Sync();
