import { Component, inject, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import type { SavedLayout } from '../../core/ipc/bindings/SavedLayout';
import type { Workspace } from '../../core/ipc/bindings/Workspace';
import { CoreApi } from '../../core/ipc/core-api';
import { Sessions } from '../../core/sessions/sessions';
import { Native } from '../../core/window/native';
import { Button } from '../../shared/ui/button';
import { Sheet } from '../../shared/ui/sheet';

const count = (layout: SavedLayout): number =>
  layout.kind === 'pane' ? 1 : count(layout.first) + count(layout.second);

/** Espaces de travail : enregistrer les onglets ouverts, puis les retrouver. */
@Component({
  selector: 'app-workspaces-sheet',
  imports: [Button, Sheet],
  template: `
    <app-sheet
      heading="Espaces de travail"
      primary="Enregistrer"
      [width]="520"
      [busy]="busy()"
      [blocked]="!name().trim() || !sessions.tabs().length"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      @if (workspaces(); as list) {
        @if (list.length) {
          <ul class="form-group m-0 mb-4 list-none">
            @for (workspace of list; track workspace.id) {
              <li class="form-row">
                <span class="min-w-0">
                  <span class="block truncate">{{ workspace.name }}</span>
                  <span class="block text-xs text-muted">{{ summary(workspace) }}</span>
                </span>
                <span class="flex shrink-0 gap-2 py-1.5">
                  <button
                    appButton
                    type="button"
                    [attr.aria-label]="'Supprimer ' + workspace.name"
                    (click)="remove(workspace)"
                  >
                    Supprimer
                  </button>
                  <button
                    appButton
                    type="button"
                    [disabled]="!workspace.tabs.length"
                    [attr.aria-label]="'Ouvrir ' + workspace.name"
                    (click)="open(workspace)"
                  >
                    Ouvrir
                  </button>
                </span>
              </li>
            }
          </ul>
        } @else {
          <p class="mb-4 text-muted">
            Un espace de travail garde vos onglets et leur disposition, pour les rouvrir ensemble.
          </p>
        }
      }
      <label class="flex flex-col gap-1">
        Enregistrer les onglets ouverts sous le nom
        <input
          #field
          class="form-field w-full"
          autocomplete="off"
          spellcheck="false"
          maxlength="120"
          [disabled]="!sessions.tabs().length"
          [placeholder]="sessions.tabs().length ? 'Kubernetes' : 'Aucun onglet n’est ouvert'"
          [value]="name()"
          (input)="name.set(field.value)"
        />
      </label>
      <p class="form-hint">
        Le contenu des terminaux n’est jamais enregistré. Un nom déjà utilisé est remplacé après
        confirmation.
      </p>
    </app-sheet>
  `,
})
export class WorkspacesSheet {
  private readonly api = inject(CoreApi);
  private readonly native = inject(Native);
  protected readonly sessions = inject(Sessions);
  readonly closed = output();

  protected readonly workspaces = signal<readonly Workspace[] | null>(null);
  protected readonly name = signal('');
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  constructor() {
    void this.run(() => this.load());
  }

  protected summary({ tabs }: Workspace): string {
    const terminals = tabs.reduce((sum, tab) => sum + count(tab.layout), 0);
    if (!terminals) return 'Ses serveurs ont été supprimés';
    return `${tabs.length} ${tabs.length > 1 ? 'onglets' : 'onglet'}, ${terminals} ${terminals > 1 ? 'terminaux' : 'terminal'}`;
  }

  protected save(): Promise<void> {
    return this.run(async () => {
      const name = this.name().trim();
      const same = this.workspaces()?.find(
        (item) => item.name.toLowerCase() === name.toLowerCase(),
      );
      if (
        same &&
        !(await this.native.confirm(
          `Remplacer « ${same.name} » ?`,
          'Ses onglets seront remplacés par ceux qui sont ouverts.',
          'Remplacer',
        ))
      )
        return;
      await this.api.saveWorkspace(same?.id ?? null, name, this.sessions.snapshot());
      this.name.set('');
      await this.load();
    });
  }

  protected remove(workspace: Workspace): Promise<void> {
    return this.run(async () => {
      const agreed = await this.native.confirm(
        `Supprimer l’espace « ${workspace.name} » ?`,
        'Vos connexions et vos sessions ouvertes ne changent pas.',
        'Supprimer',
      );
      if (!agreed) return;
      await this.api.deleteWorkspace(workspace.id);
      await this.load();
    });
  }

  /** Les onglets reviennent d'abord. Les connexions attendent un accord. */
  protected async open(workspace: Workspace): Promise<void> {
    this.closed.emit();
    const panes = this.sessions.restore(workspace.tabs);
    if (!panes.length) return;
    const agreed = await this.native.confirm(
      panes.length > 1 ? `Se connecter à ${panes.length} serveurs ?` : 'Se connecter au serveur ?',
      panes.map((pane) => pane.server().connection.name).join(', '),
      'Se connecter',
    );
    if (agreed) panes.forEach(({ session }) => void session.connect());
  }

  private async load(): Promise<void> {
    this.workspaces.set(await this.api.workspaces());
  }

  private async run(work: () => Promise<void>): Promise<void> {
    this.busy.set(true);
    this.failure.set(null);
    try {
      await work();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
