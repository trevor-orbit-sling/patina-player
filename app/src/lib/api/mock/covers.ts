import type { CoverApi, Id } from '../types';

/* Inlined as data: URLs so the mock needs no network and no CSP change (img-src allows data:). */
const files = import.meta.glob<string>('./covers/*.png', { query: '?inline', import: 'default', eager: true });
const urls = new Map<Id, string>(
  Object.entries(files).map(([path, url]) => [path.slice(path.lastIndexOf('/') + 1, -4), url]),
);

export const hasCover = (id: Id) => urls.has(id);
/** Generated albums share the sample's covers: there are only so many PNGs worth inlining. */
export const GENERATED_COVERS: Id[] = [...urls.keys()].sort();

export const covers: CoverApi = {
  /* The mock has one 256 px PNG per cover and ignores the size hint. */
  url: (id) => urls.get(id) ?? '',
  async bytes(id) {
    const url = urls.get(id);
    if (!url) throw new Error(`No cover art for ${id}`);
    const binary = atob(url.slice(url.indexOf(',') + 1));
    const out = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i);
    return out;
  },
};
