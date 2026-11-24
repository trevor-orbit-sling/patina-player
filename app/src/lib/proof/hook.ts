/**
 * Proof hook: lets a WebDriver script run the scroll benchmark and read Jump's timings in the real
 * window. It reuses the list spike's harness unchanged (lib/spike-list/timing.ts): the same idle
 * calibration, the same ten-second fling, the same Rust command that scores and saves the sample.
 *
 * Installed only when the session asks for it (sessionStorage "pp-proof" = "1"), so a normal run
 * carries one `if` and nothing on `window`.
 */
import { tick } from 'svelte';
import { api } from '$lib/api';
import { spectrumStats } from '$lib/components/Spectrum.svelte';
import { jumpTimings } from '$lib/components/jump';
import { prefs } from '$lib/prefs.svelte';
import { calibrate, measure, nextFrame, type Saved } from '$lib/spike-list/timing';
import { bench, type BenchTarget } from '$lib/virtual/Virtual.svelte';

let idle: number[] | undefined;

/** A page with no virtual list (Home, Settings, the queue) is flung by its own scroller, with the same harness. */
function plain(selector: string): BenchTarget {
  const el = document.querySelector<HTMLElement>(selector);
  if (!el) throw new Error(`Nothing matches ${selector}.`);
  return {
    view: 'list', label: selector,
    setup: () => ({ columns: 1, rowHeight: 1, totalItems: el.childElementCount || 1, viewportWidth: el.clientWidth, viewportHeight: el.clientHeight }),
    move: (px) => { el.scrollTop = px; },
    probe: () => ({ populated: true, mounted: el.querySelectorAll('*').length, scrollTop: el.scrollTop }),
    reset: () => {}, fetched: () => 0,
    maxScroll: () => Math.max(0, el.scrollHeight - el.clientHeight),
    midpoint: () => 0,
  };
}

async function fling(selector?: string): Promise<Saved & { label: string; view: string; travelPx: number; setup: unknown }> {
  const target = selector ? plain(selector) : bench.target;
  if (!target) throw new Error('No virtual list is mounted on this page.');
  const signal = new AbortController().signal;
  const deadline = performance.now() + 15_000;
  const waitFor = async (ready: () => boolean, what: string) => {
    while (!ready()) {
      if (performance.now() > deadline) throw new Error(`Timed out waiting for ${what}.`);
      await nextFrame();
    }
  };
  // Each run begins with a fresh cache at the middle of the list, as the spike did.
  target.reset();
  await waitFor(() => target.setup().totalItems > 0 && target.setup().viewportHeight > 0, 'the list to load');
  const setup = target.setup();
  const max = target.maxScroll();
  const start = Math.min(target.midpoint(), max);
  target.move(start);
  await tick();
  await waitFor(() => target.probe().populated, 'rows at the midpoint');
  idle ??= await calibrate(signal);
  const fetched = target.fetched();
  const travelPx = Math.max(0, Math.min(48 * setup.viewportHeight, max - start));
  const saved = await measure({ view: target.view, ...setup }, start, travelPx, target.move, () => {
    const now = target.setup();
    if (now.viewportHeight !== setup.viewportHeight || now.viewportWidth !== setup.viewportWidth) throw new Error('Window resized during the run.');
    return target.probe();
  }, () => target.fetched() - fetched, signal, idle);
  return { ...saved, label: target.label, view: target.view, travelPx, setup };
}

export function installProofHook() {
  if (sessionStorage.getItem('pp-proof') !== '1') return;
  Object.assign(window, {
    __ppProof: {
      fling, jumpTimings, hasList: () => bench.target !== null,
      /** The player the UI is using (mock or native), so a proof can queue and seek without hunting for buttons. */
      player: api.player,
      /** Frames received and drawn by the spectrum, and how many subscriptions are open. */
      spectrum: spectrumStats,
      /** Set saved view settings the way the UI does, so the page reacts and the change is stored. */
      prefs: (patch: Record<string, object>) => { for (const [key, value] of Object.entries(patch)) prefs.set(key, value); prefs.flush(); },
    },
  });
}
