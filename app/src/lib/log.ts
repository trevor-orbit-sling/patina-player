import { invoke } from '@tauri-apps/api/core';

if (typeof window !== 'undefined') {
  for (const level of ['warn', 'error'] as const) {
    const original = console[level].bind(console);
    console[level] = (...args: unknown[]) => {
      original(...args);
      void invoke('frontend_log', { level }).catch(() => {});
    };
  }
  window.addEventListener('unhandledrejection', () => {
    void invoke('frontend_log', { level: 'error' }).catch(() => {});
  });
}
