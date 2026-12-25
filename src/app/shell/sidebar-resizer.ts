import { Component, inject } from '@angular/core';
import { SIDEBAR_MAX, SIDEBAR_MIN, SidebarState } from '../core/state/sidebar-state';

/** Séparateur : glisser, ou flèches gauche et droite au clavier. */
@Component({
  selector: 'app-sidebar-resizer',
  host: {
    role: 'separator',
    tabindex: '0',
    'aria-label': 'Largeur de la barre latérale',
    'aria-orientation': 'vertical',
    'aria-valuemin': `${SIDEBAR_MIN}`,
    'aria-valuemax': `${SIDEBAR_MAX}`,
    '[attr.aria-valuenow]': 'state.width()',
    class: 'absolute inset-y-0 -right-1 z-[1] w-2 touch-none',
    style: 'cursor: col-resize',
    '(pointerdown)': 'start($event)',
    '(pointermove)': 'move($event)',
    '(pointerup)': 'end()',
    '(pointercancel)': 'end()',
    '(keydown.arrowleft)': 'state.commit(state.width() - 8)',
    '(keydown.arrowright)': 'state.commit(state.width() + 8)',
  },
  template: '',
})
export class SidebarResizer {
  protected readonly state = inject(SidebarState);
  private origin: { x: number; width: number } | null = null;

  protected start(event: PointerEvent): void {
    event.preventDefault();
    (event.target as HTMLElement).setPointerCapture(event.pointerId);
    this.origin = { x: event.clientX, width: this.state.width() };
  }

  protected move(event: PointerEvent): void {
    if (this.origin) this.state.preview(this.origin.width + event.clientX - this.origin.x);
  }

  protected end(): void {
    if (!this.origin) return;
    this.origin = null;
    void this.state.commit();
  }
}
