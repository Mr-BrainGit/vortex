import { computed, inject } from '@angular/core';
import { patchState, signalStore, withComputed, withMethods, withState } from '@ngrx/signals';
import { AppFailure } from '../errors/app-failure';
import { Notices } from '../errors/notices';
import type { AppBootstrap } from '../ipc/bindings/AppBootstrap';
import type { AppSettings } from '../ipc/bindings/AppSettings';
import type { SettingsPatch } from '../ipc/bindings/SettingsPatch';
import { CoreApi } from '../ipc/core-api';

interface AppState {
  info: Omit<AppBootstrap, 'settings' | 'accent'> | null;
  settings: AppSettings | null;
  accent: string | null;
  failure: AppFailure | null;
}

const initial: AppState = { info: null, settings: null, accent: null, failure: null };

/** État partagé par toute l'application : système, préférences et échec de démarrage. */
export const AppStore = signalStore(
  { providedIn: 'root' },
  withState(initial),
  withComputed(({ info }) => ({
    platform: computed(() => info()?.platform ?? null),
    isMac: computed(() => info()?.platform === 'macos'),
  })),
  withMethods((store, api = inject(CoreApi), notices = inject(Notices)) => ({
    async load(): Promise<void> {
      try {
        const { settings, accent, ...info } = await api.bootstrap();
        patchState(store, { info, settings, accent, failure: null });
      } catch (cause) {
        patchState(store, { failure: AppFailure.from(cause) });
      }
    },

    setAccent(accent: string | null): void {
      patchState(store, { accent });
    },

    /** Applique tout de suite, puis revient en arrière si l'enregistrement échoue. */
    async updateSettings(patch: SettingsPatch): Promise<void> {
      const previous = store.settings();
      if (!previous) return;
      patchState(store, { settings: { ...previous, ...patch } });
      try {
        await api.updateSettings(patch);
      } catch (cause) {
        const current = store.settings() ?? previous;
        const undone = Object.fromEntries(
          Object.keys(patch).map((key) => [key, previous[key as keyof AppSettings]]),
        );
        patchState(store, { settings: { ...current, ...undone } });
        notices.report(cause);
      }
    },
  })),
);
