import { Component, inject, output, signal } from '@angular/core';
import { CoreApi } from '../../core/ipc/core-api';
import { Button } from '../../shared/ui/button';
import { Sheet } from '../../shared/ui/sheet';
import { Copied } from '../../shared/vault/copied';
import { Generator } from '../../shared/vault/generator';

@Component({
  selector: 'app-generator-sheet',
  imports: [Button, Generator, Sheet],
  template: `
    <app-sheet
      heading="Générer un mot de passe"
      primary="Copier"
      [blocked]="!text()"
      (submitted)="copy()"
      (closed)="closed.emit()"
    >
      <p
        class="selectable mb-4 flex min-h-14 items-center justify-center rounded-panel border border-line bg-field px-3 py-2 text-center font-mono break-all"
        aria-live="polite"
      >
        {{ text() }}
      </p>
      <app-generator #generator (generated)="text.set($event)" />
      <p class="form-hint" role="status">
        @if (copied.seconds()) {
          Copié, effacé du presse-papiers dans {{ copied.seconds() }} s.
        } @else {
          Tiré au hasard par votre système, sur cet ordinateur.
        }
      </p>
      <button sheetStart appButton type="button" (click)="generator.generate()">Un autre</button>
    </app-sheet>
  `,
})
export class GeneratorSheet {
  private readonly api = inject(CoreApi);
  readonly closed = output();
  protected readonly text = signal('');
  protected readonly copied = new Copied();

  protected copy(): void {
    void this.copied.run(this.api.copySecretText(this.text()));
  }
}
