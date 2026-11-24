<script lang="ts">
  import { api } from '$lib/api';
  import ChipGroup from '$lib/components/ChipGroup.svelte';
  import Segmented, { type Segment } from '$lib/components/Segmented.svelte';
  import type { ProgressStyle } from '$lib/api';
  import { appPrefs } from './appPrefs.svelte';
  import { spectrum } from '$lib/components/spectrum.svelte';
  import type { Option } from '$lib/components/chips';
  import Cover from '$lib/components/Cover.svelte';
  import Icon from '$lib/components/Icon.svelte';
  import Wave from '$lib/components/Wave.svelte';
  import { query } from '$lib/query.svelte';
  import { theme } from '$lib/theme/theme.svelte';
  import type {
    ColourSource, ContrastCheck, ContrastLevel, FontChoice, NowPlayingSource, Palette, SpecVersion, ThemeMode, ThemeSettings,
  } from '$lib/theme/types';

  /* Settings > Appearance: the same controls, in the same order, as Symfonium's "Theme, font and
     colors". Every control sends the whole settings document to Rust; the page (and the window
     around it) is the preview. */
  const s = $derived(theme.settings);
  const set = (change: Partial<ThemeSettings>) => void theme.set(change);
  const noOmarchy = 'No active Omarchy theme found.';

  const modes: Option<ThemeMode>[] = [
    { value: 'system-light-dark', label: 'System light/dark', icon: 'monitor' },
    { value: 'light', label: 'Light', icon: 'sun' },
    { value: 'dark', label: 'Dark', icon: 'moon' },
    { value: 'black', label: 'Black', icon: 'moon', solidIcon: true },
    { value: 'system-light-black', label: 'System light/black', icon: 'monitor' },
  ];
  const sources = $derived<Option<ColourSource>[]>([
    { value: 'system', label: 'System accent', icon: 'monitor', disabledReason: theme.payload?.systemAccent ? undefined : 'Your desktop does not report an accent colour' },
    { value: 'omarchy', label: 'Omarchy theme', icon: 'palette', disabledReason: theme.payload?.omarchyAvailable ? undefined : noOmarchy },
    { value: 'custom', label: 'Custom colour', icon: 'pipette' },
    { value: 'theme', label: 'Custom theme', icon: 'palette', disabledReason: 'Importing theme files arrives with styles (v0.2)' },
  ]);
  const seedNames: Record<string, string> = { verdigris: 'Verdigris', rose: 'Rose', amber: 'Amber', cobalt: 'Cobalt', violet: 'Violet' };
  const seeds = $derived.by<Option<string>[]>(() => {
    const presets = (theme.payload?.presets ?? []).map((preset) => ({ value: preset.colour, label: seedNames[preset.id] ?? preset.id, swatch: preset.colour }));
    const seed = s?.seed ?? '';
    return presets.some((preset) => preset.value === seed) || !seed ? presets : [...presets, { value: seed, label: `Picked ${seed}`, swatch: seed }];
  });
  const palettes: Option<Palette>[] = [
    ['tonal-spot', 'TonalSpot'], ['neutral', 'Neutral'], ['vibrant', 'Vibrant'], ['expressive', 'Expressive'], ['rainbow', 'Rainbow'],
    ['fruit-salad', 'FruitSalad'], ['monochrome', 'Monochrome'], ['fidelity', 'Fidelity'], ['content', 'Content'],
  ].map(([value, label]) => ({ value: value as Palette, label }));
  const specs: Option<SpecVersion>[] = [{ value: '2021', label: '2021' }, { value: '2025', label: '2025' }];
  const contrasts: Option<ContrastLevel>[] = [
    { value: 'very-low', label: 'Very low' }, { value: 'low', label: 'Low' }, { value: 'default', label: 'Default' },
    { value: 'high', label: 'High' }, { value: 'very-high', label: 'Very high' },
  ];
  const nowPlaying: Option<NowPlayingSource>[] = [
    { value: 'disabled', label: 'Disabled' }, { value: 'material', label: 'Material' }, { value: 'theme-mode', label: 'Theme mode colour' },
    { value: 'dominant', label: 'Dominant colour' }, { value: 'vibrant', label: 'Vibrant colour' },
  ];
  const fonts: { value: FontChoice; label: string }[] = [
    { value: 'system', label: 'System default' },
    { value: 'inter', label: 'Inter' }, { value: 'roboto-flex', label: 'Roboto Flex' },
    { value: 'open-sans', label: 'Open Sans' }, { value: 'lato', label: 'Lato' },
    { value: 'montserrat', label: 'Montserrat' }, { value: 'poppins', label: 'Poppins' },
    { value: 'source-sans-3', label: 'Source Sans 3' }, { value: 'noto-sans', label: 'Noto Sans' },
    { value: 'ibm-plex-sans', label: 'IBM Plex Sans' }, { value: 'manrope', label: 'Manrope' },
    { value: 'dm-sans', label: 'DM Sans' }, { value: 'work-sans', label: 'Work Sans' },
    { value: 'nunito', label: 'Nunito' }, { value: 'figtree', label: 'Figtree' },
    { value: 'outfit', label: 'Outfit' }, { value: 'plus-jakarta-sans', label: 'Plus Jakarta Sans' },
    { value: 'lexend', label: 'Lexend' }, { value: 'lora', label: 'Lora' },
    { value: 'merriweather', label: 'Merriweather' }, { value: 'jetbrains-mono', label: 'JetBrains Mono' },
    { value: 'mono', label: 'Monospace (system)' },
  ];
  const checkLabels: Record<ContrastCheck['id'], string> = {
    text: 'Text on surface', 'secondary-text': 'Secondary text on panels', 'primary-label': 'Primary button label',
    'selected-text': 'Selected row text', accent: 'Accent and focus ring', outline: 'Chip outline',
  };
  const swatches = [
    ['primary', 'on-primary'], ['secondary', 'on-secondary'], ['tertiary', 'on-tertiary'], ['primary-container', 'on-primary-container'],
    ['secondary-container', 'on-secondary-container'], ['tertiary-container', 'on-tertiary-container'], ['surface', 'on-surface'],
    ['surface-container', 'on-surface'], ['surface-container-highest', 'on-surface-variant'], ['error', 'on-error'],
  ];

  const sample = query(() => api.library.albums({ limit: 3 }));
  let picker = $state<HTMLInputElement>();
  const failing = $derived((theme.payload?.checks ?? []).filter((check) => !check.pass).length);

  /* Progress bar style lives with the app preferences, not the theme: the player reads it to decide
     whether to analyse tracks at all. */
  void appPrefs.load();
  const progressStyles: Segment<ProgressStyle>[] = [{ value: 'waveform', label: 'Waveform' }, { value: 'bar', label: 'Bar' }];
