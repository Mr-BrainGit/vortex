import { Component, inject, signal } from '@angular/core';
import { CoreApi } from '../../core/ipc/core-api';
import { Button } from '../../shared/ui/button';
import { Copied } from '../../shared/vault/copied';
import { Generator } from '../../shared/vault/generator';

/** Le mot de passe n'est gardé nulle part : quitter l'écran l'oublie. */
@Component({
  selector: 'app-password-tool',
  imports: [Button, Generator],
  host: { class: 'flex max-w-[520px] flex-col gap-4' },
  template: `
    <p
      class="selectable flex min-h-14 items-center justify-center rounded-panel border border-line bg-field px-3 py-2 text-center font-mono break-all"
      aria-live="polite"
    >
      {{ text() }}
    </p>
    <app-generator #generator (generated)="text.set($event)" />
    <div class="flex items-center gap-2">
      <button appButton kind="primary" type="button" [disabled]="!text()" (click)="copy()">
        Copier
      </button>
      <button appButton type="button" (click)="generator.generate()">Un autre</button>
      <p class="ml-2 text-xs text-muted" role="status">
        @if (copied.seconds()) {
          Copié, effacé du presse-papiers dans {{ copied.seconds() }} s.
        }
      </p>
    </div>
  `,
})
export class PasswordTool {
  private readonly api = inject(CoreApi);
  protected readonly text = signal('');
  protected readonly copied = new Copied();

  protected copy(): void {
    void this.copied.run(this.api.copySecretText(this.text()));
  }
}
