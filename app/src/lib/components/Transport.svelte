<script lang="ts">
  import { appPrefs } from '$lib/settings/appPrefs.svelte';
  import { api } from '$lib/api';
  import type { RepeatMode } from '$lib/api';
  import { clock } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import { trackActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import Lyrics from './Lyrics.svelte';
  import QualityControl from './QualityControl.svelte';
  import { menu } from './menu.svelte';
  import Wave from './Wave.svelte';

  const ps = $derived(player.state);
  const queueId = $derived(player.current?.queueId);
  const track = $derived(player.current?.track ?? null);
  const volume = $derived(Math.round((ps?.muted ? 0 : (ps?.volume ?? 0)) * 100));
  let lyricsPanel = $state<HTMLDivElement>();
  let lyricsOpen = $state(false);
  $effect(() => {
    if (shell.nowPlaying || shell.jumpOpen) shell.transportLyrics = false;
  });
  /* The button, L and light dismiss all meet in shell.transportLyrics; the popover follows it. */
  $effect(() => {
    const want = shell.transportLyrics;
    if (!lyricsPanel || lyricsPanel.matches(':popover-open') === want) return;
    if (want) lyricsPanel.showPopover(); else lyricsPanel.hidePopover();
  });
  let lyricsWasOpen = false;

  /* Scrolling over the volume controls changes the volume (roadmap 1.6). */
  function volumeWheel(event: WheelEvent) {
    if (!ps || !event.deltaY || !(event.target instanceof Element)
      || !event.target.closest('.pp-slider, [aria-label="Mute"], [aria-label="Unmute"]')) return;
    event.preventDefault();
    void api.player.setVolume(Math.min(1, Math.max(0, (ps.muted ? 0 : ps.volume) + (event.deltaY < 0 ? 0.05 : -0.05))));
  }
  const nextRepeat: Record<RepeatMode, RepeatMode> = { off: 'all', all: 'one', one: 'off' };
  const repeatLabel: Record<RepeatMode, string> = { off: 'Repeat: off', all: 'Repeat: whole queue', one: 'Repeat: this track' };
  void appPrefs.load();
</script>

<footer class="pp-transport" aria-label="Player" inert={shell.nowPlaying || shell.jumpOpen}>
  {#if track && ps}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="pp-transport__track" oncontextmenu={(event) => menu.open(event, `Actions for ${track.title}`, trackActions([track.id], undefined, track))}>
      <button class="pp-transport__open" aria-label="Open Now Playing: {track.title} by {track.artist}" title="Now Playing (Ctrl+N)" aria-keyshortcuts="Control+N" aria-haspopup="dialog"
        onclick={(event) => shell.openNowPlaying(event.detail === 0)}>
        <Cover coverId={track.coverId} class="pp-cover--m" />
        <span class="pp-transport__meta">
          <span class="pp-now__title" title={track.title}>{track.title}</span>
          <span class="pp-now__sub" title="{track.artist} · {track.album}">{track.artist} · {track.album}</span>
        </span>
      </button>
      <button class="pp-icon-btn" aria-label="Favourite" title={track.favourite ? 'Remove from favourites' : 'Add to favourites'} aria-pressed={track.favourite}
        onclick={() => api.player.setFavourite(track.id, !track.favourite)}><Icon name="heart" solid={track.favourite} /></button>
    </div>
    <div class="pp-transport__controls">
      <button class="pp-icon-btn pp-hide-narrow" aria-label="Shuffle" title="Shuffle" aria-pressed={ps.shuffle} onclick={() => api.player.setShuffle(!ps.shuffle)}><Icon name="shuffle" /></button>
      <button class="pp-icon-btn pp-icon-btn--l" aria-label="Previous" title="Previous" onclick={player.previous}><Icon name="skip-back" size="l" solid /></button>
      <button class="pp-play" aria-label={player.playing ? 'Pause' : 'Play'} title="{player.playing ? 'Pause' : 'Play'} (Space)" onclick={player.toggle}>
        <Icon name="play" size="l" solid class="pp-icon--play" /><Icon name="pause" size="l" solid class="pp-icon--pause" />
      </button>
      <button class="pp-icon-btn pp-icon-btn--l" aria-label="Next" title="Next" onclick={player.next}><Icon name="skip-forward" size="l" solid /></button>
      <button class="pp-icon-btn pp-hide-narrow" aria-label={repeatLabel[ps.repeat]} title={repeatLabel[ps.repeat]} aria-pressed={ps.repeat !== 'off'}
        onclick={() => api.player.setRepeat(nextRepeat[ps.repeat])}><Icon name="repeat" />{#if ps.repeat === 'one'}<span class="one" aria-hidden="true">1</span>{/if}</button>
    </div>
    <div class="pp-transport__seek">
      <span class="pp-time pp-time--end">{clock(player.positionSecs)}</span>
      <Wave plain={appPrefs.value?.progressTransport === 'bar'} trackId={track.id} {queueId} positionSecs={player.positionSecs} durationSecs={track.durationSecs} onseek={player.seek} />
      <span class="pp-time">{clock(track.durationSecs)}</span>
    </div>
    <div class="pp-transport__tools" onwheel={volumeWheel}>
      <QualityControl compact />
      <button class="pp-icon-btn" aria-label="Lyrics" title="Lyrics (L)" aria-keyshortcuts="L" aria-expanded={lyricsOpen} aria-controls="transport-lyrics"
        onpointerdown={() => lyricsWasOpen = lyricsOpen}
        onclick={() => { if (lyricsWasOpen) lyricsWasOpen = false; else shell.toggleLyrics(false); }}><Icon name="mic-vocal" /></button>
      <div id="transport-lyrics" popover="auto" class="lyrics-panel" bind:this={lyricsPanel}
        ontoggle={(event) => { lyricsOpen = event.newState === 'open'; shell.transportLyrics = lyricsOpen; }}>
        {#if lyricsOpen && queueId}<Lyrics {queueId} />{/if}
      </div>
      <button class="pp-icon-btn" aria-label={ps.muted ? 'Unmute' : 'Mute'} title={ps.muted ? 'Unmute' : 'Mute'} aria-pressed={ps.muted} onclick={() => api.player.setMuted(!ps.muted)}>
        <Icon name={ps.muted || ps.volume === 0 ? 'volume-x' : 'volume-2'} />
      </button>
      <input class="pp-slider pp-hide-narrow" type="range" min="0" max="100" value={volume} aria-label="Volume" style:--pp-fill="{volume}%"
        oninput={(event) => api.player.setVolume(Number(event.currentTarget.value) / 100)} />
    </div>
  {:else}
    <p class="idle">Nothing is playing. Double-click an album or a track to start.</p>
  {/if}
</footer>

<style>
  .lyrics-panel { position: fixed; inset: auto var(--pp-space-4) calc(72px + var(--pp-space-2)) auto; margin: 0; color: inherit; border: 0; padding: 0; background: none; border-radius: var(--pp-radius-l); box-shadow: var(--pp-shadow-float); inline-size: min(440px, calc(100vw - 32px)); block-size: min(480px, calc(100vh - 110px)); }
  .idle { grid-column: 1 / -1; color: var(--md-sys-color-on-surface-variant); padding-inline: var(--pp-space-2); }
  .one { position: absolute; inset-block-start: 3px; inset-inline-end: 4px; font-size: var(--pp-text-xs); font-weight: 650; line-height: 1; }
</style>
