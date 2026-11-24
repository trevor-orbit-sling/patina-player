/**
 * Dragging tracks to the queue and reordering the queue. Pointer events, not HTML5 drag and drop:
 * the webview's native drag is owned by Tauri's file-drop handling, and pointer events behave the
 * same under WebDriver, so the proof drives the real thing.
 *
 * Everything a drag can do also has a keyboard and menu path (Play next, Add to queue, Alt+Up/Down
 * in the queue). Dragging is the shortcut, never the only way.
 */
import type { Id } from '$lib/api';

export interface DragPayload {
  kind: 'tracks' | 'queue-item';
  /** Shown beside the pointer: "3 tracks", or a track title. */
  label: string;
  /** `tracks`: resolved on drop, because a big selection is not loaded row by row. */
  trackIds?: () => Promise<Id[]>;
  /** `queue-item`: the row being moved. */
  queueId?: Id;
}

export interface DropZone {
  accepts(payload: DragPayload): boolean;
  over(payload: DragPayload, x: number, y: number): void;
  leave(): void;
  drop(payload: DragPayload, x: number, y: number): void;
}

const THRESHOLD = 6;

class Drag {
  payload = $state.raw<DragPayload | null>(null);
  x = $state(0);
  y = $state(0);
  /** The zone under the pointer that accepts the payload, or `null`. */
  zone = $state<string | null>(null);
  #zones = new Map<string, DropZone>();

  register(name: string, zone: DropZone): () => void {
    this.#zones.set(name, zone);
    return () => { if (this.#zones.get(name) === zone) this.#zones.delete(name); };
  }

  /** Call from `pointerdown`. Nothing happens until the pointer has travelled 6 px. */
  arm(event: PointerEvent, make: () => DragPayload | null) {
    if (event.button !== 0 || this.payload) return;
    const [startX, startY] = [event.clientX, event.clientY];
    const hit = (x: number, y: number) => {
      const name = (document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-drop]'))?.dataset.drop ?? null;
      const zone = name ? this.#zones.get(name) : undefined;
      const next = zone && this.payload && zone.accepts(this.payload) ? name : null;
      if (next !== this.zone && this.zone) this.#zones.get(this.zone)?.leave();
      this.zone = next;
      if (next) zone!.over(this.payload!, x, y);
    };
    const move = (e: PointerEvent) => {
      if (!this.payload) {
        if (Math.hypot(e.clientX - startX, e.clientY - startY) < THRESHOLD) return;
        const payload = make();
        if (!payload) return end();
        this.payload = payload;
        document.body.classList.add('is-dragging');
      }
      this.x = e.clientX;
      this.y = e.clientY;
      hit(e.clientX, e.clientY);
    };
    const end = () => {
      removeEventListener('pointermove', move, true);
      removeEventListener('pointerup', up, true);
      removeEventListener('pointercancel', cancel, true);
      removeEventListener('keydown', key, true);
      if (this.zone) this.#zones.get(this.zone)?.leave();
      document.body.classList.remove('is-dragging');
      this.payload = null;
      this.zone = null;
    };
    const up = (e: PointerEvent) => {
      const [payload, zone] = [this.payload, this.zone ? this.#zones.get(this.zone) : undefined];
      if (payload) {
        // The click that follows this pointerup belongs to the drag, not to whatever is under it.
        const swallow = (click: MouseEvent) => { click.stopPropagation(); click.preventDefault(); };
        addEventListener('click', swallow, { capture: true, once: true });
        setTimeout(() => removeEventListener('click', swallow, true), 0);
        if (zone) zone.drop(payload, e.clientX, e.clientY);
      }
      end();
    };
    const cancel = () => end();
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || !this.payload) return;
      e.preventDefault();
      e.stopPropagation();
      end();
    };
    addEventListener('pointermove', move, true);
    addEventListener('pointerup', up, true);
    addEventListener('pointercancel', cancel, true);
    addEventListener('keydown', key, true);
  }
}

export const drag = new Drag();
