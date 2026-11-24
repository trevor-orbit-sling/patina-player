<script lang="ts">
  import { tick } from 'svelte';
  import { goto } from '$app/navigation';
  import { api } from '$lib/api';
  import type { ServerAccount } from '$lib/api';
  import { announcer } from '$lib/announce.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import { servers } from './servers.svelte';

  /*
   * The server block at the top of the sidebar: the server's name, and behind a click a small
   * popover to rename it in place, switch to another saved server, or open Settings > Server.
   *
   * A manual popover in the top layer, like the context menu and for the same reason: it closes on
   * a press outside, Esc, a scroll, a resize or the window losing focus, and gives focus back to
   * the button. It does not animate: it is opened all day (DESIGN.md, Motion).
   */
  const uid = $props.id();
  let button = $state<HTMLButtonElement>();
  let pop = $state<HTMLDivElement>();
  let field = $state<HTMLInputElement>();
  let open = $state(false);
  let renaming = $state(false);
  let name = $state('');
  let busy = $state(false);
  let failure = $state('');
  const active = $derived(servers.active);
  const host = (server: ServerAccount) => { try { return new URL(server.url).host; } catch { return server.url; } };
  const items = () => [...(pop?.querySelectorAll<HTMLButtonElement>('.pp-menu__item') ?? [])];

  async function show() {
    if (!active || !pop || !button) return;
    renaming = false;
    failure = '';
    open = true;
    await tick();
    pop.showPopover();
    const box = button.getBoundingClientRect();
    pop.style.left = `${Math.max(8, Math.min(box.left, innerWidth - pop.offsetWidth - 8))}px`;
    pop.style.top = `${Math.min(box.bottom + 4, innerHeight - pop.offsetHeight - 8)}px`;
    items()[0]?.focus({ preventScroll: true });
  }
  function close(restoreFocus = true) {
    if (!open) return;
    const inside = pop?.contains(document.activeElement) || document.activeElement === document.body;
    if (pop?.matches(':popover-open')) pop.hidePopover();
    open = false;
    renaming = false;
    if (restoreFocus && inside) button?.focus({ preventScroll: true });
  }

  $effect(() => {
    if (!open) return;
    const outside = (event: Event) => { if (!pop?.contains(event.target as Node) && !button?.contains(event.target as Node)) close(false); };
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

  async function startRename() {
    if (!active) return;
    name = active.name;
    failure = '';
    renaming = true;
    await tick();
    field?.focus();
    field?.select();
  }
  async function stopRename() {
    renaming = false;
    failure = '';
    await tick();
    items()[0]?.focus({ preventScroll: true });
  }
  async function rename() {
    if (!active || busy) return;
    busy = true;
    failure = '';
    try {
      const renamed = await api.server.rename(active.id, name);
      await servers.refresh();
      announcer.say(`Server renamed to ${renamed.name}`);
      close();
    } catch (reason) {
      failure = `That name wasn’t saved. ${(reason as { message?: string })?.message ?? ''} Try again.`.replace('  ', ' ');
      field?.focus();
    } finally {
      busy = false;
    }
  }
  async function use(server: ServerAccount) {
    if (server.active || busy) return close();
    busy = true;
    failure = '';
    try {
      await api.server.setActive(server.id);
      await servers.refresh();
      announcer.say(`Now using ${server.name}. Its library is syncing.`);
      close();
    } catch (reason) {
      failure = `Couldn’t switch to ${server.name}. ${(reason as { message?: string })?.message ?? ''}`.trim();
    } finally {
      busy = false;
    }
  }
  function settings() {
    close(false);
    void goto('/settings?section=server');
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      // Ours alone: Esc must not also close whatever is under the popover.
      event.preventDefault();
      event.stopPropagation();
      if (renaming) void stopRename(); else close();
      return;
    }
    if (event.key === 'Tab') {
      // One stop in the window's tab order: Tab walks the popover's own controls and loops.
      const stops = [...(pop?.querySelectorAll<HTMLElement>('input, button:not([aria-disabled="true"])') ?? [])];
      const at = stops.indexOf(document.activeElement as HTMLElement);
      event.preventDefault();
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
      return;
    }
    if (renaming) return;
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: all.length - 1 }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      all[(to + all.length) % all.length]?.focus();
    }
  }
