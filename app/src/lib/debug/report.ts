/** Diagnostics as plain text: what "Copy diagnostics" puts on the clipboard, and how each line is worded on screen. */
import type { DiagnosticsSnapshot } from '$lib/api';

const MB = 1024 * 1024;
export const megabytes = (bytes: number | undefined | null) => (bytes == null ? 'Not reported' : bytes >= 1024 * MB ? `${(bytes / (1024 * MB)).toFixed(1)} GB` : `${Math.round(bytes / MB)} MB`);

const when = (iso: string | null | undefined) => {
  const date = iso ? new Date(iso) : null;
  return date && !Number.isNaN(date.getTime()) ? new Intl.DateTimeFormat('en-AU', { dateStyle: 'medium', timeStyle: 'short' }).format(date) : '';
};

export function versionLine(snapshot: DiagnosticsSnapshot): string {
  const app = snapshot.app;
  if (!app?.version) return 'Not reported';
  return `${app.version}${app.commit ? ` (${app.commit})` : ''}${app.debugBuild ? ', development build' : ''}`;
}

export function serverLine(server: DiagnosticsSnapshot['server']): string {
  if (!server) return 'No server connected';
  const type = server.serverType ? server.serverType[0].toUpperCase() + server.serverType.slice(1) : 'Subsonic server';
  return server.serverVersion ? `${type} ${server.serverVersion}` : type;
}

export function syncLine(sync: DiagnosticsSnapshot['sync']): string {
  const at = when(sync?.finishedAt);
  const line = outcome(sync, at);
  if (sync?.albums == null || sync.status === 'running') return line;
  const n = new Intl.NumberFormat('en-AU');
  const took = sync.durationMs == null ? '' : ` in ${sync.durationMs >= 10_000 ? Math.round(sync.durationMs / 1000) : (sync.durationMs / 1000).toFixed(1)} s`;
  return `${line} · ${n.format(sync.albums)} albums and ${n.format(sync.tracks ?? 0)} tracks fetched${took}`;
}

function outcome(sync: DiagnosticsSnapshot['sync'], at: string): string {
  switch (sync?.status) {
    case 'running': return 'Syncing now';
    case 'complete': return at ? `Finished ${at}` : 'Finished';
    case 'error': return at ? `Stopped ${at}` : 'Stopped';
    case 'idle': return at ? `Finished ${at}` : 'Not synced yet';
    default: return 'Not reported';
  }
}

export function streamLine(audio: DiagnosticsSnapshot['audio']): string {
  if (!audio) return 'Not reported';
  const stream = audio.stream;
  if (!stream) return 'Nothing is playing';
  const parts = [
    stream.codec?.toUpperCase(),
    stream.sampleRate ? `${+(stream.sampleRate / 1000).toFixed(1)} kHz` : null,
    stream.bitDepth ? `${stream.bitDepth} bit` : null,
    stream.channels ? (stream.channels === 2 ? 'stereo' : stream.channels === 1 ? 'mono' : `${stream.channels} channels`) : null,
    stream.bitRateKbps ? `${new Intl.NumberFormat('en-AU').format(Math.round(stream.bitRateKbps))} kbit/s` : null,
  ].filter(Boolean);
  return parts.length ? parts.join(' · ') : 'Playing; the format was not reported';
}

export function cacheLine(cache: DiagnosticsSnapshot['cache']): string {
  if (!cache) return 'Not reported';
  const covers = cache.coverBytes == null ? '' : `${megabytes(cache.coverBytes)} in ${new Intl.NumberFormat('en-AU').format(cache.coverFiles ?? 0)} covers`;
  const audio = cache.audioBytes == null ? '' : `${megabytes(cache.audioBytes)}${cache.audioLimitBytes ? ` of ${megabytes(cache.audioLimitBytes)}` : ''} audio`;
  return [audio, covers].filter(Boolean).join(' · ') || 'Not reported';
}

/**
 * The backend redacts the log before it gets here. This is a second net for the same things, so a
 * line that slipped through still cannot put a credential on the clipboard: Subsonic sign-in
 * parameters (u, p, t, s, apiKey), anything called password, token or secret, and user:pass@ in a URL.
 */
export function redact(line: string): string {
  return line
    .replace(/([?&\s"'(]|^)(u|p|t|s|apiKey|api_key|password|passwd|token|secret)=(?!\[redacted\])[^&\s"')]+/gi, '$1$2=[redacted]')
    .replace(/("(?:password|passwd|token|secret|apiKey|api_key)"\s*:\s*)"[^"]*"/gi, '$1"[redacted]"')
    .replace(/(\b[a-z][a-z0-9+.-]*:\/\/)[^/\s:@]+:[^/\s@]+@/gi, '$1[redacted]@');
}

export function reportText(snapshot: DiagnosticsSnapshot | null, log: string[] | null, ua = navigator.userAgent): string {
  const s = snapshot ?? {};
  const lines = [
    'Patina Player diagnostics',
    `Copied ${new Date().toISOString()}`,
    '',
    `Version: ${versionLine(s)}`,
    `WebKitGTK: ${s.runtime?.webkitGtk ?? 'Not reported'}`,
    `GTK: ${s.runtime?.gtk ?? 'Not reported'}`,
    `Web engine: ${ua}`,
    '',
    `Server: ${serverLine(s.server)}`,
    `Subsonic API: ${s.server?.apiVersion ?? 'Not reported'}${s.server?.openSubsonic ? ' (OpenSubsonic)' : ''}`,
    `Extensions: ${s.server?.extensions?.length ? s.server.extensions.map((e) => `${e.name} v${e.versions.join('/')}`).join(', ') : 'None reported'}`,
    `Last sync: ${syncLine(s.sync)}`,
    ...(s.sync?.error ? [`Sync error: ${s.sync.error}`] : []),
    '',
    `Cache: ${cacheLine(s.cache)}`,
    `Memory (PSS): ${megabytes(s.memory?.totalPssBytes)}`,
    ...(s.memory?.processes ?? []).map((p) => `  ${p.name} (${p.pid}): PSS ${megabytes(p.pssBytes)}${p.rssBytes == null ? '' : `, RSS ${megabytes(p.rssBytes)}`}`),
    '',
    `Audio output: ${s.audio?.output ?? 'Not reported'}`,
    `Stream: ${streamLine(s.audio)}`,
    '',
    `Log (last ${log?.length ?? 0} lines):`,
    ...(log ?? []),
  ];
  return lines.map(redact).join('\n');
}

/** WebKitGTK only grants the async clipboard inside a click; the old command still works when it refuses. */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch { /* fall through to the selection-based copy */ }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.cssText = 'position:fixed;inset:0 auto auto 0;opacity:0;pointer-events:none';
  document.body.append(area);
  const before = document.activeElement as HTMLElement | null;
  area.select();
  const ok = document.execCommand('copy');
  area.remove();
  before?.focus({ preventScroll: true });
  if (!ok) throw new Error('The clipboard refused the text.');
}
