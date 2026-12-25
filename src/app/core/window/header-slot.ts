import { Injectable, signal, type TemplateRef } from '@angular/core';

/** Bande placée par le cadre sous l'en-tête de chaque écran : les onglets des sessions, sur Mac. */
@Injectable({ providedIn: 'root' })
export class HeaderSlot {
  readonly template = signal<TemplateRef<unknown> | null>(null);
}
