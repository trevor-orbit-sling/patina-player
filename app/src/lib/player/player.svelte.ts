/**
 * The player as the UI sees it: the latest state from the backend, plus the intents. No playback
 * logic lives here. Also carries the playing cover to the colour engine while the backend is a
 * mock (see CoverApi.bytes).
 */
import { api } from '$lib/api';
import type { Id, PageRequest, PlayerState, QueueItem, TrackSort } from '$lib/api';
import { theme } from '$lib/theme/theme.svelte';

const SESSION = 'session.queue';

interface SeekTarget { queueId: Id; positionSecs: number }

class Player {
  state = $state.raw<PlayerState | null>(null);
  queue = $state.raw<QueueItem[]>([]);
  #queueRevision = -1;
  #seekTarget = $state.raw<SeekTarget | null>(null);
  #sendingSeek = false;

  get positionSecs() {
    return this.#seekTarget && this.current?.queueId === this.#seekTarget.queueId
      ? this.#seekTarget.positionSecs
      : this.state?.positionSecs ?? 0;
  }
  #coverId: Id | null | undefined = undefined;
  /** When the user's last track-changing command started, for the re-theme timing. */
  #commandAt = 0;

  get current() { return this.state?.current ?? null; }
  get playing() { return this.state?.status === 'playing'; }

  async start(): Promise<void> {
    api.player.subscribe((state) => this.#receive(state));
    this.#receive(await api.player.state());
    // The backend plays through the system default until told otherwise: re-apply the saved choice (Settings > Playback).
    await api.settings.get<Record<string, { id?: string | null }>>('ui').then((ui) => {
      const id = ui?.output?.id;
      if (id) return api.prefs.setOutputDevice(id);
    }).catch(() => {});
    await this.#resume().catch(() => {});
  }

  // The playback worker saves the last queue and the position, including on a native window close.
  async #resume(): Promise<void> {
    if (this.state?.current) return; // the backend already has a queue: a reload, not a fresh start
    const [prefs, saved] = await Promise.all([api.prefs.get(), api.settings.get<{ ids: Id[]; index: number; positionSecs: number }>(SESSION)]);
    if (!prefs.restoreQueue || !saved?.ids?.length) return;
    await api.prefs.restoreQueue(saved.ids, saved.index, saved.positionSecs);
  }
  #receive(state: PlayerState) {
    if (this.state && state.revision <= this.state.revision) return;
    this.state = state;
    if (state.queueRevision !== this.#queueRevision) {
      this.#queueRevision = state.queueRevision;
      void api.player.queue().then((queue) => { this.queue = queue; });
    }
    const coverId = state.current?.track.coverId ?? null;
    if (coverId !== this.#coverId) {
      this.#coverId = coverId;
      const commandAt = this.#commandAt || performance.now();
      this.#commandAt = 0;
      void (coverId ? api.covers.bytes(coverId) : Promise.resolve(null))
        .catch(() => null) // an unreadable cover falls back to the base colours
        .then((bytes) => { if (this.#coverId === coverId) return theme.cover(bytes, commandAt); });
    }
  }

  #command<T>(run: () => Promise<T>): Promise<T> {
    this.#commandAt = performance.now();
    return run();
  }

  toggle = () => (this.playing ? api.player.pause() : api.player.play());
  next = () => this.#command(() => api.player.next());
  previous = () => this.#command(() => api.player.previous());
  seek = (positionSecs: number) => {
    const queueId = this.current?.queueId;
    if (!queueId) return;
    this.#seekTarget = { queueId, positionSecs };
    if (!this.#sendingSeek) void this.#sendSeeks();
  };

  async #sendSeeks() {
    this.#sendingSeek = true;
    while (this.#seekTarget) {
      const target = this.#seekTarget;
      try {
        this.#receive(await api.player.seek(target.positionSecs, target.queueId));
      } catch {
        // Restore the latest position if the command failed before accepting the target.
      }
      if (this.#seekTarget === target) this.#seekTarget = null;
    }
    this.#sendingSeek = false;
  }
  playQueueItem = (queueId: Id) => this.#command(() => api.player.playQueueItem(queueId));
  playNow = (trackIds: Id[], startIndex = 0) => this.#command(() => api.player.playNow(trackIds, startIndex));
  playNext = (trackIds: Id[]) => api.player.playNext(trackIds);
  addToQueue = (trackIds: Id[], beforeQueueId: Id | null = null) => api.player.addToQueue(trackIds, beforeQueueId);
  playList = (request: PageRequest<TrackSort>, startIndex: number) => this.#command(() => api.player.playList(request, startIndex));
  shuffleAll = () => this.#command(() => api.player.shuffleAll());
  playAlbum = async (albumId: Id) => this.playNow(await api.player.albumTrackIds(albumId));
}

export const player = new Player();
