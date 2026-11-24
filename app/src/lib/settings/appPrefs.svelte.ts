/** Settings > General and Playback: the saved preferences, changed one field at a time. */
import { api } from '$lib/api';
import type { AppPrefs } from '$lib/api';

class Preferences {
  value = $state.raw<AppPrefs | null>(null);
  error = $state('');
  #loading: Promise<void> | null = null;

  load(): Promise<void> {
    return (this.#loading ??= api.prefs.get().then((value) => { this.value = value; this.error = ''; })
      .catch((reason) => { this.#loading = null; this.error = `Can’t read the settings. ${reason?.message ?? reason}`; }));
  }

  /** Optimistic: the control moves at once, and moves back with a message if the save fails. */
  async set(patch: Partial<AppPrefs>): Promise<void> {
    const before = this.value;
    if (!before) return;
    this.value = { ...before, ...patch };
    try {
      this.value = await api.prefs.set(this.value);
      this.error = '';
    } catch (reason) {
      this.value = before;
      this.error = `That change wasn’t saved, so it has been put back. ${(reason as { message?: string })?.message ?? ''}`.trim();
    }
  }
}

export const appPrefs = new Preferences();
