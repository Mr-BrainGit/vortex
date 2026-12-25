import { Component, computed, inject, input, output, signal } from '@angular/core';
import { MAX_PANES } from '../../core/sessions/layout';
import { Sessions } from '../../core/sessions/sessions';
import { LibraryStore } from '../../core/state/library.store';
import type { Choice } from '../../shared/look';
import { Segmented } from '../../shared/ui/segmented';
import { Sheet } from '../../shared/ui/sheet';
import { ServerChecklist } from './server-checklist';

/** Ouverture de plusieurs serveurs. Rien ne part avant l'accord donné sur cette liste. */
@Component({
  selector: 'app-open-servers-sheet',
  imports: [Segmented, ServerChecklist, Sheet],
  template: `
    <app-sheet
      [heading]="
        name() ? 'Se connecter aux serveurs de « ' + name() + ' »' : 'Se connecter à ces serveurs'
      "
      [primary]="count() > 1 ? 'Se connecter aux ' + count() + ' serveurs' : 'Se connecter'"
      [width]="500"
      [blocked]="!count() || tooMany()"
      (submitted)="open()"
      (closed)="closed.emit()"
    >
      <app-server-checklist
        [rows]="rows()"
        [selected]="selected()"
        (changed)="selected.set($event)"
      />
      <div class="form-row mt-3 border-0!">
        <span>Disposition</span>
        <app-segmented
          label="Disposition"
          [choices]="arrangements"
          [value]="arrangement()"
          (picked)="arrangement.set($event)"
        />
      </div>
      <p class="form-hint">
        @if (tooMany()) {
          Un onglet contient au plus {{ limit }} terminaux.
        } @else {
          Chaque clé d’hôte inconnue vous sera soumise séparément, dans le terminal du serveur.
        }
      </p>
    </app-sheet>
  `,
})
export class OpenServersSheet {
  private readonly library = inject(LibraryStore);
  private readonly sessions = inject(Sessions);

  readonly name = input('');
  readonly ids = input.required<readonly string[]>();
  readonly closed = output();

  protected readonly limit = MAX_PANES;
  protected readonly arrangements: readonly Choice<'tabs' | 'together'>[] = [
    { value: 'tabs', label: 'Un onglet chacun' },
    { value: 'together', label: 'Côte à côte' },
  ];
  protected readonly arrangement = signal<'tabs' | 'together'>('tabs');
  private readonly servers = computed(() =>
    this.ids().flatMap((id) => this.library.serverById().get(id) ?? []),
  );
  protected readonly rows = computed(() =>
    this.servers().map((server) => ({ id: server.connection.id, server })),
  );
  private readonly picked = signal<ReadonlySet<string> | null>(null);
  protected readonly selected = Object.assign(
    computed(() => this.picked() ?? new Set(this.ids())),
    { set: (ids: ReadonlySet<string>) => this.picked.set(ids) },
  );
  protected readonly count = computed(() => this.selected().size);
  protected readonly tooMany = computed(
    () => this.arrangement() === 'together' && this.count() > MAX_PANES,
  );

  protected open(): void {
    const connections = this.servers()
      .map(({ connection }) => connection)
      .filter(({ id }) => this.selected().has(id));
    this.closed.emit();
    this.sessions.open(
      connections,
      this.arrangement() === 'together' ? this.name() || 'Groupe' : null,
    );
  }
}
