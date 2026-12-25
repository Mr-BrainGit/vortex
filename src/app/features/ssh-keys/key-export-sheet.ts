import { Component, inject, input, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import { CoreApi } from '../../core/ipc/core-api';
import { VaultStore } from '../../core/state/vault.store';
import { Sheet } from '../../shared/ui/sheet';
import { VaultGate } from '../../shared/vault/vault-gate';
import { PassphraseFields } from './passphrase-fields';

@Component({
  selector: 'app-key-export-sheet',
  imports: [PassphraseFields, Sheet, VaultGate],
  template: `
    <app-sheet
      [heading]="'Exporter la clé « ' + name() + ' »'"
      primary="Choisir l’emplacement…"
      [busy]="busy()"
      [blocked]="!vault.unlocked() || !fields.valid()"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      @if (!vault.unlocked()) {
        <app-vault-gate class="mb-4" reason="La clé privée est dans votre coffre." />
      }
      <div [hidden]="!vault.unlocked()">
        <p class="mb-3">
          La clé privée sortira du coffre, dans un fichier que vous seul pourrez lire. Qui obtient
          ce fichier peut se connecter à vos serveurs.
        </p>
        <app-passphrase-fields
          #fields
          hint="Conseillée : elle chiffre le fichier. Sans elle, la clé garde sa protection actuelle."
          [(value)]="passphrase"
        />
      </div>
    </app-sheet>
  `,
})
export class KeyExportSheet {
  private readonly api = inject(CoreApi);
  private readonly notices = inject(Notices);
  protected readonly vault = inject(VaultStore);
  readonly id = input.required<string>();
  readonly name = input.required<string>();
  readonly closed = output();
  protected readonly passphrase = signal('');
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  protected async save(): Promise<void> {
    this.busy.set(true);
    this.failure.set(null);
    try {
      if (!(await this.api.exportSshKey(this.id(), this.passphrase() || null))) return;
      this.notices.inform(`La clé « ${this.name()} » est exportée.`);
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
