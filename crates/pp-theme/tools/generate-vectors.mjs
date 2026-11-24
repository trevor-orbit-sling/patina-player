// Run: npm ci --prefix crates/pp-theme/tools && node crates/pp-theme/tools/generate-vectors.mjs
import * as m from '@material/material-color-utilities';
import {writeFileSync} from 'node:fs';
const variants = ['TonalSpot','Neutral','Vibrant','Expressive','Rainbow','FruitSalad','Monochrome','Fidelity','Content'];
const roles = Object.getOwnPropertyNames(m.MaterialDynamicColors).filter(k => m.MaterialDynamicColors[k]?.getArgb && !k.endsWith('PaletteKeyColor'));
const vectors = [];
for (const seed of [0xff6750a4,0xff0000ff,0xffb3261e]) for (const variant of variants) for (const contrast of [-1,-0.5,0,0.5,1]) for (const dark of [false,true]) {
 const scheme = new m[`Scheme${variant}`](m.Hct.fromInt(seed), dark, contrast);
 const tokens = Object.fromEntries(roles.map(role => [`--md-sys-color-${role.replace(/[A-Z]/g, c => '-'+c.toLowerCase())}`, m.hexFromArgb(m.MaterialDynamicColors[role].getArgb(scheme))]).sort(([a],[b])=>a.localeCompare(b)));
 vectors.push({seed,variant,contrast,dark,tokens});
}
writeFileSync(new URL('../tests/vectors.json', import.meta.url), JSON.stringify(vectors));
