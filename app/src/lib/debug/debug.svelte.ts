/**
 * The developer overlay's switch. Development builds may always open it with Ctrl+Shift+D; a release
 * build only after "Developer overlay" is turned on in Settings > About & diagnostics.
 */
import { api } from '$lib/api';

const KEY = 'debug';
interface Saved { overlay: boolean }

class Debug {
  /** The Settings switch (release builds). */
  enabled = $state(false);
  /** A development build of the UI or of the Rust shell. */
  devBuild = $state(import.meta.env.DEV);
  open = $state(false);
  #started = false;

  get allowed() { return this.devBuild || this.enabled; }

  start(): void {
    if (this.#started) return;
    this.#started = true;
    void api.settings.get<Saved>(KEY).then((saved) => { if (saved?.overlay) this.enabled = true; }).catch(() => {});
    // A debug Rust build can carry a production UI bundle: ask the backend too. No answer means "release".
    if (!this.devBuild) void api.diagnostics.snapshot().then((snapshot) => { if (snapshot.app?.debugBuild) this.devBuild = true; }).catch(() => {});
  }

  async setEnabled(on: boolean): Promise<void> {
    const before = this.enabled;
    this.enabled = on;
    if (!this.allowed) this.open = false;
    try { await api.settings.set(KEY, { overlay: on } satisfies Saved); } catch (reason) { this.enabled = before; throw reason; }
  }

  toggle(): void { if (this.allowed) this.open = !this.open; }
}

export const debug = new Debug();
