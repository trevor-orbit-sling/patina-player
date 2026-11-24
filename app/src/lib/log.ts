import { invoke } from '@tauri-apps/api/core';

function describe(value: unknown): string {
  if (value instanceof Error) return [value.message, value.stack].filter(Boolean).join('\n');
  if (typeof value === 'string') return value;
  try { return JSON.stringify(value) ?? String(value); }
  catch { return String(value); }
}

function forward(level: 'warn' | 'error', args: unknown[]) {
  void invoke('frontend_log', { level, message: args.map(describe).join(' ') }).catch(() => {});
}

if (typeof window !== 'undefined') {
  for (const level of ['warn', 'error'] as const) {
    const original = console[level].bind(console);
    console[level] = (...args: unknown[]) => {
      original(...args);
      forward(level, args);
    };
  }
  window.addEventListener('unhandledrejection', (event) => forward('error', [event.reason]));
}
