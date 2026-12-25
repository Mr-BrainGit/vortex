import { Component, inject, input, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import { VaultStore } from '../../core/state/vault.store';
import { Sheet } from '../../shared/ui/sheet';
import { VaultGate } from '../../shared/vault/vault-gate';

@Component({
  selector: 'app-key-import-sheet',
  imports: [Sheet, VaultGate],
  template: `
    <app-sheet
      [heading]="file() ? 'Copier « ' + file() + ' » dans le coffre' : 'Importer une clé privée'"
      [primary]="file() ? 'Copier' : 'Choisir le fichier…'"
      [busy]="busy()"
      [blocked]="!vault.unlocked()"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      @if (!vault.unlocked()) {
        <app-vault-gate reason="La clé sera gardée dans votre coffre." />
      } @else {
        @if (encrypted()) {
          <div class="form-group mb-2">
            <div class="form-row">
              <label for="import-passphrase">Phrase secrète de la clé</label>
              <input
                #field
                id="import-passphrase"
                type="password"
                autocomplete="off"
                [value]="passphrase()"
                (input)="passphrase.set(field.value)"
              />
            </div>
          </div>
        }
        <p class="text-muted">
          @if (encrypted()) {
            Laissez ce champ vide si la clé n’en a pas, ou pour la saisir à chaque connexion.
          }
          Le fichier d’origine reste à sa place.
        </p>
      }
    </app-sheet>
  `,
})
export class KeyImportSheet {
  private readonly notices = inject(Notices);
  protected readonly vault = inject(VaultStore);
  readonly file = input.required<string | null>();
  /** La clé a une phrase secrète, ou pourrait en avoir une. */
  readonly encrypted = input.required<boolean>();
  readonly closed = output();
  protected readonly passphrase = signal('');
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  protected async save(): Promise<void> {
    this.busy.set(true);
    this.failure.set(null);
    try {
      const id = await this.vault.apply((api) =>
        api.importSshKey(this.file(), this.passphrase() || null),
      );
      if (id === null) return;
      this.notices.inform(`La clé « ${this.vault.byId().get(id)?.name} » est dans votre coffre.`);
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
