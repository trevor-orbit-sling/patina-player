<script lang="ts">
  import { tick } from 'svelte';
  import { shell } from '$lib/window/shell.svelte';
  import Icon from './Icon.svelte';
  import Kbd from './Kbd.svelte';

  /* The Jump shell (roadmap 1.4). Opens with no animation, takes focus, Esc or a click outside
     closes it and focus goes back to where it was. Search itself arrives with the library sync. */
  let dialog: HTMLDialogElement;
  let value = $state('');
  let pressedBackdrop = false;
  let opener: Element | null = null;

  $effect(() => {
    if (shell.jumpOpen && !dialog.open) {
      value = '';
      opener = document.activeElement;
      dialog.showModal();
    } else if (!shell.jumpOpen && dialog.open) dialog.close();
  });

  /* The page behind is inert while Jump is open, so the dialog's own focus restore finds nothing to
     focus. Put focus back ourselves once the page is live again. */
  async function onclose() {
    shell.jumpOpen = false;
    await tick();
    if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog bind:this={dialog} class="pp-jump pp-app" aria-label="Jump" {onclose}
  onpointerdown={(event) => (pressedBackdrop = event.target === dialog)} onclick={(event) => event.target === dialog && pressedBackdrop && dialog.close()}>
  <label class="visually-hidden" for="pp-jump-input">Jump to an artist, album, track or action</label>
  <div class="pp-jump__input">
    <Icon name="search" size="l" />
    <!-- svelte-ignore a11y_autofocus -->
    <input id="pp-jump-input" type="text" autocomplete="off" autocorrect="off" spellcheck="false" autofocus placeholder="Jump to an artist, album, track or action" bind:value aria-describedby="pp-jump-note" />
    <Kbd keys="Esc" />
  </div>
  <div class="pp-jump__list">
    <div class="pp-jump__empty" id="pp-jump-note">
      <strong>Jump can’t search yet</strong>
      Search needs the synced library, which is still being built. Use the sidebar to browse for now.
    </div>
  </div>
  <div class="pp-jump__foot" aria-hidden="true"><span><Kbd keys="Esc" />Close</span></div>
</dialog>
