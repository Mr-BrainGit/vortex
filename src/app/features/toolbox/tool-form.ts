import { Component, input, output } from '@angular/core';
import { LucideTriangleAlert } from '@lucide/angular';
import type { AppFailure } from '../../core/errors/app-failure';
import { Button } from '../../shared/ui/button';

/** Saisie d'un outil réseau : ses champs, le bouton qui le lance ou l'arrête, et son erreur. */
@Component({
  selector: 'app-tool-form',
  imports: [Button, LucideTriangleAlert],
  host: { class: 'flex flex-col gap-3', '(keydown.enter)': 'enter($event)' },
  template: `
    <div class="flex flex-wrap items-end gap-3">
      <ng-content />
      @if (busy()) {
        <button appButton type="button" (click)="stopped.emit()">Arrêter</button>
      } @else {
        <button
          appButton
          kind="primary"
          type="button"
          [disabled]="blocked()"
          (click)="started.emit()"
        >
          {{ primary() }}
        </button>
      }
    </div>
    <ng-content select="[more]" />
    @if (failure(); as failure) {
      <div role="alert" class="flex gap-2 rounded-panel border border-line bg-group px-3.5 py-2.5">
        <svg lucideTriangleAlert [size]="16" class="mt-0.5 shrink-0 text-danger"></svg>
        <div class="min-w-0">
          <p>{{ failure.message }}</p>
          @if (failure.action; as action) {
            <p class="text-muted">{{ action }}</p>
          }
          @if (failure.detail; as detail) {
            <p class="selectable font-mono text-xs break-words text-muted">{{ detail }}</p>
          }
        </div>
      </div>
    }
  `,
})
export class ToolForm {
  readonly primary = input.required<string>();
  readonly busy = input(false);
  readonly blocked = input(false);
  readonly failure = input<AppFailure | null>(null);
  readonly started = output();
  readonly stopped = output();

  protected enter(event: Event): void {
    if (!(event.target instanceof HTMLInputElement)) return;
    event.preventDefault();
    if (!this.busy() && !this.blocked()) this.started.emit();
  }
}
