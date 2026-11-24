<script lang="ts">
  let { keys }: { keys: string } = $props();
</script>

<span class="pp-keys">{#each keys.split(' ') as key (key)}<kbd class="pp-kbd">{key}</kbd>{/each}</span>
