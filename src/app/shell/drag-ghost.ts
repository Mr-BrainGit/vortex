import { Component, inject } from '@angular/core';
import { DragSession } from '../core/drag/drag-session';

@Component({
  selector: 'app-drag-ghost',
  template: `
    @if (drag.active(); as active) {
      <div
        class="pointer-events-none fixed top-0 left-0 z-20 max-w-60 truncate rounded-row bg-popover px-3 py-1 shadow-[0_0_0_1px_var(--edge),0_6px_18px_rgb(0_0_0/0.3)]"
        [class.opacity-60]="!drag.target()"
        [style.transform]="'translate(' + (active.x + 12) + 'px,' + (active.y + 8) + 'px)'"
      >
        {{ active.label }}
      </div>
    }
  `,
})
export class DragGhost {
  protected readonly drag = inject(DragSession);
}
