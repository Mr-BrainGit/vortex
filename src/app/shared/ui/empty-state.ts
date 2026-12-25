import { Component, input } from '@angular/core';
import type { LucideIcon } from '@lucide/angular';
import { LucideDynamicIcon } from '@lucide/angular';

@Component({
  selector: 'app-empty-state',
  imports: [LucideDynamicIcon],
  host: { class: 'flex flex-col items-center gap-2 px-6 py-10 text-center' },
  template: `
    <svg [lucideIcon]="icon()" [size]="28" [strokeWidth]="1.5" class="mb-1 text-muted"></svg>
    <h2 class="text-[15px] font-semibold">{{ heading() }}</h2>
    <p class="max-w-[46ch] text-muted">{{ text() }}</p>
    <ng-content />
  `,
})
export class EmptyState {
  readonly icon = input.required<LucideIcon>();
  readonly heading = input.required<string>();
  readonly text = input.required<string>();
}
