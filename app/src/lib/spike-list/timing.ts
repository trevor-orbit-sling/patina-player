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
    idleIntervalMs: number;
    lateFrames: number;
    onTimePercent: number;
    rateHz: number;
    passed: boolean;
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

// Measure an independent, stationary control once per mounted page. Preserve
// its native deltas so each subsequent result can be rescored independently.
export async function calibrate(signal: AbortSignal) {
  const intervals: number[] = [];
  const first = await nextFrame();
  let previous = first;
  while (previous - first < 10_000) {
    const now = await nextFrame();
    signal.throwIfAborted();
    if (document.hidden) throw new Error('Window hidden during calibration.');
    intervals.push(now - previous);
    previous = now;
  }
  return intervals;
}

// A 5 s fling each way, decelerating into the turn. Sample the previous
// rendered window before issuing the next scroll. Keep raw rAF timestamps'
// differences at native precision, including stalls and the final interval.
export async function measure(setup: Setup, startPx: number, distance: number,
  move: (position: number) => void,
  probe: () => { populated: boolean; mounted: number; scrollTop: number },
  pagesFetched: () => number, signal: AbortSignal, idleDeltasMs: number[]) {
  const frameDeltasMs: number[] = [];
  let framesMissingVisibleData = 0;
  let peakMountedItems = 0;
  let peakPx = startPx;
  const first = await nextFrame();
  let previous = first;
  console.timeStamp('fling-start');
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
  console.timeStamp('fling-end');
  const endPx = probe().scrollTop;
  return invoke<Saved>('spike_list_save', { sample: {
    ...setup, startPx, peakPx, endPx, startedAtEpochMs: performance.timeOrigin + first, elapsedMs: previous - first, frameDeltasMs, idleDeltasMs,
    peakMountedItems, framesMissingVisibleData, pagesFetched: pagesFetched(),
    devicePixelRatio, userAgent: navigator.userAgent
  } });
}
