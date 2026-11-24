/**
 * Whether the live spectrum is shown (plan section 4). On by default; off by default when the
 * desktop asks for reduced motion, because it moves by itself. A choice made by hand wins either way.
 */
import { prefs } from '$lib/prefs.svelte';

class SpectrumSetting {
  #reduce = matchMedia('(prefers-reduced-motion: reduce)');
  reducedMotion = $state(this.#reduce.matches);
  constructor() {
    this.#reduce.addEventListener('change', (event) => { this.reducedMotion = event.matches; });
  }
  /** The saved choice, or `null` when none has been made. */
  get choice(): boolean | null { return prefs.get<{ on: boolean | null }>('spectrum', { on: null }).on; }
  get on(): boolean { return this.choice ?? !this.reducedMotion; }
  set(on: boolean) { prefs.set('spectrum', { on }); }
  reset() { prefs.set('spectrum', { on: null }); }
}

export const spectrum = new SpectrumSetting();
