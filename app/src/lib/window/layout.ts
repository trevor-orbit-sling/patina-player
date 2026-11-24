/**
 * Which window buttons to draw, and on which side.
 *
 * Desktops describe this with a layout string: names before the colon sit on the left, names after
 * it on the right. GNOME's default is `appmenu:close`; many people add minimise and maximise.
 * The string comes from Rust (`window_button_layout`), which is the hook pp-desktop will feed from
 * the settings portal. This file only parses it.
 */
import { invoke } from '@tauri-apps/api/core';

export type WindowButton = 'minimize' | 'maximize' | 'close';
export interface ButtonLayout {
  left: WindowButton[];
  right: WindowButton[];
}

export const DEFAULT_BUTTON_LAYOUT = 'appmenu:close';
const KNOWN: readonly string[] = ['minimize', 'maximize', 'close'];

export function parseButtonLayout(layout: string): ButtonLayout {
  const [left = '', right = ''] = (layout.includes(':') ? layout : DEFAULT_BUTTON_LAYOUT).split(':');
  const side = (names: string) => [...new Set(names.split(',').map((name) => name.trim()))]
    .filter((name): name is WindowButton => KNOWN.includes(name));
  return { left: side(left), right: side(right) };
}

/** Falls back to GNOME's default if the desktop cannot be asked. */
export async function loadButtonLayout(): Promise<ButtonLayout> {
  try {
    return parseButtonLayout(await invoke<string>('window_button_layout'));
  } catch {
    return parseButtonLayout(DEFAULT_BUTTON_LAYOUT);
  }
}
