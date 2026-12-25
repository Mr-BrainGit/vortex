import { Component, computed, inject, input } from '@angular/core';
import {
  LucideColumns2,
  LucideDownload,
  LucideFolderPlus,
  LucideTerminal,
  LucideTrash2,
  LucideUpload,
} from '@lucide/angular';
import { Sessions, type Pane } from '../../core/sessions/sessions';
import { Button } from '../../shared/ui/button';
import { FileActions } from './files-view';

/** Boutons d'en-tête d'un onglet de fichiers. */
@Component({
  selector: 'app-files-toolbar',
  imports: [
    Button,
    LucideColumns2,
    LucideDownload,
    LucideFolderPlus,
    LucideTerminal,
    LucideTrash2,
    LucideUpload,
  ],
  host: { class: 'flex items-center gap-2' },
  template: `
    @let ready = pane().session.status() === 'connected';
    @let selected = view().right.selected().length > 0;
    <button
      appButton
      type="button"
      aria-label="Envoyer"
      title="Envoyer la sélection de gauche, ou des fichiers à choisir"
      [disabled]="!ready"
      (click)="actions.send(view())"
    >
      <svg lucideUpload [size]="16"></svg
      ><span class="hidden not-mac:min-[1080px]:inline">Envoyer</span>
    </button>
    <button
      appButton
      type="button"
      aria-label="Télécharger"
      title="Télécharger la sélection de droite"
      [disabled]="!ready || !selected"
      (click)="actions.copy(view(), view().right)"
    >
      <svg lucideDownload [size]="16"></svg
      ><span class="hidden not-mac:min-[1080px]:inline">Télécharger</span>
    </button>
    <button
      appButton
      type="button"
      aria-label="Nouveau dossier sur le serveur"
      title="Nouveau dossier sur le serveur"
      [disabled]="!ready"
      (click)="actions.create(view().right, true)"
    >
      <svg lucideFolderPlus [size]="16"></svg>
    </button>
    <button
      appButton
      type="button"
      aria-label="Supprimer du serveur"
      title="Supprimer du serveur"
      [disabled]="!ready || !selected"
      (click)="actions.remove(view().right)"
    >
      <svg lucideTrash2 [size]="16"></svg>
    </button>
    <button
      appButton
      type="button"
      [attr.aria-pressed]="view().twoPanels()"
      aria-label="Deux panneaux"
      [title]="view().twoPanels() ? 'Masquer le panneau de gauche' : 'Afficher deux panneaux'"
      (click)="view().twoPanels.set(!view().twoPanels())"
    >
      <svg lucideColumns2 [size]="16"></svg>
    </button>
    @if (pane().server().connection.protocol === 'ssh') {
      <button
        appButton
        type="button"
        aria-label="Ouvrir un terminal"
        title="Ouvrir un terminal sur ce serveur"
        (click)="sessions.openTerminal(pane())"
      >
        <svg lucideTerminal [size]="16"></svg>
      </button>
    }
  `,
})
export class FilesToolbar {
  protected readonly actions = inject(FileActions);
  protected readonly sessions = inject(Sessions);
  readonly pane = input.required<Pane>();
  protected readonly view = computed(() => this.actions.view(this.pane()));
}
