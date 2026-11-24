<script lang="ts">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';
  import { menu } from './menu.svelte';

  /*
   * The one menu, in the top layer. Arrow keys move, a letter jumps, Esc closes, and focus goes back
   * to whatever opened it.
   *
   * It is a manual popover and closes itself (a press outside, Esc, the window losing focus, a
   * scroll or a resize). The browser's own light dismiss cannot be used: the menu opens on the right
   * button's press with its corner at the pointer, the release then lands just outside its rounded
   * corner, and light dismiss takes that for a click outside and closes the menu the moment it opens.
   */
  let el: HTMLDivElement;
  const items = () => [...el.querySelectorAll<HTMLButtonElement>('.pp-menu__item')];

  function close(restoreFocus = true) {
    const request = menu.request;
    if (!request) return;
    const opener = request.opener;
    const hadFocus = el.contains(document.activeElement) || document.activeElement === document.body;
    if (el.matches(':popover-open')) el.hidePopover();
    menu.request = null;
    if (restoreFocus && hadFocus && opener?.isConnected) opener.focus({ preventScroll: true });
  }

  $effect(() => {
    const request = menu.request;
    if (!request) return;
    void tick().then(() => {
      if (menu.request !== request) return;
      if (!el.matches(':popover-open')) el.showPopover();
      const box = el.getBoundingClientRect();
      el.style.left = `${Math.max(8, Math.min(request.x, innerWidth - box.width - 8))}px`;
      el.style.top = `${Math.max(8, Math.min(request.y, innerHeight - box.height - 8))}px`;
      items()[0]?.focus({ preventScroll: true });
    });
    const outside = (event: Event) => { if (!el.contains(event.target as Node)) close(false); };
    const away = () => close(false);
    addEventListener('pointerdown', outside, true);
    addEventListener('wheel', outside, { capture: true, passive: true });
    addEventListener('blur', away);
    addEventListener('resize', away);
    return () => {
      removeEventListener('pointerdown', outside, true);
      removeEventListener('wheel', outside, true);
      removeEventListener('blur', away);
      removeEventListener('resize', away);
    };
  });

  function onkeydown(event: KeyboardEvent) {
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: all.length - 1 }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      all[(to + all.length) % all.length]?.focus();
    } else if (event.key === 'Escape') {
      // Ours alone: the same key must not also close whatever is under the menu.
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === 'Tab' || event.code === 'Tab') {
      event.preventDefault(); // a menu is one stop; Tab does not walk out of it
    } else if (event.key.length === 1 && !event.ctrlKey && !event.altKey) {
      const from = at + 1;
      const letter = event.key.toLowerCase();
      [...all.slice(from), ...all.slice(0, from)].find((item) => item.textContent?.trim().toLowerCase().startsWith(letter))?.focus();
    }
  }

  function choose(run: () => void) {
    close();
    run();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div bind:this={el} class="pp-menu pp-app" popover="manual" role="menu" aria-label={menu.request?.label ?? 'Actions'} {onkeydown}>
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
