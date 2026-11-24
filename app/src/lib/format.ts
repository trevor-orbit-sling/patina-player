/** Words and numbers, per DESIGN.md section 5: thousands separators, m:ss times, real plurals. */
const number = new Intl.NumberFormat('en-AU');
const plural = new Intl.PluralRules('en-AU');

export const count = (n: number) => number.format(n);

/** `1 album`, `1,284 albums`. */
export function counted(n: number, one: string, many = `${one}s`): string {
  return `${number.format(n)} ${plural.select(n) === 'one' ? one : many}`;
}

/** `4:20`, `1:02:05`. */
export function clock(totalSecs: number): string {
  const secs = Math.max(0, Math.floor(totalSecs));
  const [h, m, s] = [Math.floor(secs / 3600), Math.floor((secs % 3600) / 60), secs % 60];
  const tail = String(s).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${tail}` : `${m}:${tail}`;
}

/** `2 h 51 min`, `47 min`. */
export function span(totalSecs: number): string {
  const minutes = Math.round(totalSecs / 60);
  const [h, m] = [Math.floor(minutes / 60), minutes % 60];
  return h ? `${h} h ${m} min` : `${m} min`;
}
