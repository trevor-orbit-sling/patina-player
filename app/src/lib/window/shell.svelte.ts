/** Window-level UI state shared by the frame's parts: title bar buttons, queue panel, Jump. */
import { getCurrentWindow } from '@tauri-apps/api/window';
import { loadButtonLayout, parseButtonLayout, DEFAULT_BUTTON_LAYOUT, type ButtonLayout } from './layout';

/** The queue docks beside the browser from this window width (DESIGN.md section 3). */
const DOCK_QUERY = '(min-width: 1200px)';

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

  get queueOpen() { return this.wide ? this.#queueDocked : this.#queueOver; }
  /** Right-hand window buttons live in the queue's head when it is docked, else in the header bar. */
  get queueDocked() { return this.wide && this.#queueDocked; }

  async start(): Promise<void> {
    const dock = matchMedia(DOCK_QUERY);
    this.wide = dock.matches;
    dock.addEventListener('change', (event) => {
      this.wide = event.matches;
      this.queueInstant = true;
      this.#queueOver = false; // never land with the panel covering the browser
    });
    const win = getCurrentWindow();
    const sync = async () => { this.maximized = await win.isMaximized().catch(() => false); };
    void win.onResized(sync);
    void sync();
    this.buttons = await loadButtonLayout();
  }

  toggleQueue(fromKeyboard: boolean) {
    this.queueInstant = fromKeyboard;
    if (this.wide) this.#queueDocked = !this.#queueDocked;
    else this.#queueOver = !this.#queueOver;
  }
}

export const shell = new Shell();
