<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '$lib/api';
  import type { Id, QueueItem } from '$lib/api';
  import { announcer } from '$lib/announce.svelte';
  import { drag, type DragPayload } from '$lib/drag/drag.svelte';
  import { clock, counted, span } from '$lib/format';
  import { player } from '$lib/player/player.svelte';
  import { addToQueue, trackActions } from './actions';
  import Cover from './Cover.svelte';
  import Icon from './Icon.svelte';
  import { SEPARATOR, menu } from './menu.svelte';

  /*
   * The queue's rows, shared by the docked panel and Now Playing. Rows drag to reorder and tracks
   * dragged from a table drop between them. The same moves are on the keyboard (Alt+Up, Alt+Down,
   * Delete) and on each row's menu.
   */
  let { zone = 'queue' }: { zone?: string } = $props();

  const queue = $derived(player.queue);
  const index = $derived(player.state?.index ?? -1);
  const current = $derived(index >= 0 ? queue[index] : undefined);
  /** What plays after the current track, in the order it will play: the rest, then round to the start. */
  const upNext = $derived(index >= 0 ? [...queue.slice(index + 1), ...queue.slice(0, index)] : queue);
  const remaining = $derived(upNext.reduce((sum, item) => sum + item.track.durationSecs, 0));
  let list = $state<HTMLDivElement>();
  let focusId = $state<Id | null>(null);
  const tabStop = $derived(queue.some((item) => item.queueId === focusId) ? focusId : current?.queueId ?? queue[0]?.queueId);

  /** Where a drop would land: before this row, or `null` for the end of what is shown. `undefined` when nothing is over the list. */
  let dropBefore = $state<Id | null | undefined>(undefined);
  /** The end of "Next up" is just before the playing row once the queue has wrapped round. */
  const endTarget = () => (index > 0 ? current!.queueId : null);

  function target(y: number): Id | null {
    const rows = [...(list?.querySelectorAll<HTMLElement>('[data-next]') ?? [])];
    const hit = rows.find((row) => { const box = row.getBoundingClientRect(); return y < box.top + box.height / 2; });
    return hit ? hit.dataset.queueId! : null;
  }
  onMount(() => drag.register(zone, {
    accepts: (payload: DragPayload) => payload.kind === 'tracks' || payload.kind === 'queue-item',
    over: (_payload, _x, y) => (dropBefore = target(y)),
    leave: () => (dropBefore = undefined),
    drop(payload, _x, y) {
      const before = target(y);
      const real = before ?? endTarget();
      if (payload.kind === 'queue-item' && payload.queueId) {
        if (payload.queueId !== before) void api.player.moveQueueItem(payload.queueId, real).then(() => announcer.say('Queue order changed'));
      } else if (payload.trackIds) {
        void addToQueue(payload.trackIds, real);
      }
    },
  }));

  const rowsIn = () => [...(list?.querySelectorAll<HTMLElement>('.pp-qrow') ?? [])];
  async function refocus(queueId: Id) {
    focusId = queueId;
    await Promise.resolve();
    requestAnimationFrame(() => list?.querySelector<HTMLElement>(`[data-queue-id="${queueId}"]`)?.focus());
  }
  /** Alt+Up and Alt+Down: one place earlier or later in what plays next. */
  function nudge(item: QueueItem, step: 1 | -1) {
    const at = upNext.findIndex((entry) => entry.queueId === item.queueId);
    const to = at + step;
    if (at < 0 || to < 0 || to >= upNext.length) return;
    const before = step < 0 ? upNext[to].queueId : upNext[to + 1]?.queueId ?? endTarget();
    void api.player.moveQueueItem(item.queueId, before).then(() => {
      announcer.say(`${item.track.title} moved to position ${to + 1} of ${upNext.length} in Next up`);
      return refocus(item.queueId);
    });
  }
  function remove(item: QueueItem) {
    const rows = rowsIn();
    const at = rows.findIndex((row) => row.dataset.queueId === item.queueId);
    const neighbour = (rows[at + 1] ?? rows[at - 1])?.dataset.queueId;
    void api.player.removeQueueItem(item.queueId).then(() => {
      announcer.say(`${item.track.title} removed from the queue`);
      if (neighbour) return refocus(neighbour);
    });
  }
  const find = (queueId: string | undefined) => queue.find((item) => item.queueId === queueId);

  function onkeydown(event: KeyboardEvent) {
    const row = (event.target as HTMLElement).closest<HTMLElement>('.pp-qrow');
    const item = find(row?.dataset.queueId);
    if (!row || !item) return;
    const rows = rowsIn();
    const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (step && event.altKey) {
      event.preventDefault();
      nudge(item, step);
    } else if (step || event.key === 'Home' || event.key === 'End') {
      const to = step ? rows.indexOf(row) + step : event.key === 'Home' ? 0 : rows.length - 1;
      if (!rows[to]) return;
      event.preventDefault();
      focusId = rows[to].dataset.queueId!;
      rows[to].focus();
    } else if (event.key === 'Enter') {
      event.preventDefault();
      void player.playQueueItem(item.queueId);
    } else if (event.key === 'Delete' || event.key === 'Backspace') {
      event.preventDefault();
      remove(item);
    }
  }
  function rowMenu(event: MouseEvent, item: QueueItem, isCurrent: boolean) {
    const at = upNext.findIndex((entry) => entry.queueId === item.queueId);
    menu.open(event, `Actions for ${item.track.title}`, [
      { label: 'Play now', icon: 'play', hint: '↵', run: () => void player.playQueueItem(item.queueId) },
      ...(isCurrent ? [] : [
        ...(at > 0 ? [{ label: 'Move up', icon: 'chevron-up', hint: 'Alt ↑', run: () => nudge(item, -1) }] : []),
        ...(at < upNext.length - 1 ? [{ label: 'Move down', icon: 'chevron-down', hint: 'Alt ↓', run: () => nudge(item, 1) }] : []),
      ]),
      { label: 'Remove from queue', icon: 'x', hint: 'Del', run: () => remove(item) },
      ...trackActions([item.track.id], undefined, item.track).slice(3),
      SEPARATOR,
      { label: 'Clear queue', icon: 'trash-2', run: () => void api.player.clearQueue(), danger: true },
    ]);
  }
  function press(event: PointerEvent, item: QueueItem) {
    drag.arm(event, () => ({ kind: 'queue-item', label: item.track.title, queueId: item.queueId }));
  }
