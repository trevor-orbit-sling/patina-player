/** Window-level UI state shared by the frame's parts: title bar buttons, queue panel, Jump. */
import { isTauri } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { loadButtonLayout, parseButtonLayout, DEFAULT_BUTTON_LAYOUT, type ButtonLayout } from './layout';

/** The queue docks beside the browser from this window width (DESIGN.md section 3). */
const DOCK_QUERY = '(min-width: 1200px)';

/** The app's window, or `null` in a plain browser (`just ui`, ?mock), where there is no window to drive. */
export const appWindow = () => (isTauri() ? getCurrentWindow() : null);

class Shell {
  buttons = $state.raw<ButtonLayout>(parseButtonLayout(DEFAULT_BUTTON_LAYOUT));
  maximized = $state(false);
  /** Wide enough for the queue to dock. Below this it slides over the browser. */
  wide = $state(true);
  /** The user's choice for the docked panel, and separately whether the slide-over is out. */
  #queueDocked = $state(true);
  #queueOver = $state(false);
  /** True when the last queue toggle came from the keyboard: no slide (DESIGN.md, Motion). */
  queueInstant = $state(false);
  jumpOpen = $state(false);
  /** The expanded Now Playing view covers the window (roadmap 1.6). */
  nowPlaying = $state(false);
  /** Opened from the keyboard: no slide (DESIGN.md, Motion). */
  nowPlayingInstant = $state(false);
  /** Now Playing has its own queue panel, slid over its right edge. */
  nowPlayingQueue = $state(false);
  /** Lyrics are showing in Now Playing. Kept while the window is open, so closing and reopening Now Playing does not lose them. */
  lyrics = $state(false);
  /** The last lyrics change came from the keyboard (L): nothing slides (DESIGN.md, Motion). */
  lyricsInstant = $state(false);
  /** The transport's small lyrics popover, when Now Playing is closed. */
  transportLyrics = $state(false);

  get queueOpen() { return this.wide ? this.#queueDocked : this.#queueOver; }
  /** The slide-over is out: it covers the header bar's right end, so it carries its own close button. */
  get queueOver() { return !this.wide && this.#queueOver; }
  /**
   * The queue panel owns the window's top-right corner whenever it is showing, docked or slid over.
   * The right-hand window buttons follow that corner: queue head if so, header bar if not.
   */
  get queueAtCorner() { return this.queueOpen; }

  async start(): Promise<void> {
    const dock = matchMedia(DOCK_QUERY);
    this.wide = dock.matches;
    dock.addEventListener('change', (event) => {
      this.wide = event.matches;
      this.queueInstant = true;
      this.#queueOver = false; // never land with the panel covering the browser
    });
    const win = appWindow();
    const sync = async () => { this.maximized = (await win?.isMaximized().catch(() => false)) ?? false; };
    void win?.onResized(sync);
    void sync();
    this.buttons = await loadButtonLayout();
  }

  openNowPlaying(fromKeyboard: boolean) {
    this.nowPlayingInstant = fromKeyboard;
    this.nowPlayingQueue = false;
    this.nowPlaying = true;
  }
  closeNowPlaying() {
    this.nowPlaying = false;
    this.nowPlayingQueue = false;
  }

  /** The lyrics button, the cover, or L: Now Playing's lyrics when it is open, the transport's popover otherwise. */
  toggleLyrics(fromKeyboard: boolean) {
    this.lyricsInstant = fromKeyboard;
    if (this.nowPlaying) this.lyrics = !this.lyrics;
    else this.transportLyrics = !this.transportLyrics;
  }

  toggleQueue(fromKeyboard: boolean) {
    this.queueInstant = fromKeyboard;
    if (this.wide) this.#queueDocked = !this.#queueDocked;
    else this.#queueOver = !this.#queueOver;
  }
}

export const shell = new Shell();
