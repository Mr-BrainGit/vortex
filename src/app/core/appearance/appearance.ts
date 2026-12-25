import { DOCUMENT, Injectable, computed, effect, inject, signal } from '@angular/core';
import { Notices } from '../errors/notices';
import { AppStore } from '../state/app.store';
import { DesktopWindow } from '../window/desktop-window';
import { accentTokens } from './color';

/** Applique au document la plateforme, le thème et l'accent du système. */
@Injectable({ providedIn: 'root' })
export class Appearance {
  private readonly store = inject(AppStore);
  private readonly window = inject(DesktopWindow);
  private readonly notices = inject(Notices);
  private readonly root = inject(DOCUMENT).documentElement;
  private readonly systemDark = signal(false);

  readonly theme = computed(() => {
    const preference = this.store.settings()?.theme ?? 'system';
    return preference === 'system' ? (this.systemDark() ? 'dark' : 'light') : preference;
  });

  constructor() {
    const query = matchMedia('(prefers-color-scheme: dark)');
    this.systemDark.set(query.matches);
    query.addEventListener('change', (event) => this.systemDark.set(event.matches));

    effect(() => {
      const preference = this.store.settings()?.theme;
      if (!preference) return;
      this.window
        .setTheme(preference === 'system' ? null : preference)
        .catch((cause: unknown) => this.notices.report(cause));
    });

    effect(() => {
      this.root.dataset['platform'] = this.store.platform() ?? 'linux';
      this.root.dataset['theme'] = this.theme();
      this.applyAccent(this.store.accent());
    });
  }

  private applyAccent(accent: string | null): void {
    const style = this.root.style;
    const names = ['--accent', '--on-accent', '--accent-ink'];
    names.forEach((name) => style.removeProperty(name));
    if (!accent) return;
    const floor = getComputedStyle(this.root).getPropertyValue('--accent-floor').trim();
    const tokens = accentTokens(accent, floor);
    if (!tokens) return;
    [tokens.accent, tokens.onAccent, tokens.accentInk].forEach((value, i) =>
      style.setProperty(names[i], value),
    );
  }
}
