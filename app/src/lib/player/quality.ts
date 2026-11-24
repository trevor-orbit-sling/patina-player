/**
 * Stream quality: what is playing, what the file is, and what the server is asked to send.
 *
 * What comes from where:
 * - The formats on offer (Opus, MP3, AAC) are checked against the server: it is asked for a few
 *   bytes of each, once, and a format it does not really produce is shown as unavailable.
 * - The bitrate stops are ours. The Subsonic API takes any `maxBitRate` and lists none.
 */
import { api, type AudioStreamInfo, type FormatOffers, type ServerAccount, type TrackSource, type Transcode } from '$lib/api';

export type Format = NonNullable<Transcode['format']>;
export const ORIGINAL: Transcode = { format: null, maxBitRate: null };
/** kbit/s. Our list: the server accepts any number. */
export const RATES = [96, 128, 192, 256, 320];
export const RATE_WORDS: Record<number, string> = { 96: 'Data saver', 128: 'Everyday', 192: 'Recommended', 256: 'High', 320: 'Highest' };
export const DEFAULT_RATE = 192;
/** The picker's order. Opus first: it sounds best for its size. */
export const FORMATS: Format[] = ['opus', 'mp3', 'aac'];
const NAMES: Record<string, string> = {
  opus: 'Opus', mp3: 'MP3', aac: 'AAC', flac: 'FLAC', alac: 'ALAC', vorbis: 'Vorbis', ogg: 'Ogg', oga: 'Ogg', wav: 'WAV', aiff: 'AIFF', aif: 'AIFF',
  m4a: 'AAC', mp4: 'AAC', audio: 'Audio', wv: 'WavPack', ape: 'APE', dsf: 'DSD', dff: 'DSD', wma: 'WMA', mpc: 'Musepack',
};
const LOSSLESS = new Set(['flac', 'alac', 'wav', 'aiff', 'aif', 'ape', 'wv', 'dsf', 'dff']);

/** "flac" to "FLAC"; the decoder calls uncompressed audio "pcm_s16le" and the like. */
export const formatName = (codec: string) => codec.startsWith('pcm') ? 'PCM' : NAMES[codec.toLowerCase()] ?? codec.toUpperCase();
const isLossless = (codec: string) => codec.startsWith('pcm') || LOSSLESS.has(codec.toLowerCase());
/** 44100 to "44.1", 48000 to "48". */
const kHz = (hz: number) => String(Math.round(hz / 100) / 10);

export const sameChoice = (a: Transcode, b: Transcode) => a.format === b.format && (a.format === null || a.maxBitRate === b.maxBitRate);

