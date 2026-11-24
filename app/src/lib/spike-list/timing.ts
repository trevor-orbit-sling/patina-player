import { invoke } from '@tauri-apps/api/core';
import type { View } from './pages.svelte';

export interface Saved {
  path: string;
  summary: {
    frames: number;
    p50Ms: number;
    p95Ms: number;
    p99Ms: number;
    droppedFramesAt60hz: number;
    overBudgetFrames: number;
  };
}

interface Setup {
  view: View;
  columns: number;
  rowHeight: number;
  totalItems: number;
  viewportWidth: number;
  viewportHeight: number;
}

export const nextFrame = () => new Promise<number>(resolve => requestAnimationFrame(resolve));

// A 5 s fling each way, decelerating into the turn. Sample the previous
// rendered window before issuing the next scroll. Keep raw rAF timestamps'
// differences at native precision, including stalls and the final interval.
export async function measure(setup: Setup, startPx: number, distance: number,
  move: (position: number) => void,
  probe: () => { populated: boolean; mounted: number; scrollTop: number },
  pagesFetched: () => number, signal: AbortSignal) {
  const frameDeltasMs: number[] = [];
  let framesMissingVisibleData = 0;
  let peakMountedItems = 0;
  let peakPx = startPx;
  const first = await nextFrame();
  let previous = first;
  for (;;) {
    const now = await nextFrame();
    signal.throwIfAborted();
    if (document.hidden) throw new Error('Window hidden. Run the measurement again.');
    frameDeltasMs.push(now - previous);
    previous = now;
    const { populated, mounted, scrollTop } = probe();
    peakPx = Math.max(peakPx, scrollTop);
    if (!populated) framesMissingVisibleData++;
    peakMountedItems = Math.max(peakMountedItems, mounted);
    const t = Math.min(1, (now - first) / 10_000);
    const offset = distance * (1 - Math.cos(2 * Math.PI * t)) / 2;
    move(Math.round(startPx + offset));
    if (t === 1) break;
  }
  await nextFrame();
  const endPx = probe().scrollTop;
  return invoke<Saved>('spike_list_save', { sample: {
    ...setup, startPx, peakPx, endPx, elapsedMs: previous - first, frameDeltasMs,
    peakMountedItems, framesMissingVisibleData, pagesFetched: pagesFetched(),
    devicePixelRatio, userAgent: navigator.userAgent
  } });
}
