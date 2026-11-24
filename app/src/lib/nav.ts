/** Detail pages take their id in the query string: every route stays a static file (adapter-static). */
import type { Id } from '$lib/api';

export const albumHref = (id: Id, trackId?: Id) => `/album?id=${encodeURIComponent(id)}${trackId ? `&track=${encodeURIComponent(trackId)}` : ''}`;
export const artistHref = (id: Id) => `/artist?id=${encodeURIComponent(id)}`;
export const playlistHref = (id: Id) => `/playlist?id=${encodeURIComponent(id)}`;
export const genreHref = (id: Id) => `/albums?genre=${encodeURIComponent(id)}`;
