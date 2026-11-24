<script lang="ts" module>
  export interface Segment<V> {
    value: V;
    label: string;
    /** A second, smaller line: "Recommended", "Not set up". */
    note?: string;
    /** Why this one cannot be chosen. Read out with the option; show it nearby as well. */
    disabledReason?: string;
  }
</script>

<script lang="ts" generics="V extends string | number">
  /*
   * A segmented control (ui-craft S3.14): a radio group of equal-width segments, arrow keys move
   * and select, one tab stop, and one thumb that slides under the chosen segment with `transform`.
   * The thumb slides for a pointer and is simply there for the keyboard (DESIGN.md, Motion).
   */
  let { label, options, value, onchange, disabled = false, size = 'm', describedby }: {
    label: string; options: Segment<V>[]; value: V | null; onchange: (value: V) => void;
    /** The whole row is off: nothing in it takes focus. Say why next to it. */
    disabled?: boolean; size?: 'm' | 'l'; describedby?: string;
  } = $props();

  const usable = $derived(disabled ? [] : options.filter((option) => !option.disabledReason));
  const at = $derived(options.findIndex((option) => option.value === value));
  const tabStop = $derived(usable.find((option) => option.value === value) ?? usable[0]);
  let instant = $state(true);

  function onkeydown(event: KeyboardEvent) {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (!step || !usable.length) return;
    event.preventDefault();
    const from = usable.findIndex((option) => String(option.value) === (event.currentTarget as HTMLElement).dataset.value);
    const next = usable[(from + step + usable.length) % usable.length];
    instant = true;
    onchange(next.value);
    (event.currentTarget as HTMLElement).parentElement?.querySelector<HTMLElement>(`[data-value="${CSS.escape(String(next.value))}"]`)?.focus();
  }
  function choose(event: MouseEvent, option: Segment<V>) {
    if (disabled || option.disabledReason) return;
    instant = event.detail === 0;
    onchange(option.value);
  }
</script>

<div class={['seg', `seg--${size}`, instant && 'is-instant']} role="radiogroup" aria-label={label} aria-disabled={disabled ? 'true' : undefined}
  aria-describedby={describedby} style:--n={options.length} style:--at={Math.max(0, at)}>
  {#if at >= 0}<span class="seg__thumb" aria-hidden="true"></span>{/if}
  {#each options as option (option.value)}
    <button type="button" class="seg__opt" role="radio" data-value={option.value} aria-checked={option.value === value}
      aria-disabled={disabled || option.disabledReason ? 'true' : undefined} title={option.disabledReason}
      tabindex={option === tabStop ? 0 : -1} {onkeydown} onclick={(event) => choose(event, option)}>
      <span class="seg__label">{option.label}</span>
      {#if option.note}<span class="seg__note">{option.note}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .seg {
    position: relative; display: grid; grid-template-columns: repeat(var(--n), minmax(0, 1fr)); padding: 2px;
    border-radius: var(--pp-radius-s); background: var(--md-sys-color-surface-container-highest);
  }
  .seg__thumb {
    position: absolute; inset-block: 2px; inset-inline-start: 2px; inline-size: calc((100% - 4px) / var(--n));
    border-radius: calc(var(--pp-radius-s) - 2px); background: var(--md-sys-color-surface);
    box-shadow: 0 0 0 1px var(--md-sys-color-outline-variant);
    transform: translateX(calc(var(--at) * 100%));
    transition: transform var(--pp-dur-pop) var(--pp-ease-out);
  }
  .seg.is-instant .seg__thumb { transition: none; }
  @media (prefers-reduced-motion: reduce) { .seg__thumb { transition: none; } }
  .seg__opt {
    position: relative; display: grid; align-content: center; justify-items: center; min-block-size: 28px; min-inline-size: 0; padding-inline: var(--pp-space-1);
    border-radius: calc(var(--pp-radius-s) - 2px); color: var(--md-sys-color-on-surface-variant);
    font-size: var(--pp-text-s); font-weight: 550; font-variant-numeric: tabular-nums; text-align: center;
  }
  .seg--l .seg__opt { min-block-size: 44px; }
  .seg__opt:hover { color: var(--md-sys-color-on-surface); }
  .seg__opt[aria-checked="true"] { color: var(--md-sys-color-on-surface); font-weight: 650; }
  .seg__opt[aria-disabled="true"] { color: var(--pp-ink-disabled); }
  .seg[aria-disabled="true"] .seg__thumb { opacity: 0.5; }
  .seg__label, .seg__note { max-inline-size: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .seg__note { font-size: var(--pp-text-xs); font-weight: 400; }
</style>
