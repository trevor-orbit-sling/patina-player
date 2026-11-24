import { api, type AudioStreamInfo, type QueueItem, type ServerAccount, type Transcode } from '$lib/api';

export const QUALITY_RATES = [320, 256, 192, 128, 96];
export const ORIGINAL: Transcode = { format: null, maxBitRate: null };
const formats = { opus: 'Opus', mp3: 'MP3', aac: 'AAC', flac: 'FLAC' };

type Format = NonNullable<Transcode['format']>;
const probed = new Map<string, Promise<Format[] | null>>();

export function probeQuality(server: ServerAccount, row: QueueItem): Promise<Format[] | null> {
  if (!server.probe.extensions.some(({ name }) => name === 'transcoding')) return Promise.resolve(null);
  const id = JSON.stringify([server.id, row.track.id]);
  const cached = probed.get(id);
  if (cached) return cached;
  if (probed.size >= 64) probed.clear();
  const result = api.player.qualityFormats(row.queueId).catch(() => { probed.delete(id); return null; });
  probed.set(id, result);
  return result;
}

export function qualityFormats(server: ServerAccount, saved: Transcode, negotiated: Format[] | null) {
  const defaults: Format[] = ['mp3'];
  const navidrome = server.probe.serverType?.toLowerCase() === 'navidrome';
  if (navidrome || server.probe.extensions.some(({ name }) => name === 'transcoding')) defaults.unshift('opus');
  const available = [...(negotiated ?? defaults)];
  if (saved.format && !available.includes(saved.format)) available.push(saved.format);
  return available.map((value) => ({ value, label: formats[value] }));
}

export function qualityValue(quality: Transcode) {
  return quality.format ? `${quality.format}:${quality.maxBitRate ?? ''}` : '';
}

export function streamLabel(stream: AudioStreamInfo | null) {
  if (!stream) return '';
  const name = stream.codec === 'opus' ? 'Opus' : stream.codec.toUpperCase();
  if (stream.bitDepth) return `${name} ${stream.bitDepth}/${stream.sampleRate / 1000}`;
  return stream.bitrateKbps ? `${name} ${stream.bitrateKbps}` : name;
}
