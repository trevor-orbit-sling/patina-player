/**
 * View settings that outlive a restart (roadmap 1.3): grid or list, tile size, sort, table columns,
 * recent jumps. One small JSON document, read once before the first page renders so a page never
 * flashes its defaults, and written back shortly after each change.
 */
import { api } from '$lib/api';

const KEY = 'ui';

class Prefs {
  #doc = $state.raw<Record<string, unknown>>({});
  ready = $state(false);
  #timer: ReturnType<typeof setTimeout> | undefined;

  async start(): Promise<void> {
    try {
      this.#doc = (await api.settings.get<Record<string, unknown>>(KEY)) ?? {};
    } catch {
      /* unreadable settings: carry on with the defaults rather than block the window */
    }
    this.ready = true;
    addEventListener('pagehide', () => this.flush());
  }

  /** The stored values over `defaults`. Reactive: read it inside `$derived`. */
  get<T extends object>(key: string, defaults: T): T {
    const stored = this.#doc[key];
    return stored && typeof stored === 'object' ? { ...defaults, ...(stored as Partial<T>) } : defaults;
  }

  set<T extends object>(key: string, patch: Partial<T>): void {
    this.#doc = { ...this.#doc, [key]: { ...(this.#doc[key] as object | undefined), ...patch } };
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => this.flush(), 250);
  }

  flush(): void {
    clearTimeout(this.#timer);
    void api.settings.set(KEY, this.#doc).catch(() => {});
  }
}

export const prefs = new Prefs();
