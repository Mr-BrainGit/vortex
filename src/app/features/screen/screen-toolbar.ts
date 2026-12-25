import { Component, computed, inject, input } from '@angular/core';
import {
  LucideClipboardCopy,
  LucideClipboardPaste,
  LucideEye,
  LucideKeyboard,
  LucideScaling,
} from '@lucide/angular';
import type { Pane } from '../../core/sessions/sessions';
import { Button } from '../../shared/ui/button';
import { ScreenViews } from './screen-view';

/** Boutons d'en-tête d'un écran distant. */
@Component({
  selector: 'app-screen-toolbar',
  imports: [
    Button,
    LucideClipboardCopy,
    LucideClipboardPaste,
    LucideEye,
    LucideKeyboard,
    LucideScaling,
  ],
  host: { class: 'flex items-center gap-2' },
  template: `
    @let ready = view().remote() !== null;
    @let active = ready && !view().watching();
    <button
      appButton
      type="button"
      aria-label="Envoyer le presse-papiers"
      title="Envoyer le texte copié ici vers le serveur, pour l’y coller"
      [disabled]="!active"
      (click)="views.give(view())"
    >
      <svg lucideClipboardPaste [size]="16"></svg>
    </button>
    <button
      appButton
      type="button"
      aria-label="Récupérer le texte copié"
      title="Copier ici le dernier texte copié sur le serveur"
      [disabled]="!ready || !view().copied()"
      (click)="views.take(view())"
    >
      <svg lucideClipboardCopy [size]="16"></svg>
    </button>
    <button
      appButton
      type="button"
      aria-label="Envoyer Ctrl+Alt+Suppr"
      title="Envoyer Ctrl+Alt+Suppr"
      [disabled]="!active"
      (click)="ctrlAltDel()"
    >
      <svg lucideKeyboard [size]="16"></svg>
    </button>
    <button
      appButton
      type="button"
      aria-label="Regarder sans agir"
      title="Regarder sans agir : le clavier et la souris n’atteignent plus le serveur"
      [attr.aria-pressed]="view().watching()"
      (click)="view().watching.set(!view().watching())"
    >
      <svg lucideEye [size]="16" [class.text-accent-ink]="view().watching()"></svg>
    </button>
    <button
      appButton
      type="button"
      aria-label="Adapter à la fenêtre"
      title="Adapter l’image à la fenêtre, ou la montrer à sa taille réelle"
      [attr.aria-pressed]="view().fit()"
      (click)="view().fit.set(!view().fit())"
    >
      <svg lucideScaling [size]="16" [class.text-accent-ink]="view().fit()"></svg>
    </button>
  `,
})
export class ScreenToolbar {
  protected readonly views = inject(ScreenViews);
  readonly pane = input.required<Pane>();
  protected readonly view = computed(() => this.views.view(this.pane()));

  protected ctrlAltDel(): void {
    const remote = this.view().remote();
    remote?.ctrlAltDel();
    remote?.focus();
  }
}