/** "86 MB per hour". Bitrate x 3600 / 8: 1 kbit/s for an hour is 0.45 MB. */
export function perHour(kbps: number): string {
  const mb = kbps * 0.45;
  return mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB per hour` : `${Math.round(mb)} MB per hour`;
}

/** Could a file with this suffix hold this codec as it is? "m4a" holds AAC or ALAC; "ogg" several. */
function fromFile(codec: string, suffix: string): boolean {
  const kinds: Record<string, string[]> = {
    m4a: ['aac', 'alac'], mp4: ['aac', 'alac'], m4b: ['aac'], ogg: ['vorbis', 'opus', 'flac'], oga: ['vorbis', 'opus', 'flac'],
    wav: ['pcm'], aiff: ['pcm'], aif: ['pcm'],
  };
  const family = codec.startsWith('pcm') ? 'pcm' : codec.toLowerCase();
  return (kinds[suffix] ?? [suffix]).includes(family);
}

export interface StreamLabel {
  /** The chip: "FLAC 16/44.1", "Opus 192". Names the stream, never the setting. */
  text: string;
  /** For a screen reader: "FLAC, 16-bit, 44.1 kHz, lossless". */
  spoken: string;
  /** The server is converting: the chip gains a small glyph. */
  converted: boolean;
  /** Nothing is known yet. */
  busy: boolean;
}

/**
 * What is reaching the speakers. The decoder's own account of the stream when there is one;
 * before that, the file's tags from the server, or the saved choice. "Lossless" is only ever said
 * of a lossless codec.
 * `settled` says the playing stream was opened with `choice`: a variable-rate stream measures a
 * little off its target, and "Opus 192" is what was asked for. Far off it, the measurement is shown.
 */
export function streamLabel(stream: AudioStreamInfo | null, source: TrackSource | null, choice: Transcode, settled: boolean, playing = true): StreamLabel {
  const from = source?.suffix ? ` from ${formatName(source.suffix)}` : '';
  const made = (text: string, spoken: string, converted: boolean): StreamLabel => ({ text, spoken, converted, busy: false });
  if (stream) {
    const name = formatName(stream.codec);
    const converted = source?.suffix ? !fromFile(stream.codec, source.suffix) || (settled && choice.format === stream.codec) : settled && choice.format === stream.codec;
    const origin = converted ? `converted by the server${from}` : 'original file';
    if (isLossless(stream.codec)) {
      const tail = `lossless${converted ? `, ${origin}` : ''}`;
      return stream.bitDepth
        ? made(`${name} ${stream.bitDepth}/${kHz(stream.sampleRate)}`, `${name}, ${stream.bitDepth}-bit, ${kHz(stream.sampleRate)} kHz, ${tail}`, converted)
        : made(`${name} · Lossless`, `${name}, ${kHz(stream.sampleRate)} kHz, ${tail}`, converted);
    }
    // The bitrate asked for, unless the stream measures far from it (a mono file never reaches 192): then the truth.
    const asked = settled && choice.format === stream.codec ? choice.maxBitRate : null;
    const near = asked && (!stream.bitrateKbps || Math.abs(stream.bitrateKbps - asked) / asked <= 0.25);
    const rate = near ? asked : stream.bitrateKbps ?? asked;
    return made(rate ? `${name} ${rate}` : name, `${name}${rate ? `, ${rate} kbps` : ''}, ${origin}`, converted);
  }
  if (choice.format) {
    const name = formatName(choice.format);
    return made(`${name}${choice.maxBitRate ? ` ${choice.maxBitRate}` : ''}`, `${name}${choice.maxBitRate ? `, ${choice.maxBitRate} kbps` : ''}, converted by the server${from}`, true);
  }
  if (source?.suffix) {
    const name = formatName(source.suffix);
    if (source.lossless) {
      return source.bitDepth && source.sampleRate
        ? made(`${name} ${source.bitDepth}/${kHz(source.sampleRate)}`, `${name}, ${source.bitDepth}-bit, ${kHz(source.sampleRate)} kHz, lossless`, false)
        : made(`${name} · Lossless`, `${name}, lossless`, false);
    }
    const rate = source.bitRateKbps;
    return made(rate ? `${name} ${rate}` : name, `${name}${rate ? `, ${rate} kbps` : ''}, original file`, false);
  }
  return playing ? { text: '…', spoken: 'checking', converted: false, busy: true } : made('Original', 'original files', false);
}

/** "FLAC · 16-bit · 44.1 kHz · ~900 kbps · Lossless", from whichever facts are known. */
export function facts(format: string | null, bitDepth: number | null, sampleRate: number | null, kbps: number | null, lossless?: boolean | null): string {
  return [
    format ? formatName(format) : null,
    bitDepth ? `${bitDepth}-bit` : null,
    sampleRate ? `${kHz(sampleRate)} kHz` : null,
    kbps ? `~${kbps} kbps` : null,
    (lossless ?? (format ? isLossless(format) : false)) ? 'Lossless' : null,
  ].filter(Boolean).join(' · ');
}

export const sourceFacts = (source: TrackSource, withLossless = true) => facts(source.suffix, source.bitDepth, source.sampleRate, source.bitRateKbps, withLossless ? source.lossless : false);
export const streamFacts = (stream: AudioStreamInfo) => facts(stream.codec, stream.bitDepth, stream.sampleRate, stream.bitrateKbps);

/* One check per server for the life of the window (the backend remembers it too). A failed check
   is forgotten so the next look tries again. */
const checks = new Map<string, Promise<FormatOffers | null>>();
export function serverFormats(server: ServerAccount, refresh = false): Promise<FormatOffers | null> {
  const known = checks.get(server.id);
  if (known && !refresh) return known;
  const check = api.player.streamFormats(server.id, refresh);
  checks.set(server.id, check);
  check.then((offers) => { if (!offers && checks.get(server.id) === check) checks.delete(server.id); },
    () => { if (checks.get(server.id) === check) checks.delete(server.id); });
  return check;
}

const sources = new Map<string, Promise<TrackSource | null>>();
export function trackSource(serverId: string, trackId: string): Promise<TrackSource | null> {
  const key = `${serverId}\n${trackId}`;
  let found = sources.get(key);
  if (!found) {
    if (sources.size >= 64) sources.clear();
    found = api.player.trackSource(trackId).catch(() => { sources.delete(key); return null; });
    sources.set(key, found);
  }
  return found;
}
