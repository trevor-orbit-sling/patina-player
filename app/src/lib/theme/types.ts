/** Mirrors app/src-tauri/src/theme.rs. Rust owns these values; the UI only shows and sends them. */

export type ThemeMode = 'system-light-dark' | 'light' | 'dark' | 'black' | 'system-light-black';
export type ColourSource = 'system' | 'omarchy' | 'custom' | 'theme';
export type Palette =
  | 'tonal-spot' | 'neutral' | 'vibrant' | 'expressive' | 'rainbow'
  | 'fruit-salad' | 'monochrome' | 'fidelity' | 'content';
export type SpecVersion = '2021' | '2025';
export type ContrastLevel = 'very-low' | 'low' | 'default' | 'high' | 'very-high';
export type NowPlayingSource = 'disabled' | 'material' | 'theme-mode' | 'dominant' | 'vibrant';
export type FontChoice =
  | 'system' | 'inter' | 'roboto-flex' | 'open-sans' | 'lato' | 'montserrat' | 'poppins'
  | 'source-sans-3' | 'noto' | 'noto-sans' | 'ibm-plex-sans' | 'manrope' | 'dm-sans' | 'work-sans'
  | 'nunito' | 'figtree' | 'outfit' | 'plus-jakarta-sans' | 'lexend' | 'lora' | 'merriweather'
  | 'jetbrains-mono' | 'mono';

export interface ThemeSettings {
  mode: ThemeMode;
  source: ColourSource;
  /** `#rrggbb` */
  seed: string;
  palette: Palette;
  spec: SpecVersion;
  contrast: ContrastLevel;
  nowPlaying: NowPlayingSource;
  ignoreSurfaces: boolean;
  instant: boolean;
  /** Corner radius multiplier, 0 to 2. */
  radius: number;
  font: FontChoice;
}

export interface ContrastCheck {
  id: 'text' | 'secondary-text' | 'primary-label' | 'selected-text' | 'accent' | 'outline';
  ratio: number;
  minimum: number;
  pass: boolean;
}

export interface ThemePayload {
  rev: number;
  mode: 'light' | 'dark' | 'black';
  /** `--md-sys-color-*` to `#rrggbb`. */
  tokens: Record<string, string>;
  settings: ThemeSettings;
  seed: string;
  fromCover: boolean;
  systemAccent: string | null;
  omarchyAvailable: boolean;
  checks: ContrastCheck[];
  presets: { id: string; colour: string }[];
  coverError: string | null;
  computeMicros: number;
}
