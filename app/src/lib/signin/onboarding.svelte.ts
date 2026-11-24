/**
 * Where first-run set-up has got to. Saved through SettingsApi after every step, so closing the
 * window half-way resumes at the same step next launch. `null` on disk means an install from before
 * onboarding existed: those users are not walked through it.
 */
import { api } from '$lib/api';

export type OnboardingStep = 'welcome' | 'connect' | 'sync' | 'appearance';
interface Saved { step: OnboardingStep; done: boolean }
const KEY = 'onboarding';

class Onboarding {
  step = $state<OnboardingStep>('welcome');
  done = $state(true);

  /** Returns true when set-up should be shown (again). */
  async load(hasServer: boolean): Promise<boolean> {
    const saved = await api.settings.get<Saved>(KEY).catch(() => null);
    if (!hasServer) {
      // Nothing to resume without a server: connecting comes first, whatever was saved.
      this.done = false;
      this.step = saved?.step === 'connect' ? 'connect' : 'welcome';
      return true;
    }
    this.done = saved ? saved.done : true;
    if (!this.done) this.step = saved!.step === 'appearance' ? 'appearance' : 'sync';
    return !this.done;
  }

  async go(step: OnboardingStep): Promise<void> {
    this.step = step;
    this.done = false;
    await api.settings.set(KEY, { step, done: false } satisfies Saved).catch(() => {});
  }

  async finish(): Promise<void> {
    this.done = true;
    await api.settings.set(KEY, { step: this.step, done: true } satisfies Saved).catch(() => {});
  }
}

export const onboarding = new Onboarding();
