/** Jump's own pieces: what an action is, how text is scored against one, and how a match is marked. */
export interface JumpAction {
  id: string;
  title: string;
  /** Other words people type for it. Searched, never shown. */
  keywords: string;
  glyph: string;
  run: () => void;
}

export const norm = (text: string) => text.normalize('NFKD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

/** 3 starts with, 2 a word starts with, 1 contains, 0.8 initials ("os" for "Open settings"), 0 no match. Keywords count for half. */
export function scoreAction(action: JumpAction, query: string): number {
  /* Punctuation is not something people type: "settings ser" must find "Open settings: Server". */
  const words = (text: string) => norm(text).replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  const q = words(query);
  if (!q) return 0;
  const grade = (text: string) => {
    const at = text.indexOf(q);
    if (at === 0) return 3;
    if (at > 0) return text[at - 1] === ' ' ? 2 : 1;
    const initials = text.split(' ').map((word) => word[0] ?? '').join('');
    return initials.startsWith(q.replace(/ /g, '')) ? 0.8 : 0;
  };
  return Math.max(grade(words(action.title)), grade(words(action.keywords)) * 0.5);
}

/** Split a title around the part the query matched, for the underline. Whole title when nothing lines up. */
export function markMatch(title: string, query: string): [before: string, match: string, after: string] {
  const q = norm(query.trim());
  const text = norm(title);
  // Normalising can change the length (ligatures, Hangul), and then offsets no longer line up.
  if (!q || text.length !== title.length) return [title, '', ''];
  let at = text.search(new RegExp(`(^|[\\s\\-,.(])${q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`));
  if (at > 0) at += 1;
  else if (at < 0) at = text.indexOf(q);
  return at < 0 ? [title, '', ''] : [title.slice(0, at), title.slice(at, at + q.length), title.slice(at + q.length)];
}

/** Milliseconds from a keystroke to its rows being in the DOM. Read by the proof script (budget: 30). */
export const jumpTimings: number[] = [];
