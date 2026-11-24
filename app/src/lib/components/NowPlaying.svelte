<script lang="ts">
  import { appPrefs } from '$lib/settings/appPrefs.svelte';
  import { onMount, tick } from 'svelte';
  import { api } from '$lib/api';
  import type { RepeatMode } from '$lib/api';
  import { clock, counted } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import WindowControls from '$lib/window/WindowControls.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import { trackActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Lyrics from './Lyrics.svelte';
  import QualityControl from './QualityControl.svelte';
  import { menu } from './menu.svelte';
  import QueueList from './QueueList.svelte';
  import Wave from './Wave.svelte';

  /*
   * Now Playing, expanded (roadmap 1.6, landscape layout from the master page): the cover on the
   * left, the track, the waveform and the controls on the right, over a blurred copy of the cover.
   * It covers the whole window; the page underneath keeps its place and gets focus back on Esc.
   * Opened with the pointer it rises in 220 ms; from the keyboard it is simply there.
   */
  const ps = $derived(player.state);
  const queueId = $derived(player.current?.queueId);
  const item = $derived(player.current);
  const track = $derived(item?.track ?? null);
  const queue = $derived(player.queue);
  const next = $derived(ps && queue.length > 1 ? queue[(ps.index + 1) % queue.length] : null);
  const volume = $derived(Math.round((ps?.muted ? 0 : (ps?.volume ?? 0)) * 100));
  const nextRepeat: Record<RepeatMode, RepeatMode> = { off: 'all', all: 'one', one: 'off' };
  const repeatLabel: Record<RepeatMode, string> = { off: 'Repeat: off', all: 'Repeat: whole queue', one: 'Repeat: this track' };

  /* The cover is asked for at the size it is drawn: a bucket, so dragging the window edge does not refetch. */
  let artEdge = $state(0);
  let coverRatio = $state(1);
  const coverSize = $derived(artEdge > 400 ? 1024 : artEdge > 200 ? 640 : 320);
  let lyricsOpen = $state(false);
  let lyricsButton = $state<HTMLButtonElement>();
  function openLyrics() {
    lyricsOpen = true;
    void tick().then(() => lyricsButton?.focus({ preventScroll: true }));
  }

  let back = $state<HTMLButtonElement>();
  let queueButton = $state<HTMLButtonElement>();
  let queueClose = $state<HTMLButtonElement>();
  let queueInstant = $state(false);
  const opener = document.activeElement;

  onMount(() => {
    back?.focus({ preventScroll: true });
    return () => void tick().then(() => { if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true }); });
  });

  function toggleQueue(fromKeyboard: boolean) {
    queueInstant = fromKeyboard;
    shell.nowPlayingQueue = !shell.nowPlayingQueue;
  }
  /* The queue panel covers the bar's right end: it takes focus when it opens and hands it back to
     its button when it closes, however it was closed (its own button, Esc, the Queue button). */
  let queueWasOpen = false;
  $effect(() => {
    const open = shell.nowPlayingQueue;
    if (open !== queueWasOpen) void tick().then(() => (open ? queueClose : queueButton)?.focus({ preventScroll: true }));
    queueWasOpen = open;
  });
  function volumeWheel(event: WheelEvent) {
    if (!ps || !event.deltaY || !(event.target instanceof Element)
      || !event.target.closest('.pp-slider, [aria-label="Mute"], [aria-label="Unmute"]')) return;
    event.preventDefault();
    void api.player.setVolume(Math.min(1, Math.max(0, (ps.muted ? 0 : ps.volume) + (event.deltaY < 0 ? 0.05 : -0.05))));
  }
  void appPrefs.load();
</script>

