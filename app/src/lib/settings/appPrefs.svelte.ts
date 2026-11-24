/** Settings > General and Playback: the saved preferences, changed one field at a time. */
import { api } from '$lib/api';
import type { AppPrefs } from '$lib/api';

class Preferences {
  value = $state.raw<AppPrefs | null>(null);
  error = $state('');
  #loading: Promise<void> | null = null;
  #lastSave: Promise<unknown> = Promise.resolve();

  load(): Promise<void> {
    return (this.#loading ??= api.prefs.get().then((value) => { this.value = value; this.error = ''; })
      .catch((reason) => { this.#loading = null; this.error = `Can’t read the settings. ${reason?.message ?? reason}`; }));
  }

  /** Optimistic: the control moves at once, and moves back with a message if the save fails. */
  set(change: Partial<AppPrefs> | ((current: AppPrefs) => Partial<AppPrefs>)): Promise<boolean> {
    const save = this.#lastSave.then(async () => {
      const before = this.value;
      if (!before) return false;
      const patch = typeof change === "function" ? change(before) : change;
      this.value = { ...before, ...patch };
      try {
        this.value = await api.prefs.set(this.value);
        this.error = '';
        return true;
      } catch (reason) {
        this.value = before;
        this.error = `That change wasn’t saved, so it has been put back. ${(reason as { message?: string })?.message ?? ''}`.trim();
        return false;
      }
    });
    this.#lastSave = save;
    return save;
  }

  setQuality(serverId: string, choice: AppPrefs['transcode'][string]): Promise<boolean> {
    return this.set((current) => {
      const transcode = { ...current.transcode };
      if (choice.format) transcode[serverId] = choice;
      else delete transcode[serverId];
      return { transcode };
    });
  }
}

export const appPrefs = new Preferences();
