<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';
  import { menu } from './menu.svelte';

  /* A native popover: top layer, light dismiss and Esc for free. Arrow keys move, a letter jumps,
     and focus goes back to whatever opened it. */
  let el: HTMLDivElement;
  const items = () => [...el.querySelectorAll<HTMLButtonElement>('.pp-menu__item')];

  $effect(() => {
    const request = menu.request;
    if (!request) return;
    void tick().then(() => {
      el.showPopover();
      const box = el.getBoundingClientRect();
      el.style.left = `${Math.max(8, Math.min(request.x, innerWidth - box.width - 8))}px`;
      el.style.top = `${Math.max(8, Math.min(request.y, innerHeight - box.height - 8))}px`;
      items()[0]?.focus();
    });
  });

  function onkeydown(event: KeyboardEvent) {
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: all.length - 1 }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      all[(to + all.length) % all.length]?.focus();
    } else if (event.key === 'Tab') {
      event.preventDefault(); // a menu is one stop; Tab does not walk out of it
    } else if (event.key.length === 1) {
      all.find((item) => item.textContent?.trim().toLowerCase().startsWith(event.key.toLowerCase()))?.focus();
    }
  }

  function ontoggle(event: ToggleEvent) {
    if (event.newState !== 'closed') return;
    const opener = menu.request?.opener;
    if (opener?.isConnected && (el.contains(document.activeElement) || document.activeElement === document.body)) opener.focus();
    menu.request = null;
  }

  function choose(run: () => void) {
    el.hidePopover();
    run();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div bind:this={el} class="pp-menu pp-app" popover role="menu" aria-label={menu.request?.label ?? 'Actions'} {onkeydown} {ontoggle}>
  {#each menu.request?.items ?? [] as item, i (i)}
    {#if item.separator}
      <div class="pp-menu__sep" role="separator"></div>
    {:else}
      <button class={['pp-menu__item', item.danger && 'pp-menu__item--danger']} role={item.checked === undefined ? 'menuitem' : 'menuitemcheckbox'} aria-checked={item.checked} tabindex="-1" onclick={() => choose(item.run)}>
        <Icon name={item.checked ? 'check' : item.icon} /><span class="pp-menu__label">{item.label}</span>
        {#if item.hint}<span class="pp-menu__hint">{item.hint}</span>{/if}
      </button>
    {/if}
  {/each}
</div>
