/**
 * Every backend call goes through here so the developer overlay can say how long each command takes.
 * The cost when nobody is looking is two clock reads and one array write per call.
 */
import { invoke as send, type InvokeArgs, type InvokeOptions } from '@tauri-apps/api/core';

const KEEP = 200;

interface Samples { count: number; failed: number; recent: number[]; at: number }
const commands = new Map<string, Samples>();

function record(command: string, started: number, ok: boolean) {
  let entry = commands.get(command);
  if (!entry) commands.set(command, (entry = { count: 0, failed: 0, recent: [], at: 0 }));
  entry.count++;
  if (!ok) entry.failed++;
  // A ring: the newest KEEP timings, so the percentiles describe now and memory stays bounded.
  entry.recent[entry.at] = performance.now() - started;
  entry.at = (entry.at + 1) % KEEP;
}

export function invoke<T>(command: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  const started = performance.now();
  const call = send<T>(command, args, options);
  call.then(() => record(command, started, true), () => record(command, started, false));
  return call;
}

export interface IpcTiming { command: string; count: number; failed: number; p50: number; p95: number }

const at = (sorted: number[], share: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))];

/** Slowest first (by p95), so the command worth looking at is at the top. */
export function ipcTimings(): IpcTiming[] {
  return [...commands].map(([command, entry]) => {
    const sorted = [...entry.recent].sort((a, b) => a - b);
    return { command, count: entry.count, failed: entry.failed, p50: at(sorted, 0.5), p95: at(sorted, 0.95) };
  }).sort((a, b) => b.p95 - a.p95);
}

export function resetIpcTimings() { commands.clear(); }
