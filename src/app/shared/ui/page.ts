import { NgTemplateOutlet } from '@angular/common';
import { Component, inject, input } from '@angular/core';
import { HeaderSlot } from '../../core/window/header-slot';

/** En-tête commun : il sert aussi de zone de déplacement de la fenêtre sur Mac. */
@Component({
  selector: 'app-page',
  imports: [NgTemplateOutlet],
  host: { class: 'flex h-full min-h-0 flex-col' },
  template: `
    <header
      data-tauri-drag-region
      class="flex h-(--header-h) shrink-0 items-center gap-2 pr-3 pl-(--header-inset,20px)"
      [class]="slot.template() || fixed() ? '' : 'border-b border-line'"
    >
      <div class="pointer-events-none min-w-0 flex-1">
        <h1 class="truncate text-[20px] leading-tight font-semibold mac:text-[15px] mac:font-bold">
          {{ heading() }}
        </h1>
        @if (subtitle(); as text) {
          <p class="truncate text-xs text-muted">{{ text }}</p>
        }
      </div>
      <ng-content select="[pageActions]" />
    </header>
    <ng-container [ngTemplateOutlet]="slot.template()" />
    <div
      class="min-h-0 flex-1"
      [class]="fixed() ? 'overflow-hidden' : 'overflow-y-auto overscroll-contain'"
    >
      <ng-content />
    </div>
  `,
})
export class Page {
  protected readonly slot = inject(HeaderSlot);
  readonly heading = input.required<string>();
  readonly subtitle = input('');
  /** Le contenu gère lui-même sa place et son défilement. */
  readonly fixed = input(false);
}
