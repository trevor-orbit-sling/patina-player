/** The actions every album, artist and track offers (roadmap 1.3: "play next / add to queue / play now everywhere"). */
import { goto } from '$app/navigation';
import { api } from '$lib/api';
import type { Album, Artist, Genre, Id, Playlist, Track } from '$lib/api';
import { announcer } from '$lib/announce.svelte';
import { counted } from '$lib/format';
import { albumHref, artistHref, genreHref, playlistHref } from '$lib/nav';
import { player } from '$lib/player/player.svelte';
import { SEPARATOR, type MenuItem } from './menu.svelte';

type Ids = Id[] | (() => Promise<Id[]>);
const resolve = (ids: Ids) => (typeof ids === 'function' ? ids() : Promise.resolve(ids));

/** Queue some tracks and say so: with the queue panel closed nothing on screen would change. */
export async function playNext(ids: Ids) {
  const list = await resolve(ids);
  if (!list.length) return;
  await player.playNext(list);
  announcer.say(`${counted(list.length, 'track')} will play next`);
}
export async function addToQueue(ids: Ids, beforeQueueId: Id | null = null) {
  const list = await resolve(ids);
  if (!list.length) return;
  await player.addToQueue(list, beforeQueueId);
  announcer.say(`${counted(list.length, 'track')} added to the queue`);
}
export async function playNow(ids: Ids) {
  const list = await resolve(ids);
  if (list.length) await player.playNow(list);
}

const queueing = (ids: Ids, now: () => void): MenuItem[] => [
  { label: 'Play now', icon: 'play', hint: '↵', run: now },
  { label: 'Play next', icon: 'list-start', run: () => void playNext(ids) },
  { label: 'Add to queue', icon: 'list-end', run: () => void addToQueue(ids) },
];

/** `track` is given when the menu is for one track: only then do "Go to" entries make sense. */
export const trackActions = (ids: Ids, now: () => void = () => void playNow(ids), track?: Track): MenuItem[] => [
  ...queueing(ids, now),
  ...(track ? [
    SEPARATOR,
    { label: 'Go to album', icon: 'disc-3', run: () => void goto(albumHref(track.albumId, track.id)) },
    { label: 'Go to artist', icon: 'mic-vocal', run: () => void goto(artistHref(track.artistId)) },
  ] : []),
];

export const albumActions = (album: Album): MenuItem[] => {
  const tracks = () => api.player.albumTrackIds(album.id);
  return [
    ...queueing(tracks, () => void player.playAlbum(album.id)),
    SEPARATOR,
    { label: 'Open album', icon: 'disc-3', run: () => void goto(albumHref(album.id)) },
    { label: 'Go to artist', icon: 'mic-vocal', run: () => void goto(artistHref(album.artistId)) },
  ];
};

export const artistActions = (artist: Artist): MenuItem[] => {
  const tracks = () => api.library.trackIds({ filter: { artistId: artist.id }, sort: { key: 'album', descending: false }, limit: 500 });
  return [
    { label: 'Open artist', icon: 'mic-vocal', hint: '↵', run: () => void goto(artistHref(artist.id)) },
    SEPARATOR,
    { label: 'Play all', icon: 'play', run: () => void playNow(tracks) },
    { label: 'Play next', icon: 'list-start', run: () => void playNext(tracks) },
    { label: 'Add to queue', icon: 'list-end', run: () => void addToQueue(tracks) },
  ];
};

export const playlistActions = (playlist: Playlist): MenuItem[] => {
  const tracks = () => api.library.trackIds({ filter: { playlistId: playlist.id }, limit: 500 });
  return [
    { label: 'Open playlist', icon: 'list-music', hint: '↵', run: () => void goto(playlistHref(playlist.id)) },
    SEPARATOR,
    { label: 'Play now', icon: 'play', run: () => void playNow(tracks) },
    { label: 'Play next', icon: 'list-start', run: () => void playNext(tracks) },
    { label: 'Add to queue', icon: 'list-end', run: () => void addToQueue(tracks) },
  ];
};

export const genreActions = (genre: Genre): MenuItem[] => {
  const tracks = () => api.library.trackIds({ filter: { genreId: genre.id }, limit: 500 });
  return [
    { label: 'Show albums', icon: 'disc-3', hint: '↵', run: () => void goto(genreHref(genre.id)) },
    SEPARATOR,
    { label: 'Play now', icon: 'play', run: () => void playNow(tracks) },
    { label: 'Add to queue', icon: 'list-end', run: () => void addToQueue(tracks) },
  ];
};
