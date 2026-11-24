import type { FontChoice } from './types';

const bundledFonts = {
  inter: { family: 'Inter Variable', load: () => import('./fonts/inter.css') },
  'roboto-flex': { family: 'Roboto Flex Variable', load: () => import('./fonts/roboto-flex.css') },
  'open-sans': { family: 'Open Sans Variable', load: () => import('./fonts/open-sans.css') },
  lato: { family: 'Lato', load: () => import('./fonts/lato.css') },
  montserrat: { family: 'Montserrat Variable', load: () => import('./fonts/montserrat.css') },
  poppins: { family: 'Poppins', load: () => import('./fonts/poppins.css') },
  'source-sans-3': { family: 'Source Sans 3 Variable', load: () => import('./fonts/source-sans-3.css') },
  'noto-sans': { family: 'Noto Sans Variable', load: () => import('./fonts/noto-sans.css') },
  'ibm-plex-sans': { family: 'IBM Plex Sans Variable', load: () => import('./fonts/ibm-plex-sans.css') },
  manrope: { family: 'Manrope Variable', load: () => import('./fonts/manrope.css') },
  'dm-sans': { family: 'DM Sans Variable', load: () => import('./fonts/dm-sans.css') },
  'work-sans': { family: 'Work Sans Variable', load: () => import('./fonts/work-sans.css') },
  nunito: { family: 'Nunito Variable', load: () => import('./fonts/nunito.css') },
  figtree: { family: 'Figtree Variable', load: () => import('./fonts/figtree.css') },
  outfit: { family: 'Outfit Variable', load: () => import('./fonts/outfit.css') },
  'plus-jakarta-sans': { family: 'Plus Jakarta Sans Variable', load: () => import('./fonts/plus-jakarta-sans.css') },
  lexend: { family: 'Lexend Variable', load: () => import('./fonts/lexend.css') },
  lora: { family: 'Lora Variable', load: () => import('./fonts/lora.css') },
  merriweather: { family: 'Merriweather Variable', load: () => import('./fonts/merriweather.css') },
  'jetbrains-mono': { family: 'JetBrains Mono Variable', load: () => import('./fonts/jetbrains-mono.css') },
} satisfies Partial<Record<FontChoice, { family: string; load: () => Promise<unknown> }>>;

/** Load the selected face and its Latin subsets before applying it. CJK and emoji fall back to
 * system fonts. The static default path never imports a font chunk. */
export async function loadFont(font: FontChoice): Promise<void> {
  const selected = (bundledFonts as Partial<Record<FontChoice, { family: string; load: () => Promise<unknown> }>>)[font];
  if (!selected) return;
  await selected.load();
  await document.fonts.load(`14px "${selected.family}"`, 'Aa 0123 café');
}
