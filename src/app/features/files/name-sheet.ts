import { Component, computed, input, linkedSignal, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Sheet } from '../../shared/ui/sheet';

/** Nom d'un nouvel élément, ou nouveau nom d'un élément. */
@Component({
  selector: 'app-name-sheet',
  imports: [Sheet],
  template: `
    <app-sheet
      [heading]="heading()"
      [primary]="primary()"
      [width]="420"
      [busy]="busy()"
      [blocked]="!!problem() || name() === value()"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      <label class="flex flex-col gap-1">
        Nom
        <input
          #field
          class="form-field w-full"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          maxlength="255"
          [value]="name()"
          (focus)="selectStem(field)"
          (input)="name.set(field.value)"
        />
      </label>
      @if (name() && problem(); as text) {
        <p class="form-hint" role="alert">{{ text }}</p>
      }
    </app-sheet>
  `,
})
export class NameSheet {
  readonly heading = input.required<string>();
  readonly primary = input.required<string>();
  readonly value = input.required<string>();
  readonly submit = input.required<(name: string) => Promise<void>>();
  readonly closed = output();

  protected readonly name = linkedSignal(() => this.value());
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly problem = computed(() => {
    const name = this.name();
    if (!name.trim()) return 'Saisissez un nom.';
    if (name === '.' || name === '..') return 'Ce nom est réservé.';
    return name.includes('/') ? 'Un nom ne contient pas de barre oblique.' : null;
  });

  /** Comme dans le Finder, l'extension reste hors de la sélection. */
  protected selectStem(field: HTMLInputElement): void {
    const dot = field.value.lastIndexOf('.');
    field.setSelectionRange(0, dot > 0 ? dot : field.value.length);
  }

  protected async save(): Promise<void> {
    this.busy.set(true);
    this.failure.set(null);
    try {
      await this.submit()(this.name());
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
