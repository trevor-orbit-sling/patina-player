/** Which artist or album the info popover is showing, and the element it hangs from (plan section 7). */
import type { Id } from '$lib/api';

export interface InfoRequest {
  kind: 'artist' | 'album';
  id: Id;
  anchor: HTMLElement;
  /** Opened from the keyboard: simply there, no animation (DESIGN.md, Motion). */
  instant: boolean;
}

class InfoState {
  request = $state.raw<InfoRequest | null>(null);
  /** From a click on a name. `event.detail` is 0 for Enter and Space. */
  open(kind: InfoRequest['kind'], id: Id, event: MouseEvent) {
    const anchor = event.currentTarget as HTMLElement;
    // A second click on the name that is already showing closes it (S3.26.2).
    if (this.request?.anchor === anchor && this.request.id === id) { this.request = null; return; }
    this.request = { kind, id, anchor, instant: event.detail === 0 };
  }
  close() { this.request = null; }
}

export const info = new InfoState();
