<script lang="ts">
  import Icon from './Icon.svelte';

  /* The filter bar's text field. It filters the list as you type (a short pause, so a fast typist
     does not make the library answer every letter) and Esc clears it. Ctrl+F lands here. */
  let { value = $bindable(''), label, placeholder }: { value?: string; label: string; placeholder: string } = $props();
  let draft = $state(value);
  let input = $state<HTMLInputElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => { if (value === '' && draft !== '' && document.activeElement !== input) draft = ''; });
  function oninput() {
    clearTimeout(timer);
    timer = setTimeout(() => (value = draft.trim()), 150);
  }
  function clear() {
    clearTimeout(timer);
    draft = '';
    value = '';
    input?.focus();
  }
  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && draft) { event.preventDefault(); event.stopPropagation(); clear(); }
  }
  function shortcut(event: KeyboardEvent) {
    if (event.ctrlKey && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'f') { event.preventDefault(); input?.focus(); input?.select(); }
  }
</script>

<svelte:window onkeydown={shortcut} />

<label class="pp-field pp-filterfield">
  <Icon name="list-filter" /><span class="visually-hidden">{label}</span>
  <input bind:this={input} type="text" bind:value={draft} {placeholder} autocomplete="off" autocorrect="off" spellcheck="false" aria-keyshortcuts="Control+F" {oninput} {onkeydown} />
  {#if draft}<button class="pp-icon-btn pp-filterfield__clear" aria-label="Clear filter text" title="Clear (Esc)" onclick={clear}><Icon name="x" /></button>{/if}
</label>
