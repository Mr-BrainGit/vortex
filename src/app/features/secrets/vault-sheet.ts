import { Component, computed, inject, input, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import { CoreApi } from '../../core/ipc/core-api';
import type { VaultTask } from '../../core/state/editors';
import { VaultStore } from '../../core/state/vault.store';
import { Button } from '../../shared/ui/button';
import { Sheet } from '../../shared/ui/sheet';
import { Copied } from '../../shared/vault/copied';

interface Field {
  readonly key: 'current' | 'password' | 'again';
  readonly label: string;
}

const CURRENT: Field = { key: 'current', label: 'Mot de passe maître' };
const TASKS: Readonly<
  Record<
    VaultTask,
    { heading: string; primary: string; text: string; fields: readonly Field[]; done?: string }
  >
> = {
  password: {
    heading: 'Changer le mot de passe maître',
    primary: 'Changer',
    text: 'Vos secrets ne changent pas. Une clé de secours déjà créée reste valable.',
    fields: [
      { key: 'current', label: 'Mot de passe actuel' },
      { key: 'password', label: 'Nouveau mot de passe' },
      { key: 'again', label: 'Confirmation' },
    ],
  },
  recovery: {
    heading: 'Clé de secours',
    primary: 'Créer la clé',
    text: 'Elle ouvre le coffre si vous oubliez votre mot de passe maître. Notez-la sur papier et rangez-la en lieu sûr : elle ne sera montrée qu’une fois, et toute personne qui la trouve peut ouvrir le coffre.',
    fields: [CURRENT],
  },
  export: {
    heading: 'Exporter le coffre',
    primary: 'Exporter…',
    text: 'Le fichier est chiffré avec un mot de passe à part, à donner à la personne ou à la machine qui l’importera. L’historique et les liens avec vos connexions n’en font pas partie.',
    fields: [
      CURRENT,
      { key: 'password', label: 'Mot de passe du fichier' },
      { key: 'again', label: 'Confirmation' },
    ],
  },
  import: {
    heading: 'Importer un coffre',
    primary: 'Choisir le fichier…',
    text: 'Les secrets d’un export Vortex s’ajoutent aux vôtres. Ceux que vous avez déjà à l’identique sont laissés de côté.',
    fields: [{ key: 'password', label: 'Mot de passe du fichier' }],
  },
};

/** Opérations sur le coffre entier. Chacune redemande un mot de passe, même coffre ouvert. */
@Component({
  selector: 'app-vault-sheet',
  imports: [Button, Sheet],
  template: `
    @if (recovery(); as code) {
      <app-sheet
        heading="Votre clé de secours"
        primary="Je l’ai notée"
        (submitted)="closed.emit()"
        (closed)="closed.emit()"
      >
        <p class="mb-3">Elle ne sera plus jamais affichée. La précédente ne fonctionne plus.</p>
        <p
          class="selectable rounded-panel border border-line bg-field px-3 py-4 text-center font-mono text-[1.15em]"
        >
          {{ code }}
        </p>
        <p class="form-hint" role="status">
          @if (copied.seconds()) {
            Copiée, effacée du presse-papiers dans {{ copied.seconds() }} s.
          }
        </p>
        <button sheetStart appButton type="button" (click)="copy(code)">Copier</button>
      </app-sheet>
    } @else {
      <app-sheet
        [heading]="about().heading"
        [primary]="busy() ? 'Un instant…' : about().primary"
        [busy]="busy()"
        [blocked]="blocked()"
        [failure]="failure()"
        (submitted)="run()"
        (closed)="closed.emit()"
      >
        <p class="mb-4 text-muted">{{ about().text }}</p>
        <div class="form-group">
          @for (field of about().fields; track field.key) {
            <div class="form-row">
              <label [for]="'vault-' + field.key">{{ field.label }}</label>
              <input
                #text
                type="password"
                autocomplete="off"
                class="font-mono"
                [id]="'vault-' + field.key"
                [value]="values()[field.key]"
                (input)="set(field.key, text.value)"
              />
            </div>
          }
        </div>
        @if (confirms()) {
          <p class="form-hint" aria-live="polite">{{ hint() }}</p>
        }
      </app-sheet>
    }
  `,
})
export class VaultSheet {
  private readonly api = inject(CoreApi);
  private readonly vault = inject(VaultStore);
  private readonly notices = inject(Notices);

  readonly task = input.required<VaultTask>();
  readonly closed = output();

  protected readonly about = computed(() => TASKS[this.task()]);
  protected readonly values = signal({ current: '', password: '', again: '' });
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly recovery = signal<string | null>(null);
  protected readonly copied = new Copied();
  protected readonly confirms = computed(() =>
    this.about().fields.some(({ key }) => key === 'again'),
  );
  protected readonly hint = computed(() => {
    const { password, again } = this.values();
    if (again && again !== password) return 'Les deux saisies diffèrent.';
    return '12 caractères au moins.';
  });
  protected readonly blocked = computed(() => {
    const values = this.values();
    if (this.about().fields.some(({ key }) => !values[key])) return true;
    return (
      this.confirms() && ([...values.password].length < 12 || values.password !== values.again)
    );
  });

  protected set(key: Field['key'], value: string): void {
    this.values.update((values) => ({ ...values, [key]: value }));
    this.failure.set(null);
  }

  protected copy(code: string): void {
    void this.copied.run(this.api.copySecretText(code));
  }

  protected async run(): Promise<void> {
    const { current, password } = this.values();
    this.busy.set(true);
    this.failure.set(null);
    try {
      if (await this.perform(current, password)) this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }

  /** `false` laisse la feuille ouverte. */
  private async perform(current: string, password: string): Promise<boolean> {
    switch (this.task()) {
      case 'password':
        await this.api.changeVaultPassword(current, password);
        this.notices.inform('Mot de passe maître changé.');
        return true;
      case 'recovery':
        this.recovery.set(await this.vault.apply((api) => api.createRecovery(current)));
        return false;
      case 'export': {
        const count = await this.api.exportVault(current, password);
        if (count === null) return false;
        this.notices.inform(`Coffre exporté : ${plural(count)}.`);
        return true;
      }
      case 'import': {
        const count = await this.vault.apply((api) => api.importVault(password));
        if (count === null) return false;
        this.notices.inform(
          count ? `${plural(count)} en plus.` : 'Tous ces secrets y étaient déjà.',
        );
        return true;
      }
    }
  }
}

const plural = (count: number) => `${count} secret${count > 1 ? 's' : ''}`;
