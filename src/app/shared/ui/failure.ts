import { Component, input, output } from '@angular/core';
import { LucideTriangleAlert } from '@lucide/angular';
import type { AppFailure } from '../../core/errors/app-failure';
import { Button } from './button';

/** Erreur affichée dans l'écran concerné, avec l'action à mener. */
@Component({
  selector: 'app-failure',
  imports: [Button, LucideTriangleAlert],
  host: { role: 'alert', class: 'flex flex-col items-center gap-2 px-6 py-10 text-center' },
  template: `
    <svg lucideTriangleAlert [size]="28" [strokeWidth]="1.5" class="mb-1 text-danger"></svg>
    <h2 class="text-[15px] font-semibold">{{ failure().message }}</h2>
    @if (failure().action; as action) {
      <p class="max-w-[46ch] text-muted">{{ action }}</p>
    }
    @if (failure().detail; as detail) {
      <p class="selectable font-mono text-xs text-muted">{{ detail }}</p>
    }
    <button appButton type="button" class="mt-2" (click)="retry.emit()">Réessayer</button>
  `,
})
export class Failure {
  readonly failure = input.required<AppFailure>();
  readonly retry = output();
}
