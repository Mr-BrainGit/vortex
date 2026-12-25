import { Component, computed, input, output } from '@angular/core';
import type { Choice } from '../look';

/** Liste déroulante du système. `none` ajoute un premier choix qui vaut `null`. */
@Component({
  selector: 'app-select',
  host: { class: 'contents' },
  template: `
    <select [id]="fieldId()" (change)="pick($event)">
      @if (none(); as label) {
        <option value="" [selected]="value() === null">{{ label }}</option>
      }
      @for (choice of choices(); track choice.value; let i = $index) {
        <option [value]="i" [selected]="i === index()">{{ choice.label }}</option>
      }
    </select>
  `,
})
export class Select<T> {
  readonly fieldId = input.required<string>();
  readonly choices = input.required<readonly Choice<T>[]>();
  readonly value = input.required<T | null>();
  readonly none = input('');
  readonly picked = output<T | null>();

  protected readonly index = computed(() =>
    this.choices().findIndex((choice) => choice.value === this.value()),
  );

  protected pick(event: Event): void {
    const { value } = event.target as HTMLSelectElement;
    this.picked.emit(value === '' ? null : this.choices()[Number(value)].value);
  }
}
