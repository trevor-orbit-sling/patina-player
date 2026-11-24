<script lang="ts">
  import { api } from '$lib/api';
  import type { QueueItem } from '$lib/api';
  import { clock, counted, span } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import WindowControls from '$lib/window/WindowControls.svelte';
  import { shell } from '$lib/window/shell.svelte';
  import { trackActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { menu } from './menu.svelte';

  /* Docked beside the browser from 1200 px; below that it slides over it (CSS container query). */
  const queue = $derived(player.queue);
  const index = $derived(player.state?.index ?? -1);
  const current = $derived(index >= 0 ? queue[index] : undefined);
  const upNext = $derived(index >= 0 ? [...queue.slice(index + 1), ...queue.slice(0, index)] : queue);
  const total = $derived(queue.reduce((sum, item) => sum + item.track.durationSecs, 0));
  const hidden = $derived(!shell.queueOpen);
  let list = $state<HTMLDivElement>();

  function onkeydown(event: KeyboardEvent) {
    const row = (event.target as HTMLElement).closest<HTMLElement>('.pp-qrow');
    if (!row || !list) return;
    const rows = [...list.querySelectorAll<HTMLElement>('.pp-qrow')];
    const to = { ArrowDown: rows.indexOf(row) + 1, ArrowUp: rows.indexOf(row) - 1, Home: 0, End: rows.length - 1 }[event.key];
    if (to !== undefined && rows[to]) {
      event.preventDefault();
      rows.forEach((r) => (r.tabIndex = -1));
      rows[to].tabIndex = 0;
      rows[to].focus();
    } else if (event.key === 'Enter') {
      event.preventDefault();
      void player.playQueueItem(row.dataset.queueId!);
    }
  }
</script>

{#snippet row(item: QueueItem, isCurrent: boolean, tabbable: boolean)}
  <li>
    <div class={['pp-qrow', isCurrent && 'is-current']} data-queue-id={item.queueId} tabindex={tabbable ? 0 : -1} aria-current={isCurrent ? 'true' : undefined}
      role="button" aria-label="{item.track.title}, {item.track.artist}, {clock(item.track.durationSecs)}{isCurrent ? ', now playing' : ''}"
      title="{item.track.title} · {item.track.artist}" ondblclick={() => player.playQueueItem(item.queueId)}
      oncontextmenu={(event) => menu.open(event, `Actions for ${item.track.title}`, trackActions([item.track.id], () => void player.playQueueItem(item.queueId)))}>
      <Cover coverId={item.track.coverId} class="pp-cover--s" />
      <span class="pp-qrow__text"><span class="pp-qrow__title">{item.track.title}</span><span class="pp-qrow__sub">{item.track.artist}</span></span>
      <span class="pp-qrow__time">{clock(item.track.durationSecs)}</span>
    </div>
  </li>
{/snippet}

<aside class="pp-queue" aria-label="Queue" inert={hidden}>
  <div class="pp-queue__head" data-tauri-drag-region="deep">
    <h2 class="pp-queue__title">Queue</h2>
    <span class="pp-queue__meta">{#if queue.length}{counted(queue.length, 'track')} · {span(total)}{/if}</span>
    {#if queue.length}
      <button class="pp-icon-btn" aria-label="Clear queue" title="Clear queue" onclick={() => api.player.clearQueue()}><Icon name="trash-2" /></button>
    {/if}
    {#if shell.queueDocked}<WindowControls buttons={shell.buttons.right} />{/if}
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="pp-queue__list" bind:this={list} {onkeydown}>
    {#if current}
      <h3 class="pp-queue__label">Now playing</h3>
      <ul role="list">{@render row(current, true, true)}</ul>
      {#if upNext.length}
        <h3 class="pp-queue__label">Next up</h3>
        <ul role="list">{#each upNext as item (item.queueId)}{@render row(item, false, false)}{/each}</ul>
      {/if}
    {:else}
      <div class="pp-empty">
        <Icon name="list-music" />
        <p class="pp-empty__title">The queue is empty</p>
        <p>Double-click an album or a track, or right-click one and choose Add to queue.</p>
      </div>
    {/if}
  </div>
</aside>