</script>

{#snippet row(icon: string, label: string, help: string)}
  <Icon name={icon} />
  <div><div class="pp-set-row__label">{label}</div>{#if help}<div class="pp-set-row__help">{help}</div>{/if}</div>
{/snippet}

{#if theme.error}
  <div class="pp-banner error" role="alert"><Icon name="triangle-alert" /><span class="pp-banner__text">{theme.error}</span></div>
{/if}

{#if s && theme.payload}
  <div class="pp-settings">
    <div>
      <section class="pp-set-group" aria-labelledby="set-theme">
        <div class="pp-set-group__head">
          <h2 class="pp-set-group__title" id="set-theme">Theme and colours</h2>
          <button class="pp-btn pp-btn--quiet" onclick={() => set({ mode: 'system-light-dark', source: 'custom', seed: theme.payload!.presets[0].colour, palette: 'tonal-spot', spec: '2021', contrast: 'default' })}>Restore defaults</button>
        </div>
        <div class="pp-set-row">{@render row('moon', 'Theme mode', '')}<span></span>
          <ChipGroup label="Theme mode" options={modes} value={s.mode} onchange={(mode) => set({ mode })} /></div>
        <div class="pp-set-row">{@render row('paint-roller', 'Default colour source', 'Used when nothing is playing, or when now playing colours are off.')}<span></span>
          <ChipGroup label="Default colour source" options={sources} value={s.source} onchange={(source) => set({ source })} />
          {#if !theme.payload.omarchyAvailable}
            <p class="pp-set-row__help pp-set-row__opts" role="status">{noOmarchy}{s.source === 'omarchy' ? ' Using the Verdigris seed.' : ''}</p>
          {/if}
        </div>
        <div class="pp-set-row">{@render row('pipette', 'Seed colour', 'Choosing one switches the source to Custom colour.')}<span></span>
          <ChipGroup label="Seed colour" options={seeds} value={s.source === 'custom' ? s.seed : null} onchange={(seed) => set({ seed, source: 'custom' })}>
            {#snippet after()}
              <button class="pp-btn" onclick={() => picker?.click()}><Icon name="pipette" />Pick…</button>
              <input bind:this={picker} class="visually-hidden" type="color" tabindex="-1" aria-label="Pick a seed colour" value={s.seed}
                onchange={(event) => set({ seed: event.currentTarget.value, source: 'custom' })} />
            {/snippet}
          </ChipGroup></div>
        <div class="pp-set-row">{@render row('palette', 'Palette style', '')}<span></span>
          <ChipGroup label="Palette style" options={palettes} value={s.palette} onchange={(palette) => set({ palette })} /></div>
        <div class="pp-set-row">{@render row('layers', 'Colour spec version', '')}<span></span>
          <ChipGroup label="Colour spec version" options={specs} value={s.spec} onchange={(spec) => set({ spec })} /></div>
        <div class="pp-set-row">{@render row('contrast', 'Contrast', '')}<span></span>
          <ChipGroup label="Contrast" options={contrasts} value={s.contrast} onchange={(contrast) => set({ contrast })} /></div>
      </section>

      <section class="pp-set-group" aria-labelledby="set-np">
        <div class="pp-set-group__head">
          <h2 class="pp-set-group__title" id="set-np">Now playing colours</h2>
          <button class="pp-btn pp-btn--quiet" onclick={() => set({ nowPlaying: 'material', ignoreSurfaces: false, instant: false })}>Restore defaults</button>
        </div>
        <div class="pp-set-row">{@render row('image', 'Now playing colour source', 'Take the colours from the cover of the playing track.')}<span></span>
          <ChipGroup label="Now playing colour source" options={nowPlaying} value={s.nowPlaying} onchange={(value) => set({ nowPlaying: value })} /></div>
        <div class="pp-set-row">{@render row('layers', 'Ignore background and surfaces', 'Keep backgrounds steady. Only accents follow the cover.')}
          <button class="pp-switch" role="switch" aria-checked={s.ignoreSurfaces} aria-label="Ignore background and surfaces" onclick={() => set({ ignoreSurfaces: !s.ignoreSurfaces })}></button></div>
        <div class="pp-set-row">{@render row('zap', 'Instant colour updates', 'Skip the cross-fade when colours change.')}
          <button class="pp-switch" role="switch" aria-checked={s.instant} aria-label="Instant colour updates" onclick={() => set({ instant: !s.instant })}></button></div>
      </section>

      {#if appPrefs.value}
        {@const bars = appPrefs.value}
        <section class="pp-set-group" aria-labelledby="set-progress">
          <div class="pp-set-group__head">
            <h2 class="pp-set-group__title" id="set-progress">Progress bar style</h2>
            <button class="pp-btn pp-btn--quiet" onclick={() => appPrefs.set({ progressTransport: 'waveform', progressNowPlaying: 'waveform' })}>Restore defaults</button>
          </div>
          <div class="pp-set-row">{@render row('audio-lines', 'Transport bar', 'The bar along the bottom of the window, and the mini-player.')}<span></span>
            <div class="progress-style"><Segmented label="Transport bar progress style" options={progressStyles} value={bars.progressTransport} onchange={(progressTransport) => appPrefs.set({ progressTransport })} /></div></div>
          <div class="pp-set-row">{@render row('disc-3', 'Now Playing', 'The large view of the playing track.')}<span></span>
            <div class="progress-style"><Segmented label="Now Playing progress style" options={progressStyles} value={bars.progressNowPlaying} onchange={(progressNowPlaying) => appPrefs.set({ progressNowPlaying })} /></div></div>
          <p class="pp-set-row__help pp-set-group__msg">Both seek the same way. {bars.progressTransport === 'bar' && bars.progressNowPlaying === 'bar' ? 'With both set to Bar, tracks are no longer analysed for a waveform.' : 'Set both to Bar and tracks are not analysed for a waveform at all.'}</p>
          {#if appPrefs.error}<p class="pp-field-msg pp-set-group__msg" role="alert"><Icon name="triangle-alert" /><span>{appPrefs.error}</span></p>{/if}
        </section>
      {/if}

      <section class="pp-set-group" aria-labelledby="set-spectrum">
        <div class="pp-set-group__head">
          <h2 class="pp-set-group__title" id="set-spectrum">Now Playing spectrum</h2>
          <button class="pp-btn pp-btn--quiet" onclick={() => spectrum.reset()}>Restore defaults</button>
        </div>
        <div class="pp-set-row pp-set-row--switch">{@render row('audio-lines', 'Spectrum', 'Bars that move with the music, under the controls in Now Playing. They show what you hear, after volume matching.')}
          <button class="pp-switch" role="switch" aria-checked={spectrum.on} aria-label="Spectrum" aria-describedby={spectrum.reducedMotion ? 'set-spectrum-why' : undefined} onclick={() => spectrum.set(!spectrum.on)}></button></div>
        {#if spectrum.reducedMotion}<p class="pp-set-row__help pp-set-group__msg" id="set-spectrum-why">{spectrum.choice === null ? 'Off because your desktop asks for reduced motion. Turn it on here if you want it anyway.' : 'Your desktop asks for reduced motion; this choice overrides that for the spectrum only.'}</p>{/if}
      </section>

      <section class="pp-set-group" aria-labelledby="set-shape">
        <div class="pp-set-group__head">
          <h2 class="pp-set-group__title" id="set-shape">Shape and type</h2>
          <button class="pp-btn pp-btn--quiet" onclick={() => set({ radius: 1, font: 'system' })}>Restore defaults</button>
        </div>
        <div class="pp-set-row">{@render row('radius', 'Corner radius', 'Square to round. Scales every corner together.')}
          <input class="pp-slider" type="range" min="0" max="2" step="0.25" value={s.radius} aria-label="Corner radius" aria-valuetext="{s.radius} times"
            style:--pp-fill="{(s.radius / 2) * 100}%" oninput={(event) => set({ radius: Number(event.currentTarget.value) })} /></div>
        <div class="pp-set-row">{@render row('type', 'Font', 'System default follows your desktop font.')}
          <select class="pp-select" aria-label="Font" value={s.font} onchange={(event) => set({ font: event.currentTarget.value as FontChoice })}>
            {#each fonts as font (font.value)}<option value={font.value}>{font.label}</option>{/each}
          </select></div>
        <p class="font-sample" aria-live="polite" style:font-family="var(--pp-font-{s.font})">Aa Bb Cc · 0123456789 · Now playing</p>
      </section>
    </div>

    <aside class="pp-preview" aria-label="Live preview">
      <h2 class="pp-preview__title">Live preview</h2>
      <div class="pp-mini" aria-hidden="true">
        <div class="pp-mini__side"><span class="pp-mini__nav"></span><span class="pp-mini__nav is-current"></span><span class="pp-mini__nav"></span><span class="pp-mini__nav"></span></div>
        <div class="pp-mini__main">
          <div class="pp-mini__tiles">{#each sample.data?.items ?? [] as album (album.id)}<Cover coverId={album.coverId} />{/each}</div>
          <div class="pp-cluster"><span class="pp-btn pp-btn--primary">Play</span><span class="pp-btn pp-btn--tonal">Queue</span><span class="pp-chip is-on">Chip</span></div>
        </div>
        <div class="pp-mini__bar"><span class="pp-play"><Icon name="play" solid /></span><Wave trackId="preview" positionSecs={38} durationSecs={100} decorative /></div>
      </div>
      <h2 class="pp-preview__title">Selected theme colours</h2>
      <p class="source">{theme.payload.fromCover ? 'From the playing cover' : 'From the default colour source'} · seed {theme.payload.seed}</p>
      <div class="pp-swatches" role="img" aria-label="The scheme's main colours">
        {#each swatches as [bg, fg] (bg)}<span class="pp-swatch" title={bg} style:--bg="var(--md-sys-color-{bg})" style:--fg="var(--md-sys-color-{fg})"></span>{/each}
      </div>
      <h2 class="pp-preview__title">Contrast check</h2>
      <div class="pp-checks">
        {#each theme.payload.checks as check (check.id)}
          <div class="pp-check">
            <span>{checkLabels[check.id]}</span><span class="pp-check__ratio">{check.ratio.toFixed(1)}:1</span>
            <span class={['pp-check__badge', !check.pass && 'is-fail']}><Icon name={check.pass ? 'check' : 'triangle-alert'} />{check.pass ? (check.minimum === 3 ? '3:1' : 'AA') : 'Fails'}</span>
          </div>
        {/each}
      </div>
      <p class="source" role="status">{failing ? `${failing} of 6 pairs fall below WCAG AA with these settings. Raise the contrast to fix them.` : 'All six pairs meet WCAG AA.'}</p>
    </aside>
  </div>
{/if}

<style>
  .progress-style { inline-size: 200px; max-inline-size: 100%; }
  .error { margin-block-end: var(--pp-space-4); }
  .source { font-size: var(--pp-text-s); color: var(--md-sys-color-on-surface-variant); }
  .font-sample { margin: 0 0 var(--pp-space-4) var(--pp-space-8); color: var(--md-sys-color-on-surface-variant); font-size: var(--pp-text-m); font-variant-numeric: tabular-nums; }
</style>
