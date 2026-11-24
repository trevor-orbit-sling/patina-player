/**
 * Dev-only switch for the states a kind sample library never shows (ui-craft S5.2.2, S6.2).
 * Open the app with `?mock=empty`, `?mock=error`, `?mock=slow`, `?mock=worst` or `?mock=firstrun`
 * (no server saved yet: the welcome card); it sticks for the session. `?mock=demo` goes back.
 */
export type Scenario = 'demo' | 'empty' | 'error' | 'slow' | 'worst' | 'firstrun';
const KEY = 'pp-mock-scenario';
const ALL: Scenario[] = ['demo', 'empty', 'error', 'slow', 'worst', 'firstrun'];

function read(): Scenario {
  if (typeof window === 'undefined') return 'demo';
  const asked = new URLSearchParams(window.location.search).get('mock') as Scenario | null;
  if (asked && ALL.includes(asked)) sessionStorage.setItem(KEY, asked);
  const stored = sessionStorage.getItem(KEY) as Scenario | null;
  return stored && ALL.includes(stored) ? stored : 'demo';
}

export const scenario: Scenario = read();
