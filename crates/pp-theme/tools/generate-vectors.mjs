// Run: npm ci --prefix crates/pp-theme/tools && node --experimental-loader ./crates/pp-theme/tools/resolve-loader.mjs crates/pp-theme/tools/generate-vectors.mjs
import * as m from '@material/material-color-utilities';
import {writeFileSync} from 'node:fs';
const variants = ['TonalSpot','Neutral','Vibrant','Expressive','Rainbow','FruitSalad','Monochrome','Fidelity','Content'];
const colors = new m.MaterialDynamicColors();
const roles = Object.getOwnPropertyNames(m.MaterialDynamicColors.prototype).filter(k => k !== 'constructor' && k !== 'highestSurface' && !k.endsWith('PaletteKeyColor') && !['primaryDim','secondaryDim','tertiaryDim','errorDim'].includes(k));
const vectors = [];
for (const spec of ['2021','2025']) for (const seed of [0xff6750a4,0xff0000ff,0xffb3261e]) for (const variant of variants) for (const contrast of [-1,-0.5,0,0.5,1]) for (const dark of [false,true]) {
 const scheme = new m[`Scheme${variant}`](m.Hct.fromInt(seed), dark, contrast, spec);
 const tokens = Object.fromEntries(roles.map(role => [`--md-sys-color-${role.replace(/[A-Z]/g, c => '-'+c.toLowerCase())}`, m.hexFromArgb(colors[role]().getArgb(scheme))]).sort(([a],[b])=>a.localeCompare(b)));
 if (spec === '2025' && ['TonalSpot','Neutral','Vibrant','Expressive'].includes(variant)) for (const role of ['primaryDim','secondaryDim','tertiaryDim','errorDim']) tokens[`--md-sys-color-${role.replace(/[A-Z]/g, c => '-'+c.toLowerCase())}`] = m.hexFromArgb(colors[role]().getArgb(scheme));
 vectors.push({spec,seed,variant,contrast,dark,tokens});
}
writeFileSync(new URL('../tests/vectors.json', import.meta.url), JSON.stringify(vectors));
