import { Component, inject } from '@angular/core';
import { LucideKeySquare } from '@lucide/angular';
import { Editors } from '../../core/state/editors';
import { Button } from '../../shared/ui/button';
import { EmptyState } from '../../shared/ui/empty-state';

@Component({
  selector: 'app-key-tool',
  imports: [Button, EmptyState],
  template: `
    <app-empty-state
      [icon]="icon"
      heading="Créer une clé SSH"
      text="La clé privée est créée sur cet ordinateur et va directement dans votre coffre, chiffrée. Sa partie publique s’installe ensuite sur vos serveurs, depuis l’écran « Clés SSH »."
    >
      <button
        appButton
        kind="primary"
        type="button"
        class="mt-3"
        (click)="editors.open({ kind: 'ssh-key' })"
      >
        Créer une clé…
      </button>
    </app-empty-state>
  `,
})
export class KeyTool {
  protected readonly editors = inject(Editors);
  protected readonly icon = LucideKeySquare;
}
