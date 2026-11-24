<script lang="ts" generics="V extends string">
  import type { Snippet } from 'svelte';
  import type { Option } from './chips';
  import Icon from './Icon.svelte';

  /* A radio group drawn as Symfonium's chip row: every option visible, arrow keys move and select,
     one tab stop. The selected chip is filled and gains a check, so colour is not the only cue. */
  let { label, options, value, onchange, after }: {
    label: string; options: Option<V>[]; value: V | null; onchange: (value: V) => void; after?: Snippet;
  } = $props();

  const usable = $derived(options.filter((option) => !option.disabledReason));
  const tabStop = $derived(usable.find((option) => option.value === value) ?? usable[0]);

  function onkeydown(event: KeyboardEvent) {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const at = usable.findIndex((option) => option.value === (event.currentTarget as HTMLElement).dataset.value);
    const next = usable[(at + step + usable.length) % usable.length];
    onchange(next.value);
    (event.currentTarget as HTMLElement).parentElement
      ?.querySelector<HTMLElement>(`[data-value="${CSS.escape(next.value)}"]`)?.focus();
  }
</script>

<div class="pp-set-row__opts" role="radiogroup" aria-label={label}>
  {#each options as option (option.value)}
    <button class="pp-chip" role="radio" data-value={option.value} aria-checked={option.value === value}
      aria-disabled={option.disabledReason ? 'true' : undefined} title={option.disabledReason}
      tabindex={option === tabStop ? 0 : -1} {onkeydown} onclick={() => !option.disabledReason && onchange(option.value)}>
      {#if option.value === value}<Icon name="check" />{:else if option.icon}<Icon name={option.icon} solid={option.solidIcon} />{/if}
      {#if option.swatch}<span class="pp-chip__swatch" style:--swatch={option.swatch}></span>{/if}
      {option.label}
    </button>
  {/each}
  {@render after?.()}
</div>
