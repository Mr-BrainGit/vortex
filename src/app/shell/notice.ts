import { Component, inject } from '@angular/core';
import { LucideCircleCheck, LucideTriangleAlert, LucideX } from '@lucide/angular';
import { Notices } from '../core/errors/notices';

@Component({
  selector: 'app-notice',
  imports: [LucideCircleCheck, LucideTriangleAlert, LucideX],
  template: `
    <div aria-live="assertive" class="fixed right-4 bottom-4 z-10 w-[min(380px,calc(100vw-32px))]">
      @if (notices.current(); as notice) {
        <div
          class="flex gap-3 rounded-panel bg-popover p-3.5 shadow-[0_0_0_1px_var(--edge),0_12px_36px_rgb(0_0_0/0.35)]"
        >
          @if (notice.tone === 'error') {
            <svg lucideTriangleAlert [size]="18" class="mt-px shrink-0 text-danger"></svg>
          } @else {
            <svg lucideCircleCheck [size]="18" class="mt-px shrink-0 text-ok"></svg>
          }
          <div class="min-w-0 flex-1">
            <p class="font-semibold">{{ notice.message }}</p>
            @if (notice.action) {
              <p class="text-muted">{{ notice.action }}</p>
            }
          </div>
          <button
            type="button"
            class="flex size-6 shrink-0 items-center justify-center rounded-row hover:bg-hover"
            aria-label="Fermer le message"
            (click)="notices.dismiss()"
          >
            <svg lucideX [size]="14"></svg>
          </button>
        </div>
      }
    </div>
  `,
})
export class Notice {
  protected readonly notices = inject(Notices);
}
