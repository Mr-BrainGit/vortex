import { Component, input, output } from '@angular/core';
import type { Choice } from '../look';

@Component({
  selector: 'app-segmented',
  host: {
    role: 'radiogroup',
    '[attr.aria-label]': 'label()',
    class: 'inline-flex rounded-control bg-control p-0.5 not-mac:border not-mac:border-line',
  },
  template: `
    @for (choice of choices(); track choice.value) {
      <label
        class="flex h-6 items-center whitespace-nowrap rounded-control px-3 has-checked:bg-accent has-checked:text-on-accent has-focus-visible:outline-2 has-focus-visible:outline-accent-ink"
      >
        <input
          type="radio"
          class="sr-only"
          [name]="label()"
          [value]="choice.value"
          [checked]="value() === choice.value"
          (change)="picked.emit(choice.value)"
        />
        {{ choice.label }}
      </label>
    }
  `,
})
export class Segmented<T extends string> {
  readonly label = input.required<string>();
  readonly choices = input.required<readonly Choice<T>[]>();
  readonly value = input.required<T>();
  readonly picked = output<T>();
}
