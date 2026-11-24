<script lang="ts">
  import { goto } from '$app/navigation';
  import ServerForm from '$lib/signin/ServerForm.svelte';
  import { servers } from '$lib/signin/servers.svelte';
  import WindowControls from '$lib/window/WindowControls.svelte';
  import { shell } from '$lib/window/shell.svelte';

  /* First run (roadmap 1.1): one centred card, nothing else to look at. The window still needs its
     own bar, because decorations are off. */
  async function saved() {
    await servers.refresh();
    await goto('/', { replaceState: true });
  }
</script>

<svelte:head><title>Welcome · Patina Player</title></svelte:head>

<div class="pp-welcome">
  <header class="pp-welcome__bar" data-tauri-drag-region="deep">
    <WindowControls buttons={shell.buttons.left} /><span></span><WindowControls buttons={shell.buttons.right} />
  </header>
  <main class="pp-welcome__body">
    <div class="pp-card">
      <div>
        <h1 class="pp-card__title">Connect to your music server</h1>
        <p class="pp-card__lede">Patina Player plays the library on your Navidrome or other Subsonic server. Sign in once and it reconnects by itself.</p>
      </div>
      <ServerForm onsaved={saved} />
    </div>
  </main>
</div>
