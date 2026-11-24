/**
 * A window onto a long list, fetched a page at a time. The approach proven in the list spike
 * (lib/spike-list/pages.svelte.ts): viewport first, then one page either side, at most three
 * requests in flight, a fast scrollbar jump replaces queued work, a bounded cache.
 */
import { untrack } from 'svelte';
import { SvelteMap } from 'svelte/reactivity';
import type { Page } from '$lib/api';

const PAGE = 128;
const KEEP = 12;

export class Pages<T> {
  /** Size of the whole list. -1 until the first page answers. */
  total = $state(-1);
  error = $state('');
  /** True once the first answer has taken 300 ms: time to show a skeleton (ui-craft S3.21). */
  slow = $state(false);
  /** Pages fetched so far. Read by the scroll benchmark. */
  fetched = 0;
  /** Settles when the first page has answered, either way. */
  readonly ready: Promise<void>;

  #pages = new SvelteMap<number, T[]>();
  #wanted: number[] = [0];
  #pending = new Set<number>();
  #fetch: (offset: number, limit: number) => Promise<Page<T>>;
  #settle!: () => void;

  constructor(fetch: (offset: number, limit: number) => Promise<Page<T>>) {
    this.#fetch = fetch;
    this.ready = new Promise((resolve) => (this.#settle = resolve));
    const timer = setTimeout(() => { if (this.total < 0 && !this.error) this.slow = true; }, 300);
    void this.ready.then(() => { clearTimeout(timer); this.slow = false; });
    this.#pump();
  }

  /** A list that is already in hand (an album's tracks). Same interface, nothing to fetch. */
  static of<T>(items: T[]): Pages<T> {
    return new Pages<T>(async (offset, limit) => ({ items: items.slice(offset, offset + limit), offset, total: items.length }));
  }

  get loaded() { return this.total >= 0; }

  at(index: number): T | undefined {
    return this.#pages.get(Math.floor(index / PAGE))?.[index % PAGE];
  }

  request(first: number, end: number) {
    const startPage = Math.floor(first / PAGE);
    const lastPage = Math.floor(Math.max(first, end - 1) / PAGE);
    const maxPage = Math.max(0, Math.ceil(Math.max(0, this.total) / PAGE) - 1);
    this.#wanted = [];
    for (let p = startPage; p <= lastPage && p <= maxPage; p++) this.#wanted.push(p);
    if (lastPage < maxPage) this.#wanted.push(lastPage + 1);
    if (startPage > 0) this.#wanted.push(startPage - 1);
    this.#pump();
  }

  retry() {
    this.error = '';
    this.#pump();
  }

  /** Forget every page and fetch again from where the viewport is. For the scroll benchmark. */
  clear() {
    this.#pages.clear();
    this.#pump();
  }

  #pump() {
    if (this.error) return;
    for (const page of this.#wanted) {
      if (this.#pending.size >= 3) break;
      if (this.#pages.has(page) || this.#pending.has(page)) continue;
      this.#pending.add(page);
      void this.#load(page);
    }
  }

  async #load(page: number) {
    try {
      const response = await this.#fetch(page * PAGE, PAGE);
      this.total = response.total;
      this.fetched++;
      this.#pages.set(page, response.items);
      for (const key of this.#pages.keys()) {
        if (this.#pages.size <= KEEP) break;
        if (!this.#wanted.includes(key)) this.#pages.delete(key);
      }
    } catch (reason) {
      this.error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      this.#pending.delete(page);
      this.#settle();
      this.#pump();
    }
  }
}

/**
 * A list that follows reactive inputs (sort, filter). The one on screen stays until its replacement
 * has its first page, so changing the sort never blanks the page for a frame.
 */
export function live<S extends { pages: { ready: Promise<void> } }>(make: () => S): { readonly current: S } {
  const next = $derived.by(make);
  let current = $state.raw(untrack(() => next));
  $effect(() => {
    const wanted = next;
    if (wanted === untrack(() => current)) return;
    let alive = true;
    void wanted.pages.ready.then(() => { if (alive) current = wanted; });
    return () => { alive = false; };
  });
  return { get current() { return current; } };
}
