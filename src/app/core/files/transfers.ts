import { Injectable, inject, signal } from '@angular/core';
import { Subject } from 'rxjs';
import { Notices } from '../errors/notices';
import type { Conflict } from '../ipc/bindings/Conflict';
import type { TransferState } from '../ipc/bindings/TransferState';
import { CoreApi } from '../ipc/core-api';
import type { Pane } from '../sessions/sessions';
import { Editors } from '../state/editors';
import { INITIAL_PACE, measure, type Pace } from './pace';

/** Un panneau de serveur, ou `null` pour cet ordinateur. */
export type Machine = Pane | null;

export interface Transfer {
  readonly state: TransferState;
  readonly source: Machine;
  readonly target: Machine;
  readonly folder: string;
  readonly pace: Pace;
}

const ACTIVE: readonly TransferState['status'][] = ['waiting', 'counting', 'running'];
export const isActive = ({ state }: Transfer) => ACTIVE.includes(state.status);

/** Transferts demandés depuis l'ouverture de Vortex. */
@Injectable({ providedIn: 'root' })
export class Transfers {
  private readonly api = inject(CoreApi);
  private readonly editors = inject(Editors);
  private readonly notices = inject(Notices);

  readonly list = signal<readonly Transfer[]>([]);
  /** Un transfert vient de s'arrêter, quelle qu'en soit l'issue : le dossier d'arrivée a pu changer. */
  readonly finished = new Subject<Transfer>();
  /** Un avancement peut arriver avant la réponse qui donne l'identifiant du transfert. */
  private readonly early = new Map<string, TransferState>();

  constructor() {
    this.api
      .onTransferChanged((state) => this.receive(state))
      .catch((cause: unknown) => this.notices.report(cause));
  }

  /** Lance la copie. Si des noms sont déjà pris, la question est posée avant de commencer. */
  async start(
    source: Machine,
    paths: readonly string[],
    target: Machine,
    folder: string,
    conflict: Conflict | null = null,
  ): Promise<void> {
    if (!paths.length) return;
    try {
      const result = await this.api.startTransfer({
        source: handle(source),
        paths: [...paths],
        target: handle(target),
        folder,
        conflict,
      });
      if (result.kind === 'conflicts') {
        this.editors.open({
          kind: 'file-conflict',
          existing: result.existing,
          resolve: (choice) => void this.start(source, paths, target, folder, choice),
        });
        return;
      }
      const state = this.early.get(result.state.id) ?? result.state;
      this.early.clear();
      const transfer = { state, source, target, folder, pace: INITIAL_PACE };
      this.list.update((list) => [transfer, ...list]);
      if (!isActive(transfer)) this.finished.next(transfer);
    } catch (cause) {
      this.notices.report(cause);
    }
  }

  cancel({ state }: Transfer): void {
    this.api.cancelTransfer(state.id).catch((cause: unknown) => this.notices.report(cause));
  }

  /** Reprend seulement ce qui n'est pas arrivé. */
  retry({ state, source, target }: Transfer): void {
    this.api
      .retryTransfer(state.id, handle(source), handle(target))
      .catch((cause: unknown) => this.notices.report(cause));
  }

  /** Retire les transferts terminés qui remplissent la condition. */
  forget(matches: (transfer: Transfer) => boolean = () => true): void {
    const gone = this.list().filter((item) => !isActive(item) && matches(item));
    if (!gone.length) return;
    this.list.update((list) => list.filter((item) => !gone.includes(item)));
    void this.api.forgetTransfers(gone.map(({ state }) => state.id)).catch(() => undefined);
  }

  /** Transferts en cours depuis ou vers l'un de ces panneaux. */
  involving(paneIds: readonly string[]): Transfer[] {
    return this.list().filter(
      (item) =>
        isActive(item) &&
        [item.source, item.target].some((machine) => machine && paneIds.includes(machine.id)),
    );
  }

  private receive(state: TransferState): void {
    const known = this.list().find((item) => item.state.id === state.id);
    if (!known) {
      this.early.set(state.id, state);
      return;
    }
    const running = known.state.status === 'running' && state.status === 'running';
    const pace = running ? measure(known.pace, state.bytesDone, Date.now()) : INITIAL_PACE;
    const next = { ...known, state, pace };
    this.list.update((list) => list.map((item) => (item === known ? next : item)));
    if (isActive(known) && !isActive(next)) this.finished.next(next);
  }
}

const handle = (machine: Machine) => machine?.session.handle ?? null;
