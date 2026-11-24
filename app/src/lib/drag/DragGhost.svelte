<script lang="ts">
  import Icon from '$lib/components/Icon.svelte';
  import { drag } from './drag.svelte';
</script>

{#if drag.payload}
  <div class={['pp-drag-ghost', 'pp-app', !drag.zone && 'is-nowhere']} style:transform="translate({drag.x + 14}px, {drag.y + 12}px)" aria-hidden="true">
    <Icon name={drag.zone ? 'list-plus' : 'music'} />{drag.payload.label}
  </div>
{/if}
