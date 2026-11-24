/** The one right-click menu. Anything can open it; ContextMenu.svelte draws it. */
export interface MenuItem {
  label: string;
  icon: string;
  hint?: string;
  run: () => void;
}

class Menu {
  request = $state.raw<{ x: number; y: number; label: string; items: MenuItem[]; opener: HTMLElement | null } | null>(null);

  /** Opens at the pointer, or under the element when the keyboard's menu key asked. */
  open(event: MouseEvent, label: string, items: MenuItem[]) {
    event.preventDefault();
    const opener = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    const byKeyboard = event.button !== 2 && event.clientX === 0 && event.clientY === 0;
    const box = opener?.getBoundingClientRect();
    this.request = {
      x: byKeyboard && box ? box.left + 24 : event.clientX,
      y: byKeyboard && box ? box.bottom : event.clientY,
      label, items, opener,
    };
  }
}

export const menu = new Menu();
