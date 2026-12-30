import { Component, input, output } from '@angular/core';
import type { Color } from '../../core/ipc/bindings/Color';
import { COLORS, colorClass } from '../look';

/** Pastilles de couleur. La première laisse la couleur par défaut, dont `none` donne le nom. */
@Component({
  selector: 'app-color-picker',
  host: { role: 'radiogroup', class: 'flex items-center gap-0.5' },
  template: `
    <label
      class="flex size-6 items-center justify-center rounded-full has-checked:shadow-[inset_0_0_0_2px_var(--ink)] has-focus-visible:outline-2 has-focus-visible:outline-accent-ink"
      [title]="none()"
    >
      <input
        type="radio"
        class="sr-only"
        [name]="name()"
        [attr.aria-label]="none()"
        [checked]="value() === null"
        (change)="picked.emit(null)"
      />
      <span class="size-3.5 rounded-full border-2 border-dashed border-muted"></span>
    </label>
    @for (choice of colors; track choice.value) {
      <label
        class="flex size-6 items-center justify-center rounded-full has-checked:shadow-[inset_0_0_0_2px_var(--ink)] has-focus-visible:outline-2 has-focus-visible:outline-accent-ink"
        [title]="choice.label"
      >
        <input
          type="radio"
          class="sr-only"
          [name]="name()"
          [attr.aria-label]="choice.label"
          [checked]="value() === choice.value"
          (change)="picked.emit(choice.value)"
        />
        <span class="size-3.5 rounded-full bg-current" [class]="tint(choice.value)"></span>
      </label>
    }
  `,
})
export class ColorPicker {
  readonly name = input.required<string>();
  readonly none = input.required<string>();
  readonly value = input.required<Color | null>();
  readonly picked = output<Color | null>();
  protected readonly colors = COLORS;
  protected readonly tint = colorClass;
}
