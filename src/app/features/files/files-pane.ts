import {
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  untracked,
  type OnInit,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { Transfers } from '../../core/files/transfers';
import { Sessions, type Pane } from '../../core/sessions/sessions';
import { PaneFrame } from '../../shared/session/pane-frame';
import { FileActions } from './files-view';
import { FilePanel } from './file-panel';
import { TransferList } from './transfer-list';

/** Les fichiers d'un serveur, à côté de ceux de cet ordinateur ou d'un autre serveur. */
@Component({
  selector: 'app-files-pane',
  imports: [FilePanel, PaneFrame, TransferList],
  host: {
    class: 'flex min-h-0 flex-col overflow-hidden bg-surface',
    '(focusin)': 'sessions.focus(pane().id)',
    '(pointerdown)': 'sessions.focus(pane().id)',
  },
  template: `
    <app-pane-frame [pane]="pane()" [visible]="visible()" [focused]="focused()">
      <div class="flex min-h-0 flex-1 border-t border-line">
        @if (view().twoPanels()) {
          <app-file-panel side="left" class="border-r border-line" [view]="view()" />
        }
        <app-file-panel side="right" [view]="view()" />
      </div>
      @if (busy()) {
        <app-transfer-list [pane]="pane()" />
      }
    </app-pane-frame>
  `,
})
export class FilesPane implements OnInit {
  protected readonly sessions = inject(Sessions);
  private readonly actions = inject(FileActions);
  private readonly transfers = inject(Transfers);

  readonly pane = input.required<Pane>();
  readonly visible = input.required<boolean>();
  readonly focused = input.required<boolean>();
  protected readonly view = computed(() => this.actions.view(this.pane()));
  protected readonly busy = computed(() =>
    this.transfers
      .list()
      .some(({ source, target }) => source === this.pane() || target === this.pane()),
  );

  constructor() {
    // Après une reconnexion, on retrouve le dossier où l'on était.
    effect(() => {
      if (this.pane().session.status() !== 'connected') return;
      untracked(() => void this.view().right.refresh());
    });
    // Le serveur montré à gauche a été fermé ailleurs.
    effect(() => {
      const { left } = this.view();
      const machine = left.machine();
      if (machine && !this.sessions.panes().has(machine.id)) untracked(() => left.use(null));
    });
    this.transfers.finished.pipe(takeUntilDestroyed()).subscribe(({ target, folder }) => {
      for (const browser of [this.view().left, this.view().right]) {
        const same = browser.machine()?.connectionId === target?.connectionId;
        const path = browser.listing()?.path;
        if (same && path === folder) void browser.refresh();
      }
    });
    inject(DestroyRef).onDestroy(() => this.actions.forget(this.pane()));
  }

  ngOnInit(): void {
    void this.view().left.open(null);
  }
}
