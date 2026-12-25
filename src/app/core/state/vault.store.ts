import { computed, inject } from '@angular/core';
import { patchState, signalStore, withComputed, withMethods, withState } from '@ngrx/signals';
import { Notices } from '../errors/notices';
import type { SecretCategory } from '../ipc/bindings/SecretCategory';
import type { SecretEntry } from '../ipc/bindings/SecretEntry';
import type { VaultStatus } from '../ipc/bindings/VaultStatus';
import { CoreApi } from '../ipc/core-api';

interface VaultState {
  status: VaultStatus | null;
  /** Lisibles même verrouillé : seuls les contenus sont chiffrés. */
  secrets: readonly SecretEntry[];
}

/** Le cœur vérifie lui-même le délai : quelques signaux par minute suffisent. */
const TOUCH_EVERY = 15_000;
const KEYS: readonly SecretCategory[] = ['ssh_key', 'passphrase'];

/** État du coffre et liste des secrets. Aucun contenu n'y est gardé. */
export const VaultStore = signalStore(
  { providedIn: 'root' },
  withState<VaultState>({ status: null, secrets: [] }),
  withComputed(({ status, secrets }) => ({
    exists: computed(() => status()?.exists ?? false),
    unlocked: computed(() => status()?.unlocked ?? false),
    byId: computed(() => new Map(secrets().map((entry) => [entry.id, entry]))),
    /** Ce qui peut répondre à une demande de mot de passe. */
    passwords: computed(() => secrets().filter(({ category }) => !KEYS.includes(category))),
    keys: computed(() => secrets().filter(({ category }) => KEYS.includes(category))),
  })),
  withMethods((store, api = inject(CoreApi), notices = inject(Notices)) => {
    let touched = 0;
    const load = async () => {
      const [status, secrets] = await Promise.all([api.vaultStatus(), api.secrets()]);
      patchState(store, { status, secrets });
    };
    return {
      async load(): Promise<void> {
        await load().catch((cause: unknown) => notices.report(cause));
      },

      /** Relit le coffre après `change`. L'erreur éventuelle revient à l'appelant. */
      async apply<T>(change: (api: CoreApi) => Promise<T>): Promise<T> {
        const result = await change(api);
        await load();
        return result;
      },

      /** L'utilisateur est là : le verrouillage automatique attend. */
      touch(): void {
        if (!store.unlocked() || Date.now() - touched < TOUCH_EVERY) return;
        touched = Date.now();
        api.touchVault().catch(() => undefined);
      },
    };
  }),
);
