/** Mock settings store: one JSON document per key in the webview's localStorage, so it survives a restart. */
import type { SettingsApi } from '../types';

const PREFIX = 'pp-mock-settings:';

export const settings: SettingsApi = {
  async get<T>(key: string) {
    try {
      const stored = localStorage.getItem(PREFIX + key);
      return stored === null ? null : (JSON.parse(stored) as T);
    } catch {
      return null; // an unreadable document is treated as not there; the UI falls back to its defaults
    }
  },
  async set(key, value) {
    localStorage.setItem(PREFIX + key, JSON.stringify(value));
  },
};