</script>

{#if active}
  <button class="pp-server" bind:this={button} aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? `${uid}-pop` : undefined}
    title="{active.name}: {active.username} at {host(active)}" onclick={() => (open ? close() : show())}>
    <span class="pp-status-dot" aria-hidden="true"></span><span class="pp-server__name">{active.name}</span><Icon name="chevron-down" />
  </button>
{:else}
  <p class="pp-server pp-server--none"><span class="pp-status-dot pp-status-dot--off" aria-hidden="true"></span><span class="pp-server__name">No server</span></p>
{/if}

<!-- svelte-ignore a11y_interactive_supports_focus -- focus goes to the controls inside, never the box -->
<div class="pp-menu pp-app pp-serverpop" id="{uid}-pop" bind:this={pop} popover="manual" role="dialog" aria-label="Server" {onkeydown}>
  {#if open && active}
    <div class="pp-serverpop__head">
      <p class="pp-serverpop__name" title={active.name}>{active.name}</p>
      <p class="pp-serverpop__sub" title="{active.username} at {host(active)}">{active.username} at {host(active)}</p>
    </div>
    {#if renaming}
      <form class="pp-serverpop__form" novalidate onsubmit={(event) => { event.preventDefault(); void rename(); }}>
        <label class="pp-label" for="{uid}-name">Name</label>
        <div class={['pp-field', failure && 'is-invalid']}>
          <input id="{uid}-name" type="text" bind:this={field} bind:value={name} maxlength="80" placeholder={host(active)} autocomplete="off" spellcheck="false"
            aria-describedby="{uid}-help" aria-invalid={failure ? 'true' : undefined} />
        </div>
        <p class="pp-help" id="{uid}-help">{#if failure}<span class="pp-field-msg" role="alert"><Icon name="triangle-alert" /><span>{failure}</span></span>{:else}Leave it empty to use {host(active)}.{/if}</p>
        <div class="pp-form__actions">
          <button type="button" class="pp-btn pp-btn--quiet" onclick={stopRename}>Cancel</button>
          <button type="submit" class={['pp-btn', 'pp-btn--primary', busy && 'is-busy']} aria-disabled={busy ? 'true' : undefined}>Save name</button>
        </div>
      </form>
    {:else}
      <button class="pp-menu__item" onclick={startRename}><Icon name="type" /><span class="pp-menu__label">Rename…</span></button>
      {#if servers.list.length > 1}
        <div class="pp-menu__sep" role="separator"></div>
        <p class="pp-serverpop__label" id="{uid}-switch">Switch server</p>
        <div role="group" aria-labelledby="{uid}-switch">
          {#each servers.list as server (server.id)}
            <button class="pp-menu__item" aria-pressed={server.active} aria-disabled={busy ? 'true' : undefined} title="{server.name}: {server.username} at {host(server)}" onclick={() => use(server)}>
              <Icon name={server.active ? 'check' : 'server'} /><span class="pp-menu__label">{server.name}</span>{#if server.active}<span class="pp-menu__hint">In use</span>{/if}
            </button>
          {/each}
        </div>
        {#if failure}<p class="pp-field-msg pp-serverpop__msg" role="alert"><Icon name="triangle-alert" /><span>{failure}</span></p>{/if}
      {/if}
      <div class="pp-menu__sep" role="separator"></div>
      <button class="pp-menu__item" onclick={settings}><Icon name="settings" /><span class="pp-menu__label">Server settings</span></button>
    {/if}
  {/if}
</div>
