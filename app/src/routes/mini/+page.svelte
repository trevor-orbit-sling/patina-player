<script lang="ts">
  import { appPrefs } from '$lib/settings/appPrefs.svelte';
  import Cover from '$lib/components/Cover.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import Wave from '$lib/components/Wave.svelte';
  import { clock } from '$lib/format';
  import { player } from '$lib/player/player.svelte';

  /* The mini-player's view (roadmap 1.6). This is the route only: the small always-on-top window
     that shows it is desktop integration's job. It fills whatever window it is given, down to
     about 320 by 96, and the whole surface drags the window. */
  const ps = $derived(player.state);
  const queueId = $derived(player.current?.queueId);
  const track = $derived(player.current?.track ?? null);
  void appPrefs.load();
</script>

<svelte:head><title>{track ? `${track.title} · ${track.artist}` : 'Patina Player'}</title></svelte:head>

<main class={['pp-miniplayer', player.playing && 'is-playing']} data-tauri-drag-region="deep" aria-label="Mini-player">
  {#if track && ps}
    <div class="pp-miniplayer__art"><Cover coverId={track.coverId} label="Cover of {track.album}" /></div>
    <div class="pp-miniplayer__side">
      <div>
        <span class="pp-now__title" title={track.title}>{track.title}</span>
        <span class="pp-now__sub" title="{track.artist} · {track.album}">{track.artist} · {track.album}</span>
      </div>
      <Wave plain={appPrefs.value?.progressTransport === 'bar'} trackId={track.id} {queueId} positionSecs={player.positionSecs} durationSecs={track.durationSecs} onseek={player.seek} />
      <div class="pp-miniplayer__controls">
        <button class="pp-icon-btn" aria-label="Previous" title="Previous" onclick={player.previous}><Icon name="skip-back" solid /></button>
        <button class="pp-play" aria-label={player.playing ? 'Pause' : 'Play'} title="{player.playing ? 'Pause' : 'Play'} (Space)" onclick={player.toggle}>
          <Icon name="play" size="l" solid class="pp-icon--play" /><Icon name="pause" size="l" solid class="pp-icon--pause" />
        </button>
        <button class="pp-icon-btn" aria-label="Next" title="Next" onclick={player.next}><Icon name="skip-forward" solid /></button>
        <span class="pp-time">{clock(player.positionSecs)} / {clock(track.durationSecs)}</span>
      </div>
    </div>
  {:else}
    <p class="pp-miniplayer__idle">Nothing is playing. Start something in the main window.</p>
  {/if}
</main>
