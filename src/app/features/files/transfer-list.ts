import { Component, computed, inject, input } from '@angular/core';
import { Notices } from '../../core/errors/notices';
import { remaining } from '../../core/files/pace';
import { Transfers, isActive, type Transfer } from '../../core/files/transfers';
import { CoreApi } from '../../core/ipc/core-api';
import type { Pane } from '../../core/sessions/sessions';
import { Button } from '../../shared/ui/button';
import { machineName } from './files-view';
import { durationText, sizeText } from './format';

const count = (n: number, one: string, many = one) => (n ? [`${n} ${n > 1 ? many : one}`] : []);

/** Transferts d'un panneau, du plus récent au plus ancien. */
@Component({
  selector: 'app-transfer-list',
  imports: [Button],
  host: { class: 'flex max-h-[38%] shrink-0 flex-col border-t border-line' },
  template: `
    <div class="flex items-center gap-2.5 px-4 pt-2.5 pb-1">
      <h2 class="font-semibold">Transferts</h2>
      <span class="flex-1 truncate text-xs text-muted" role="status">{{ summary() }}</span>
      @if (hasFinished()) {
        <button
          type="button"
          class="rounded-row px-1.5 text-xs text-accent-ink hover:bg-hover"
          (click)="transfers.forget(mine)"
        >
          Effacer les terminés
        </button>
      }
    </div>
    <ul class="m-0 min-h-0 list-none overflow-y-auto overscroll-contain px-4 pb-2">
      @for (row of rows(); track row.transfer.state.id) {
        <li class="flex min-h-9 items-center gap-3.5">
          <div class="min-w-24 flex-[0_1_200px]">
            <p class="truncate" [title]="row.name">{{ row.name }}</p>
          </div>
          <span class="min-w-0 flex-[0_1_170px] truncate text-xs text-muted">{{ row.route }}</span>
          <div
            role="progressbar"
            class="h-[5px] min-w-10 flex-1 overflow-hidden rounded-full bg-line"
            [attr.aria-label]="'Avancement de ' + row.name"
            [attr.aria-valuenow]="row.percent"
          >
            <div
              class="h-full rounded-full transition-[width] duration-150"
              [class]="row.bar"
              [style.width.%]="row.percent"
            ></div>
          </div>
          <span
            class="min-w-0 flex-[0_1_230px] truncate text-right text-xs"
            [class]="row.failed ? 'text-danger' : 'text-muted'"
            [title]="row.hint"
            >{{ row.text }}</span
          >
          <button appButton type="button" class="w-24" (click)="act(row.transfer)">
            {{ row.action }}
          </button>
        </li>
      }
    </ul>
  `,
})
export class TransferList {
  protected readonly transfers = inject(Transfers);
  private readonly api = inject(CoreApi);
  private readonly notices = inject(Notices);
  readonly pane = input.required<Pane>();

  protected readonly mine = ({ source, target }: Transfer) =>
    source?.id === this.pane().id || target?.id === this.pane().id;
  private readonly shown = computed(() => this.transfers.list().filter(this.mine));
  protected readonly hasFinished = computed(() => this.shown().some((item) => !isActive(item)));

  protected readonly summary = computed(() => {
    const statuses = this.shown().map((item) =>
      isActive(item) && item.state.status !== 'waiting' ? 'running' : item.state.status,
    );
    const of = (status: string) => statuses.filter((item) => item === status).length;
    return [
      ...count(of('running'), 'en cours'),
      ...count(of('waiting'), 'en attente'),
      ...count(of('failed'), 'en erreur'),
      ...count(of('cancelled'), 'annulé', 'annulés'),
      ...count(of('done'), 'terminé', 'terminés'),
    ].join(', ');
  });

  protected readonly rows = computed(() =>
    this.shown().map((transfer) => {
      const { state, source, target } = transfer;
      const more = state.items - 1;
      const done = state.status === 'done';
      const failed = state.status === 'failed';
      const ratio = state.bytesTotal
        ? state.bytesDone / state.bytesTotal
        : state.filesTotal
          ? state.filesDone / state.filesTotal
          : 0;
      return {
        transfer,
        failed,
        name: more > 0 ? `${state.name} et ${more} autre${more > 1 ? 's' : ''}` : state.name,
        route: `${capital(machineName(source))} vers ${machineName(target)}`,
        percent: done ? 100 : Math.min(100, Math.round(ratio * 100)),
        bar: done ? 'bg-ok' : failed ? 'bg-danger' : 'bg-accent',
        text: this.text(transfer),
        hint: [
          state.error?.message,
          state.error?.action,
          state.failures.length ? `En échec : ${state.failures.join(', ')}` : '',
        ]
          .filter(Boolean)
          .join('\n'),
        action: isActive(transfer)
          ? 'Annuler'
          : !done
            ? 'Réessayer'
            : target
              ? 'Effacer'
              : 'Afficher',
      };
    }),
  );

  protected act(transfer: Transfer): void {
    const { state, target, folder } = transfer;
    if (isActive(transfer)) this.transfers.cancel(transfer);
    else if (state.status !== 'done') this.transfers.retry(transfer);
    else if (target) this.transfers.forget((item) => item.state.id === state.id);
    else this.api.revealLocal(folder).catch((cause: unknown) => this.notices.report(cause));
  }

  private text({ state, pace }: Transfer): string {
    const files = `${state.filesDone} fichier${state.filesDone > 1 ? 's' : ''}`;
    switch (state.status) {
      case 'waiting':
        return 'En attente';
      case 'counting':
        return 'Préparation…';
      case 'running': {
        const left = remaining(pace, state.bytesTotal - state.bytesDone);
        const amount = `${sizeText(state.bytesDone)} sur ${sizeText(state.bytesTotal)}`;
        return left === null ? amount : `${amount}, ${durationText(left)}`;
      }
      case 'cancelled':
        return 'Annulé';
      case 'failed':
        return state.failed > 1
          ? `${state.failed} éléments en échec`
          : (state.error?.message ?? 'Échec');
      case 'done': {
        const skipped = state.skipped
          ? `, ${state.skipped} ignoré${state.skipped > 1 ? 's' : ''}`
          : '';
        return state.filesTotal > 1 || skipped
          ? `Terminé, ${files}${skipped}`
          : `Terminé, ${sizeText(state.bytesTotal)}`;
      }
    }
  }
}

const capital = (text: string) => (text === 'cet ordinateur' ? 'Cet ordinateur' : text);
