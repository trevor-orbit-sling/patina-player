/** The saved servers, as the sidebar, the welcome card and Settings > Server all see them. */
import { api } from '$lib/api';
import type { ServerAccount } from '$lib/api';

class Servers {
  list = $state.raw<ServerAccount[]>([]);
  /** False until the first answer: nothing decides "first run" before then. */
  loaded = $state(false);
  error = $state('');

  get active(): ServerAccount | null { return this.list.find((server) => server.active) ?? null; }

  async refresh(): Promise<void> {
    try {
      this.list = await api.server.list();
      this.error = '';
    } catch (reason) {
      this.error = reason instanceof Error ? reason.message : String(reason);
    }
    this.loaded = true;
  }
}

export const servers = new Servers();
