import { Component, inject, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { KeyKind } from '../../core/ipc/bindings/KeyKind';
import { VaultStore } from '../../core/state/vault.store';
import type { Choice } from '../../shared/look';
import { Segmented } from '../../shared/ui/segmented';
import { Sheet } from '../../shared/ui/sheet';
import { VaultGate } from '../../shared/vault/vault-gate';
import { PassphraseFields } from './passphrase-fields';

const TEXTS: Readonly<Record<KeyKind, string>> = {
  ed25519: 'Le meilleur choix : sûre, courte et rapide. Acceptée par OpenSSH depuis 2014.',
  ecdsa_p256: 'Pour un serveur qui refuse Ed25519, par exemple par conformité.',
  rsa4096: 'Pour un équipement ancien. Sa création prend plusieurs secondes.',
};

@Component({
  selector: 'app-key-sheet',
  imports: [PassphraseFields, Segmented, Sheet, VaultGate],
  template: `
    <app-sheet
      heading="Nouvelle clé SSH"
      [primary]="busy() ? 'Création…' : 'Créer'"
      [busy]="busy()"
      [blocked]="!vault.unlocked() || !name().trim() || !fields.valid()"
      [failure]="failure()"
      (submitted)="create()"
      (closed)="closed.emit()"
    >
      @if (!vault.unlocked()) {
        <app-vault-gate class="mb-4" reason="La clé privée sera gardée dans votre coffre." />
      }
      <div [hidden]="!vault.unlocked()">
        <div class="mb-3 flex justify-center win:justify-start">
          <app-segmented
            label="Type de clé"
            [choices]="kinds"
            [value]="kind()"
            (picked)="kind.set($event)"
          />
        </div>
        <p class="form-hint mt-0! mb-3! text-center win:text-left">{{ texts[kind()] }}</p>
        <div class="form-group mb-4">
          <div class="form-row">
            <label for="key-name">Nom</label>
            <input
              #field
              id="key-name"
              autocomplete="off"
              spellcheck="false"
              placeholder="Mac de bureau"
              [value]="name()"
              (input)="name.set(field.value)"
            />
          </div>
        </div>
        <app-passphrase-fields
          #fields
          hint="Le coffre chiffre déjà la clé et retiendra cette phrase. Elle sert surtout si vous exportez la clé."
          [(value)]="passphrase"
        />
      </div>
    </app-sheet>
  `,
})
export class KeySheet {
  private readonly notices = inject(Notices);
  protected readonly vault = inject(VaultStore);
  readonly closed = output();
  protected readonly texts = TEXTS;
  protected readonly kinds: readonly Choice<KeyKind>[] = [
    { value: 'ed25519', label: 'Ed25519' },
    { value: 'ecdsa_p256', label: 'ECDSA P-256' },
    { value: 'rsa4096', label: 'RSA 4096' },
  ];
  protected readonly kind = signal<KeyKind>('ed25519');
  protected readonly name = signal('');
  protected readonly passphrase = signal('');
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  protected async create(): Promise<void> {
    const name = this.name().trim();
    this.busy.set(true);
    this.failure.set(null);
    try {
      await this.vault.apply((api) =>
        api.generateSshKey(name, this.kind(), this.passphrase() || null),
      );
      this.notices.inform(
        `La clé « ${name} » est dans votre coffre.`,
        'Installez-la sur vos serveurs depuis l’écran « Clés SSH ».',
      );
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
