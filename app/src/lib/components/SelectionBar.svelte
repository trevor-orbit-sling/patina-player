<script lang="ts">
  import { count } from '$lib/format';
  import { addToQueue, playNext, playNow } from './actions';
  import Icon from './Icon.svelte';
  import { idsOf, type TrackSource } from './tracks';

  /* Shown in place of the count once more than one track is selected. The same actions as the menu. */
  let { source, selected = $bindable() }: { source: TrackSource; selected: Set<number> } = $props();
  const ids = () => idsOf(source, new Set(selected));
</script>

<div class="pp-batch" role="toolbar" aria-label="Selection">
  <span class="pp-batch__count" role="status">{count(selected.size)} selected</span>
  <button class="pp-btn pp-btn--tonal" onclick={() => playNow(ids)}><Icon name="play" solid />Play now</button>
  <button class="pp-btn pp-btn--quiet" onclick={() => playNext(ids)}>Play next</button>
  <button class="pp-btn pp-btn--quiet" onclick={() => addToQueue(ids)}>Add to queue</button>
  <button class="pp-icon-btn pp-batch__end" aria-label="Clear selection" title="Clear selection (Esc)" onclick={() => (selected = new Set())}><Icon name="x" /></button>
</div>
