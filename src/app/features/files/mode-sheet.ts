import { Component, computed, input, linkedSignal, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Sheet } from '../../shared/ui/sheet';
import { rightsText } from './format';

const WHO = [
  { label: 'Propriétaire', weight: 64 },
  { label: 'Groupe', weight: 8 },
  { label: 'Autres', weight: 1 },
];
const WHAT = [
  { label: 'Lire', bit: 4 },
  { label: 'Écrire', bit: 2 },
  { label: 'Exécuter', bit: 1 },
];

/** Droits Unix, par cases ou en octal. */
@Component({
  selector: 'app-mode-sheet',
  imports: [Sheet],
  template: `
    <app-sheet
      [heading]="'Droits de ' + label()"
      primary="Appliquer"
      [width]="440"
      [busy]="busy()"
      [blocked]="value() === null"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      <table class="form-group w-full text-left">
        <thead>
          <tr class="h-8 text-xs text-muted">
            <td></td>
            @for (what of whats; track what.bit) {
              <th scope="col" class="text-center font-normal">{{ what.label }}</th>
            }
          </tr>
        </thead>
        <tbody>
          @for (who of whos; track who.weight) {
            <tr class="h-8">
              <th scope="row" class="pl-3.5 font-normal">{{ who.label }}</th>
              @for (what of whats; track what.bit) {
                <td class="text-center">
                  <input
                    type="checkbox"
                    [attr.aria-label]="who.label + ', ' + what.label"
                    [checked]="has(what.bit * who.weight)"
                    [disabled]="value() === null"
                    (change)="toggle(what.bit * who.weight)"
                  />
                </td>
              }
            </tr>
          }
        </tbody>
      </table>
      <div class="form-row mt-2 border-0!">
        <label for="octal">En octal</label>
        <span class="flex items-center gap-3">
          <span class="font-mono text-muted">{{ preview() }}</span>
          <input
            #field
            id="octal"
            class="w-20 flex-none! font-mono"
            inputmode="numeric"
            autocomplete="off"
            maxlength="4"
            [value]="octal()"
            (input)="octal.set(field.value)"
          />
        </span>
      </div>
      <p class="form-hint">Le contenu des dossiers n’est pas modifié.</p>
    </app-sheet>
  `,
})
export class ModeSheet {
  readonly label = input.required<string>();
  readonly mode = input.required<number>();
  readonly submit = input.required<(mode: number) => Promise<void>>();
  readonly closed = output();

  protected readonly whos = WHO;
  protected readonly whats = WHAT;
  protected readonly octal = linkedSignal(() => this.mode().toString(8).padStart(3, '0'));
  protected readonly value = computed(() =>
    /^[0-7]{3,4}$/.test(this.octal()) ? parseInt(this.octal(), 8) : null,
  );
  protected readonly preview = computed(() => {
    const value = this.value();
    return value === null ? 'trois ou quatre chiffres, de 0 à 7' : rightsText(value);
  });
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  protected has(bit: number): boolean {
    return ((this.value() ?? 0) & bit) !== 0;
  }

  protected toggle(bit: number): void {
    this.octal.set(((this.value() ?? 0) ^ bit).toString(8).padStart(3, '0'));
  }

  protected async save(): Promise<void> {
    const value = this.value();
    if (value === null) return;
    this.busy.set(true);
    this.failure.set(null);
    try {
      await this.submit()(value);
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
