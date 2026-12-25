import { Component, DestroyRef, inject, input, signal } from '@angular/core';
import { LucideCheck, LucideCopy } from '@lucide/angular';
import { Notices } from '../../core/errors/notices';
import { Native } from '../../core/window/native';
import { Button } from '../../shared/ui/button';

/** Copie un texte qui n'a rien de confidentiel. */
@Component({
  selector: 'app-copy-button',
  imports: [Button, LucideCheck, LucideCopy],
  template: `
    <button appButton type="button" [disabled]="!text()" (click)="copy()">
      @if (done()) {
        <svg lucideCheck [size]="15"></svg> Copié
      } @else {
        <svg lucideCopy [size]="15"></svg> {{ label() }}
      }
    </button>
  `,
})
export class CopyButton {
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  readonly text = input.required<string>();
  readonly label = input('Copier');
  protected readonly done = signal(false);
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    inject(DestroyRef).onDestroy(() => clearTimeout(this.timer));
  }

  protected async copy(): Promise<void> {
    try {
      await this.native.copy(this.text());
      this.done.set(true);
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.done.set(false), 1500);
    } catch (cause) {
      this.notices.report(cause);
    }
  }
}
