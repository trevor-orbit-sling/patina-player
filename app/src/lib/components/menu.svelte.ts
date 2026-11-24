/** The one right-click menu. Anything can open it; ContextMenu.svelte draws it. */
export type MenuItem =
  | { label: string; icon: string; hint?: string; run: () => void; danger?: boolean; checked?: boolean; separator?: false }
  | { separator: true };

export const SEPARATOR: MenuItem = { separator: true };

class Menu {
  request = $state.raw<{ x: number; y: number; label: string; items: MenuItem[]; opener: HTMLElement | null } | null>(null);

  /** Opens at the pointer, or under the element when the keyboard's menu key asked. */
  open(event: MouseEvent, label: string, items: MenuItem[]) {
    event.preventDefault();
    const opener = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    const byKeyboard = event.button !== 2 && event.clientX === 0 && event.clientY === 0;
    const box = opener?.getBoundingClientRect();
    this.openAt(byKeyboard && box ? box.left + 24 : event.clientX, byKeyboard && box ? box.bottom : event.clientY, label, items, opener);
  }

  /** Opens at a point. `opener` gets focus back when the menu closes. */
  openAt(x: number, y: number, label: string, items: MenuItem[], opener: HTMLElement | null) {
    this.request = { x, y, label, items, opener };
  }
}

export const menu = new Menu();
