import { inject } from '@angular/core';
import { patchState, signalStore, withMethods, withState } from '@ngrx/signals';
import { AppFailure } from '../../core/errors/app-failure';
import type { DashboardSummary } from '../../core/ipc/bindings/DashboardSummary';
import { CoreApi } from '../../core/ipc/core-api';

interface DashboardState {
  summary: DashboardSummary | null;
  failure: AppFailure | null;
}

/** Relu à chaque ouverture de l'écran. L'ancienne valeur reste affichée pendant la lecture. */
export const DashboardStore = signalStore(
  { providedIn: 'root' },
  withState<DashboardState>({ summary: null, failure: null }),
  withMethods((store, api = inject(CoreApi)) => ({
    async load(): Promise<void> {
      try {
        patchState(store, { summary: await api.dashboard(), failure: null });
      } catch (cause) {
        patchState(store, { failure: AppFailure.from(cause) });
      }
    },
  })),
);
