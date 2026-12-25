import { Component, inject, input } from '@angular/core';
import { LucideCopy, LucideMinus, LucideSquare, LucideX } from '@lucide/angular';
import { DesktopWindow } from '../core/window/desktop-window';

/** Boutons Réduire, Agrandir et Fermer de Windows, où la barre de titre est dessinée par Vortex. */
@Component({
  selector: 'app-window-controls',
  imports: [LucideCopy, LucideMinus, LucideSquare, LucideX],
  host: { class: 'flex h-full self-start' },
  template: `
    <button
      type="button"
      class="caption hover:bg-hover"
      aria-label="Réduire"
      (click)="window.minimize()"
    >
      <svg lucideMinus [size]="14" [strokeWidth]="1.4"></svg>
    </button>
    <button
      type="button"
      class="caption hover:bg-hover"
      [attr.aria-label]="maximized() ? 'Restaurer' : 'Agrandir'"
      (click)="window.toggleMaximize()"
    >
      @if (maximized()) {
        <svg lucideCopy [size]="12" [strokeWidth]="1.6" class="-scale-x-100"></svg>
      } @else {
        <svg lucideSquare [size]="11" [strokeWidth]="1.8"></svg>
      }
    </button>
    <button type="button" class="caption close" aria-label="Fermer" (click)="window.close()">
      <svg lucideX [size]="15" [strokeWidth]="1.4"></svg>
    </button>
  `,
  styles: `
    .caption {
      display: flex;
      width: 46px;
      height: 100%;
      align-items: center;
      justify-content: center;
    }
    .close:hover {
      background: #c42b1c;
      color: #fff;
    }
  `,
})
export class WindowControls {
  protected readonly window = inject(DesktopWindow);
  readonly maximized = input(false);
}