</script>

{#snippet row(item: QueueItem, isCurrent: boolean, last: boolean)}
  <li>
    <div class={['pp-qrow', isCurrent && 'is-current', dropBefore === item.queueId && !isCurrent && 'is-drop-before', last && dropBefore === null && 'is-drop-after',
        drag.payload?.queueId === item.queueId && 'is-moving']}
      data-queue-id={item.queueId} data-next={isCurrent ? undefined : ''} tabindex={item.queueId === tabStop ? 0 : -1} aria-current={isCurrent ? 'true' : undefined}
      role="button" aria-label="{item.track.title}, {item.track.artist}, {clock(item.track.durationSecs)}{isCurrent ? ', now playing' : ''}"
      aria-keyshortcuts={isCurrent ? 'Enter Delete' : 'Enter Delete Alt+ArrowUp Alt+ArrowDown'}
      title="{item.track.title} · {item.track.artist}" ondblclick={() => player.playQueueItem(item.queueId)} onfocus={() => (focusId = item.queueId)}
      onpointerdown={(event) => !isCurrent && press(event, item)} oncontextmenu={(event) => rowMenu(event, item, isCurrent)}>
      <Cover coverId={item.track.coverId} class="pp-cover--s" />
      <span class="pp-qrow__text"><span class="pp-qrow__title">{item.track.title}</span><span class="pp-qrow__sub">{item.track.artist}</span></span>
      <span class="pp-qrow__time">{clock(item.track.durationSecs)}</span>
      {#if !isCurrent}<Icon name="grip-vertical" class="pp-qrow__grip" />{/if}
    </div>
  </li>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class={['pp-queue__list', !current && drag.zone === zone && 'is-drop-empty']} bind:this={list} data-drop={zone} {onkeydown}>
  {#if current}
    <h3 class="pp-queue__label">Now playing</h3>
    <ul role="list">{@render row(current, true, false)}</ul>
    {#if upNext.length}
      <h3 class="pp-queue__label pp-queue__label--next"><span>Next up</span><span>{counted(upNext.length, 'track')} · {span(remaining)}</span></h3>
      <ul role="list">{#each upNext as item, i (item.queueId)}{@render row(item, false, i === upNext.length - 1)}{/each}</ul>
    {:else}
      <p class="pp-queue__hint">Nothing queued after this. Drag tracks here, or right-click one and choose Add to queue.</p>
    {/if}
  {:else}
    <div class="pp-empty">
      <Icon name="list-music" />
      <p class="pp-empty__title">The queue is empty</p>
      <p>Double-click an album or a track, drag tracks here, or right-click one and choose Add to queue.</p>
    </div>
  {/if}
</div>
