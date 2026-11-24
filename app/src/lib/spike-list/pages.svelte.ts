import { invoke } from '@tauri-apps/api/core';
import { SvelteMap } from 'svelte/reactivity';

export type View = 'list' | 'grid';

export interface Track {
  number: number;
  title: string;
  artist: string;
  album: string;
  durationSeconds: number;
}

interface Page {
  items: Track[];
  total: number;
  trackCount: number;
  generationUs: number;
}

const PAGE = 128;

export class LibraryPages {
  total = $state(0);
  trackCount = $state(0);
  error = $state('');
  fetched = 0;

  private pages = new SvelteMap<number, Track[]>();
  private wanted: number[] = [];
  private pending = new Set<number>();

  constructor(private view: View) {}

  at(index: number) {
    return this.pages.get(Math.floor(index / PAGE))?.[index % PAGE];
  }

  // Fetch the viewport first, then one page on either side. Fast scrollbar
  // jumps replace queued work. At most three requests can already be in flight.
  request(first: number, end: number) {
    const startPage = Math.floor(first / PAGE);
    const lastPage = Math.floor(Math.max(first, end - 1) / PAGE);
    const maxPage = Math.max(0, Math.ceil(this.total / PAGE) - 1);
    this.wanted = [];
    for (let p = startPage; p <= lastPage && p <= maxPage; p++) this.wanted.push(p);
    if (lastPage < maxPage) this.wanted.push(lastPage + 1);
    if (startPage > 0) this.wanted.push(startPage - 1);
    this.pump();
  }

  retry() {
    this.error = '';
    this.pump();
  }

  private pump() {
    if (this.error) return;
    for (const page of this.wanted) {
      if (this.pending.size >= 3) break;
      if (this.pages.has(page) || this.pending.has(page)) continue;
      this.pending.add(page);
      void this.load(page);
    }
  }

  private async load(page: number) {
    try {
      console.timeStamp(`page-request ${page}`);
      const response = await invoke<Page>('spike_list_page', {
        view: this.view, offset: page * PAGE, limit: PAGE
      });
      console.timeStamp(`page-ready ${page} ${response.generationUs}us`);
      this.total = response.total;
      this.trackCount = response.trackCount;
      this.fetched++;
      this.pages.set(page, response.items);
      for (const key of this.pages.keys()) {
        if (this.pages.size <= 12) break;
        if (!this.wanted.includes(key)) this.pages.delete(key);
      }
    } catch (error) {
      this.error = String(error);
    } finally {
      this.pending.delete(page);
      this.pump();
    }
  }
}
