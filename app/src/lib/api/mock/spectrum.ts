/**
 * A stand-in for the player's spectrum (plan section 4): about 60 frames a second while the sample
 * player "plays", shaped like music (a bass hump, a moving mid peak, a falling treble, a pulse).
 * On pause the bars fall to the floor and the frames stop, as the real one does.
 */
import type { SpectrumApi, SpectrumFrame } from '../types';

export function createSpectrum(playing: () => boolean): SpectrumApi {
  let stop: (() => void) | null = null;
  return {
    subscribe(bands, onFrame) {
      stop?.();
      const count = Math.min(64, Math.max(48, Math.round(bands)));
      const levels = new Float32Array(count);
      let sequence = 0;
      let closed = false;
      const timer = setInterval(() => {
        const now = performance.now() / 1000;
        const live = playing();
        let any = false;
        for (let i = 0; i < count; i++) {
          const x = i / (count - 1);
          const beat = Math.max(0, Math.sin(now * Math.PI * 2 * 2)) ** 4;
          const target = live
            ? Math.max(0, 0.72 * Math.exp(-((x - 0.08) ** 2) / 0.006) * (0.55 + 0.45 * beat)
              + 0.6 * Math.exp(-((x - (0.45 + 0.25 * Math.sin(now * 0.7))) ** 2) / 0.012)
              + 0.42 * (1 - x) * (0.6 + 0.4 * Math.sin(now * 3 + i * 0.9)) - 0.05)
            : 0;
          // Fast up, slow down: about 15 ms attack and 200 ms release at 60 frames a second.
          levels[i] = target > levels[i] ? levels[i] + (target - levels[i]) * 0.7 : levels[i] * 0.92;
          if (levels[i] < 0.004) levels[i] = 0;
          any ||= levels[i] > 0;
        }
        if (!live && !any && sequence > 0 && settled) return;
        settled = !live && !any;
        const frame: SpectrumFrame = { sequence: sequence++, audibleAtMs: Date.now(), bands: Array.from(levels, (level) => Math.round(Math.min(1, level) * 255)) };
        onFrame(frame);
      }, 1000 / 60);
      let settled = false;
      const end = () => { if (closed) return; closed = true; clearInterval(timer); if (stop === end) stop = null; };
      stop = end;
      return { ready: Promise.resolve(1), close: async () => end() };
    },
  };
}
