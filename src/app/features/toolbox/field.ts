import { Component, input, model } from '@angular/core';

let next = 0;

/** Champ de texte avec son nom au-dessus. */
@Component({
  selector: 'app-field',
  host: { class: 'flex min-w-0 flex-col gap-1' },
  template: `
    <label class="text-xs text-muted" [for]="id">{{ label() }}</label>
    <input
      #field
      class="form-field w-full"
      autocomplete="off"
      autocapitalize="off"
      autocorrect="off"
      spellcheck="false"
      [class.font-mono]="mono()"
      [id]="id"
      [placeholder]="placeholder()"
      [value]="value()"
      (input)="value.set(field.value)"
    />
  `,
})
export class Field {
  readonly label = input.required<string>();
  readonly value = model.required<string>();
  readonly placeholder = input('');
  readonly mono = input(true);
  protected readonly id = `tool-field-${next++}`;
}

/** Port saisi, ou `null` s'il n'en est pas un. */
export function portOf(text: string): number | null {
  const port = /^\d{1,5}$/.test(text.trim()) ? Number(text) : 0;
  return port >= 1 && port <= 65_535 ? port : null;
}
