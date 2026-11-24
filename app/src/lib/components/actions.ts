/** The play actions every album and track offers (roadmap 1.3: "play next / add to queue / play now everywhere"). */
import { api } from '$lib/api';
import type { Album, Id } from '$lib/api';
import { player } from '$lib/player/player.svelte';
import type { MenuItem } from './menu.svelte';

export const trackActions = (trackIds: Id[], playNow: () => void = () => void player.playNow(trackIds)): MenuItem[] => [
  { label: 'Play now', icon: 'play', hint: '↵', run: playNow },
  { label: 'Play next', icon: 'list-start', run: () => void player.playNext(trackIds) },
  { label: 'Add to queue', icon: 'list-end', run: () => void player.addToQueue(trackIds) },
];

export const albumActions = (album: Album): MenuItem[] => {
  const tracks = () => api.player.albumTrackIds(album.id);
  return [
    { label: 'Play now', icon: 'play', hint: '↵', run: () => void player.playAlbum(album.id) },
    { label: 'Play next', icon: 'list-start', run: () => void tracks().then(player.playNext) },
    { label: 'Add to queue', icon: 'list-end', run: () => void tracks().then(player.addToQueue) },
  ];
};