<section class={['pp-np', 'pp-np--over', !shell.nowPlayingInstant && 'is-animated']} aria-label="Now Playing" data-bg={track?.coverId ? 'blur' : 'solid'}>
  {#if track?.coverId}<img class="pp-cover pp-np__bg" src={api.covers.url(track.coverId)} alt="" draggable="false" />{/if}
  <span class="pp-np__veil"></span>
  <header class="pp-np__bar" data-tauri-drag-region="deep">
    <div class="pp-np__bar-side">
    <WindowControls buttons={shell.buttons.left} />
    <button class="pp-icon-btn" bind:this={back} aria-label="Back to library" title="Back to library (Esc)" onclick={() => shell.closeNowPlaying()}><Icon name="chevron-down" size="l" /></button>
    </div>
    <p class="pp-np__context">
      {#if ps && track}Track <strong>{ps.index + 1}</strong> of {counted(queue.length, 'track')} in the queue{:else}Nothing is playing{/if}
    </p>
    <div class="pp-np__bar-side">
    <button class="pp-icon-btn" bind:this={queueButton} aria-label="Queue" title="Queue" aria-pressed={shell.nowPlayingQueue} aria-expanded={shell.nowPlayingQueue}
      onclick={(event) => toggleQueue(event.detail === 0)}><Icon name="panel-right" /></button>
    {#if track}
      <button class="pp-icon-btn" aria-label="More actions for {track.title}" title="More" aria-haspopup="menu"
        onclick={(event) => menu.open(event, `Actions for ${track.title}`, trackActions([track.id], undefined, track).slice(1))}><Icon name="ellipsis" /></button>
    {/if}
    <WindowControls buttons={shell.buttons.right} />
    </div>
  </header>
  {#if track && ps}
    <div class="pp-np__body" inert={shell.nowPlayingQueue}>
     <div class="pp-np__group" style:--ratio={coverRatio}>
      <div class="pp-np__art" bind:clientWidth={artEdge}>
        {#if lyricsOpen && queueId}
          <Lyrics {queueId} />
        {:else}
          <button class="pp-np__cover" aria-label="Show lyrics for {track.title}" onclick={openLyrics}>
            <Cover coverId={track.coverId} label="Cover of {track.album}" size={coverSize} bind:ratio={coverRatio} />
          </button>
        {/if}
      </div>
      <div class="pp-np__side">
        <div class="pp-np__top">
          <h1 class="pp-np__title pp-selectable" title={track.title}>{track.title}</h1>
          <p class="pp-np__album pp-selectable" title={track.album}>{track.album}</p>
          <p class="pp-np__artist pp-selectable" title={track.artist}>{track.artist}</p>
          <div class="pp-np__quality"><QualityControl /></div>
        </div>
        <div class="pp-np__cluster">
        <div>
          <Wave class="pp-wave--xl" plain={appPrefs.value?.progressNowPlaying === 'bar'} trackId={track.id} {queueId} positionSecs={player.positionSecs} durationSecs={track.durationSecs} onseek={player.seek} />
          <div class="pp-np__times"><span class="pp-time">{clock(player.positionSecs)}</span><span class="pp-time pp-time--end">{clock(track.durationSecs)}</span></div>
        </div>
        <div class="pp-np__controls">
          <button class="pp-icon-btn pp-icon-btn--l" aria-label="Shuffle" title="Shuffle" aria-pressed={ps.shuffle} onclick={() => api.player.setShuffle(!ps.shuffle)}><Icon name="shuffle" size="l" /></button>
          <button class="pp-icon-btn pp-icon-btn--l" aria-label="Previous" title="Previous" onclick={player.previous}><Icon name="skip-back" size="xl" solid /></button>
          <button class="pp-play pp-play--xl" aria-label={player.playing ? 'Pause' : 'Play'} title="{player.playing ? 'Pause' : 'Play'} (Space)" onclick={player.toggle}>
            <Icon name="play" size="xl" solid class="pp-icon--play" /><Icon name="pause" size="xl" solid class="pp-icon--pause" />
          </button>
          <button class="pp-icon-btn pp-icon-btn--l" aria-label="Next" title="Next" onclick={player.next}><Icon name="skip-forward" size="xl" solid /></button>
          <button class="pp-icon-btn pp-icon-btn--l" aria-label={repeatLabel[ps.repeat]} title={repeatLabel[ps.repeat]} aria-pressed={ps.repeat !== 'off'}
            onclick={() => api.player.setRepeat(nextRepeat[ps.repeat])}><Icon name="repeat" size="l" />{#if ps.repeat === 'one'}<span class="pp-repeat-one" aria-hidden="true">1</span>{/if}</button>
        </div>
        <div class="pp-np__tools" onwheel={volumeWheel}>
          <button class="pp-icon-btn" aria-label="Favourite" title={track.favourite ? 'Remove from favourites' : 'Add to favourites'} aria-pressed={track.favourite}
            onclick={() => api.player.setFavourite(track.id, !track.favourite)}><Icon name="heart" solid={track.favourite} /></button>
          <button class="pp-icon-btn" bind:this={lyricsButton} aria-label="Lyrics" aria-pressed={lyricsOpen}
            title={lyricsOpen ? 'Hide lyrics' : 'Show lyrics'} onclick={() => lyricsOpen = !lyricsOpen}><Icon name="mic-vocal" /></button>
          <button class="pp-icon-btn" aria-label={ps.muted ? 'Unmute' : 'Mute'} title={ps.muted ? 'Unmute' : 'Mute'} aria-pressed={ps.muted} onclick={() => api.player.setMuted(!ps.muted)}>
            <Icon name={ps.muted || ps.volume === 0 ? 'volume-x' : 'volume-2'} />
          </button>
          <input class="pp-slider" type="range" min="0" max="100" value={volume} aria-label="Volume" style:--pp-fill="{volume}%"
            oninput={(event) => api.player.setVolume(Number(event.currentTarget.value) / 100)} />
        </div>
        </div>
        <div class="pp-np__cluster">
        {#if next}
          <button class="pp-np__next" title="Skip to {next.track.title}" onclick={player.next}>
            <Cover coverId={next.track.coverId} class="pp-cover--s" />
            <span class="pp-qrow__text"><span class="pp-qrow__sub">Next up</span><span class="pp-qrow__title">{next.track.title}</span></span>
            <span class="pp-qrow__sub pp-np__next-artist">{next.track.artist}</span>
          </button>
        {/if}
        </div>
      </div>
     </div>
    </div>
  {:else}
    <div class="pp-empty pp-np__idle">
      <Icon name="disc-3" />
      <p class="pp-empty__title">Nothing is playing</p>
      <p>Go back to the library and double-click an album or a track.</p>
      <button class="pp-btn" onclick={() => shell.closeNowPlaying()}>Back to library</button>
    </div>
  {/if}
  {#if shell.nowPlayingQueue}
    <aside class={['pp-np__queue', !queueInstant && 'is-animated']} aria-label="Queue">
      <div class="pp-queue__head">
        <h2 class="pp-queue__title">Queue</h2>
        <span class="pp-queue__meta"></span>
        {#if queue.length}<button class="pp-icon-btn" aria-label="Clear queue" title="Clear queue" onclick={() => api.player.clearQueue()}><Icon name="trash-2" /></button>{/if}
        <button class="pp-icon-btn" bind:this={queueClose} aria-label="Hide queue" title="Hide queue (Esc)" onclick={(event) => toggleQueue(event.detail === 0)}><Icon name="panel-right" /></button>
        <!-- The panel covers the bar's right end, so the window buttons move into its head (DESIGN.md decisions, queue slide-over). -->
        <WindowControls buttons={shell.buttons.right} />
      </div>
      <QueueList zone="np-queue" />
    </aside>
  {/if}
</section>
