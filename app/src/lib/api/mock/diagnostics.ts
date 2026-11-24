/**
 * Mock diagnostics: a plausible report so Settings > About & diagnostics and the developer overlay
 * can be built and proven without the backend. `?mock=nodiag` answers the way a build without the
 * diagnostics commands does, and `?mock=syncerror` reports a failed sync with its real error text.
 */
import type { DiagnosticsApi, DiagnosticsSnapshot } from '../types';
import { scenario } from './scenario';

const MB = 1024 * 1024;
const missing = () => Promise.reject(new Error('Command diagnostics_snapshot not found'));

function snapshot(): DiagnosticsSnapshot {
  // A little drift, so the overlay's memory line visibly updates.
  const web = Math.round((248 + Math.sin(Date.now() / 9000) * 6) * MB);
  const failed = scenario === 'syncerror';
  return {
    app: { version: '0.1.0', commit: '21d0c21', debugBuild: false },
    runtime: { webkitGtk: '2.50.1', gtk: '3.24.51' },
    server: {
      name: 'Sample library', serverType: 'navidrome', serverVersion: '0.58.0 (mock)', apiVersion: '1.16.1', openSubsonic: true,
      extensions: [{ name: 'transcodeOffset', versions: [1] }, { name: 'formPost', versions: [1] }, { name: 'songLyrics', versions: [1] }, { name: 'indexBasedQueue', versions: [1] }],
    },
    sync: failed
      ? { status: 'error', finishedAt: '2026-11-24T19:12:04+08:00', error: 'The server’s answer did not add up: album 6zbP5qoAEa1vKtzMt5WNCx reports 14 songs and returned 13.' }
      : { status: 'complete', finishedAt: '2026-11-24T19:12:04+08:00', error: null, albums: 12, tracks: 148, durationMs: 5800 },
    cache: { coverFiles: 412, coverBytes: 38_400_000, audioBytes: 512_000_000, audioLimitBytes: 1024 * MB },
    memory: {
      totalPssBytes: 118 * MB + web + 41 * MB,
      processes: [
        { pid: 48211, name: 'patina-player', rssBytes: 164 * MB, pssBytes: 118 * MB },
        { pid: 48240, name: 'WebKitWebProcess', rssBytes: web + 58 * MB, pssBytes: web },
        { pid: 48236, name: 'WebKitNetworkProcess', rssBytes: 72 * MB, pssBytes: 41 * MB },
      ],
    },
    audio: { output: 'Scarlett 2i2 USB (sample)', stream: { codec: 'flac', sampleRate: 44_100, bitDepth: 16, channels: 2, bitRateKbps: 987 } },
    logDir: '~/.local/state/patina-player/logs',
  };
}

const LOG = [
  '2026-11-24T19:11:58.204+08:00  INFO sync: started server=Sample library mode=incremental',
  '2026-11-24T19:11:58.391+08:00 DEBUG http: GET getAlbumList2 status=200 42ms u=[redacted] t=[redacted] s=[redacted]',
  '2026-11-24T19:12:03.870+08:00  INFO sync: albums seen=8000 fetched=12 tracks fetched=148',
  '2026-11-24T19:12:04.012+08:00  INFO sync: finished in 5.8s',
  '2026-11-24T19:14:20.551+08:00  INFO player: stopped -> playing track="A very long track title that goes on well past the edge of the log box so the line has to scroll sideways"',
  '2026-11-24T19:14:20.640+08:00  INFO audio: output changed to "Scarlett 2i2 USB (sample)" 44100 Hz stereo',
  // One line the pretend backend forgot to redact: the UI's own net has to catch it (lib/debug/report.ts).
  '2026-11-24T19:14:59.300+08:00 DEBUG http: GET https://listener:hunter2@music.example.net/rest/ping.view?u=listener&t=5f2a9c0e7b31&s=c1f0e9 apiKey=KEY-12345 password=hunter2',
  '2026-11-24T19:15:02.118+08:00  WARN webview: console.warn: cover 6crNgXG5wqOWbToRakM7aO took 1840 ms',
];

export const diagnostics: DiagnosticsApi = {
  snapshot: () => (scenario === 'nodiag' ? missing() : Promise.resolve(snapshot())),
  logTail: (lines) => (scenario === 'nodiag' ? missing() : Promise.resolve(scenario === 'firstrun' ? [] : LOG.slice(-lines))),
  openLogFolder: async () => {},
  exportBundle: async (path) => {
    await new Promise((done) => setTimeout(done, 500));
    if (/\/root\/|^\s*$/.test(path)) throw new Error('Permission denied (os error 13)');
  },
  defaultBundlePath: async () => '~/Downloads/patina-player-debug-20261124-1912.zip',
};
