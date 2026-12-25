import { Component, computed, input, output, signal } from '@angular/core';
import type { Conflict } from '../../core/ipc/bindings/Conflict';
import type { Existing } from '../../core/ipc/bindings/Existing';
import { Sheet } from '../../shared/ui/sheet';

const SHOWN = 6;
const CHOICES: readonly { value: Conflict; label: string; text: string }[] = [
  {
    value: 'rename',
    label: 'Garder les deux',
    text: 'La copie reçoit un numéro, comme « rapport 2.txt ».',
  },
  {
    value: 'replace',
    label: 'Remplacer',
    text: 'L’ancien contenu est perdu. Dans un dossier, seuls les fichiers de même nom sont remplacés.',
  },
  {
    value: 'skip',
    label: 'Ignorer',
    text: 'Ce qui existe ne change pas. Dans un dossier, seuls les fichiers absents sont copiés.',
  },
];

/** Des noms sont déjà pris à l'arrivée. Rien n'est copié avant ce choix. */
@Component({
  selector: 'app-conflict-sheet',
  imports: [Sheet],
  template: `
    <app-sheet
      [heading]="heading()"
      primary="Continuer"
      [width]="460"
      (submitted)="choose()"
      (closed)="closed.emit()"
    >
      @if (existing().length > 1) {
        <ul class="selectable mt-0 mb-3 max-h-32 list-none overflow-y-auto p-0 text-muted">
          @for (item of shown(); track item.name) {
            <li class="truncate">{{ item.name }}</li>
          }
          @if (existing().length > shown().length) {
            <li>et {{ existing().length - shown().length }} autres</li>
          }
        </ul>
      }
      <div role="radiogroup" aria-label="Que faire ?" class="form-group">
        @for (option of choices; track option.value) {
          <label class="flex gap-3 border-line py-2.5 not-last:border-b">
            <input
              type="radio"
              name="conflict"
              class="mt-0.5"
              [checked]="choice() === option.value"
              (change)="choice.set(option.value)"
            />
            <span>
              <span class="block">{{ option.label }}</span>
              <span class="block text-xs text-muted">{{ option.text }}</span>
            </span>
          </label>
        }
      </div>
    </app-sheet>
  `,
})
export class ConflictSheet {
  readonly existing = input.required<readonly Existing[]>();
  readonly resolve = input.required<(choice: Conflict) => void>();
  readonly closed = output();

  protected readonly choices = CHOICES;
  /** Le choix proposé ne perd rien. */
  protected readonly choice = signal<Conflict>('rename');
  protected readonly shown = computed(() => this.existing().slice(0, SHOWN));
  protected readonly heading = computed(() => {
    const [first, ...others] = this.existing();
    return others.length
      ? `${others.length + 1} éléments existent déjà à cet endroit`
      : `« ${first.name} » existe déjà à cet endroit`;
  });

  protected choose(): void {
    // Fermée d'abord : la suite peut avoir besoin d'une autre feuille.
    this.closed.emit();
    this.resolve()(this.choice());
  }
}
