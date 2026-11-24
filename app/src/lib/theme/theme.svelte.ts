/**
 * Live theming, UI side. Rust (app/src-tauri/src/theme.rs) turns settings and the playing cover
 * into Material 3 roles; this file writes them on :root in one synchronous pass, so no frame ever
 * shows half a scheme (DESIGN.md section 2, rule 4).
 *
 * The cross-fade is a transition on the registered colour properties themselves: one declaration
 * on :root, and everything that reads a role fades with it. It is skipped for the first paint,
 * when "Instant colour updates" is on, and under reduced motion.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { loadFont } from './fonts';
import type { ThemePayload, ThemeSettings } from './types';

const ROLE_PREFIX = '--md-sys-color-';
const registered = new Set<string>();

/** `<color>` registration is what lets a custom property transition instead of snapping. */
function register(name: string) {
  if (registered.has(name)) return;
  registered.add(name);
  try {
    CSS.registerProperty({ name, syntax: '<color>', inherits: true, initialValue: 'transparent' });
  } catch {
    /* already registered by an earlier load (HMR) */
  }
}

class Theme {
  /** The payload on screen. `null` until the first one arrives. */
  payload = $state.raw<ThemePayload | null>(null);
  /** Set when the last change could not be saved or computed. Plain words, shown on Settings. */
  error = $state('');
  #appliedRev = -1;
  #fontLoad = 0;
  #reduce: MediaQueryList | null = null;
  #dark: MediaQueryList | null = null;

  get settings(): ThemeSettings | null {
    return this.payload?.settings ?? null;
  }

  /** Call once, before the window is shown. Resolves when the first theme is on screen. */
  async start(): Promise<void> {
    this.#reduce = matchMedia('(prefers-reduced-motion: reduce)');
    this.#dark = matchMedia('(prefers-color-scheme: dark)');
    this.#dark.addEventListener('change', (event) => void this.#send('system', 'theme_system', { dark: event.matches }));
    // Other windows (and Rust itself, once the player re-themes on track change) reach us here.
    try {
      await listen<ThemePayload>('theme:changed', (event) => this.#apply(event.payload));
      this.#apply(await invoke<ThemePayload>('theme_get', { systemDark: this.#dark.matches }));
    } catch (error) {
      this.error = `Could not load the theme, so the default colours are showing. ${String(error)}`;
    }
  }

  /** Change one or more Appearance settings. The whole UI re-themes when Rust answers. */
  set(change: Partial<ThemeSettings>): Promise<void> {
    if (!this.settings) return Promise.resolve();
    return this.#send('settings', 'theme_set', { settings: { ...this.settings, ...change } });
  }

  /**
   * The playing cover changed. `bytes` is the image file; `null` means nothing is playing.
   * `commandAt` is when the user's command started (`performance.now()`), for the 150 ms budget.
   */
  cover(bytes: Uint8Array | null, commandAt = performance.now()): Promise<void> {
    return this.#send('cover', 'theme_cover', bytes ?? new Uint8Array(), commandAt);
  }

  async #send(reason: string, command: string, args: Record<string, unknown> | Uint8Array, startedAt = performance.now()) {
    try {
      const payload = await invoke<ThemePayload>(command, args);
      this.error = '';
      // The broadcast of this same payload may have landed first; either way it is now on screen.
      this.#apply(payload);
      if (payload.rev !== this.#appliedRev) return;
      const appliedMs = performance.now() - startedAt;
      requestAnimationFrame(() => {
        void invoke('theme_applied', {
          rev: payload.rev, reason, appliedMs, paintedMs: performance.now() - startedAt, computeMicros: payload.computeMicros,
        });
      });
    } catch (error) {
      this.error = String(error);
    }
  }

  /** Returns false when the payload is older than what is already on screen. */
  #apply(payload: ThemePayload): boolean {
    if (payload.rev <= this.#appliedRev) return false;
    const first = this.#appliedRev < 0;
    this.#appliedRev = payload.rev;

    const root = document.documentElement;
    const roles = Object.keys(payload.tokens).filter((name) => name.startsWith(ROLE_PREFIX));
    roles.forEach(register);
    const fade = !first && !payload.settings.instant && !this.#reduce?.matches;
    root.style.transition = fade ? roles.map((name) => `${name} var(--pp-dur-theme) ease`).join(',') : 'none';
    root.dataset.ppMode = payload.mode;
    for (const name of roles) root.style.setProperty(name, payload.tokens[name]);
    root.style.setProperty('--pp-shape-scale', String(payload.settings.radius));
    const fontRevision = ++this.#fontLoad;
    void loadFont(payload.settings.font).then(() => {
      if (fontRevision === this.#fontLoad) {
        root.style.setProperty('--pp-font-ui', `var(--pp-font-${payload.settings.font})`);
      }
    });
    this.payload = payload;
    return true;
  }
}

export const theme = new Theme();
