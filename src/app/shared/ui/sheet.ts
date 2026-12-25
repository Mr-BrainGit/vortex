import {
  Component,
  ElementRef,
  afterNextRender,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { LucideTriangleAlert } from '@lucide/angular';
import type { AppFailure } from '../../core/errors/app-failure';
import { Native } from '../../core/window/native';
import { Button } from './button';

/** Feuille modale. L'action principale est à droite sur Mac et Linux, à gauche sous Windows. */
@Component({
  selector: 'app-sheet',
  imports: [Button, LucideTriangleAlert],
  template: `
    <dialog
      #dialog
      class="m-auto max-h-[calc(100vh-48px)] max-w-[calc(100vw-48px)] overflow-hidden rounded-dialog border-0 bg-popover p-0 text-ink outline-none shadow-[0_0_0_1px_var(--edge),0_28px_70px_rgb(0_0_0/0.45)] backdrop:bg-(--shade)"
      [style.width.px]="width()"
      [attr.aria-label]="heading()"
      (cancel)="$event.preventDefault(); cancel()"
    >
      <form class="flex max-h-[calc(100vh-48px)] flex-col" novalidate>
        <h1 class="px-6 pt-5 pb-3 text-[15px] font-bold win:text-xl win:font-semibold">
          {{ heading() }}
        </h1>
        <div class="min-h-0 flex-1 overflow-y-auto px-6 pb-4"><ng-content /></div>
        @if (failure(); as failure) {
          <div role="alert" class="flex gap-2 px-6 pb-3 text-danger">
            <svg lucideTriangleAlert [size]="16" class="mt-0.5 shrink-0"></svg>
            <p>{{ failure.message }} {{ failure.action }}</p>
          </div>
        }
        <div class="flex items-center gap-2 px-6 pt-1 pb-5 win:border-t win:border-line win:pt-5">
          <ng-content select="[sheetStart]" />
          <span class="flex-1 win:hidden"></span>
          <div class="flex gap-2 win:flex-1 win:flex-row-reverse win:*:flex-1">
            <button appButton type="button" (click)="cancel()">Annuler</button>
            <button
              appButton
              kind="primary"
              type="submit"
              [disabled]="busy() || blocked()"
              (click)="submit($event)"
            >
              {{ primary() }}
            </button>
          </div>
        </div>
      </form>
    </dialog>
  `,
})
export class Sheet {
  private readonly native = inject(Native);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');

  readonly heading = input.required<string>();
  readonly primary = input('Enregistrer');
  readonly width = input(520);
  readonly busy = input(false);
  readonly blocked = input(false);
  /** Une saisie non enregistrée n'est abandonnée qu'après confirmation. */
  readonly dirty = input(false);
  readonly failure = input<AppFailure | null>(null);
  readonly submitted = output();
  readonly closed = output();
  private readonly asking = signal(false);

  constructor() {
    afterNextRender(() => {
      const dialog = this.dialog().nativeElement;
      dialog.showModal();
      dialog.querySelector<HTMLInputElement>('input:not([type=radio], [type=checkbox])')?.focus();
    });
  }

  /**
   * Écouté sur le bouton, que la touche Entrée actionne aussi. Aucun formulaire n'est envoyé :
   * la politique de sécurité l'interdit.
   */
  protected submit(event: Event): void {
    event.preventDefault();
    if (!this.busy() && !this.blocked()) this.submitted.emit();
  }

  protected async cancel(): Promise<void> {
    if (this.asking()) return;
    this.asking.set(true);
    const leave =
      !this.dirty() ||
      (await this.native.confirm(
        'Abandonner les modifications ?',
        'Ce que vous avez saisi ne sera pas enregistré.',
        'Abandonner',
      ));
    this.asking.set(false);
    if (leave) this.closed.emit();
  }
}
