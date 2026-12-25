import { Component, computed, effect, inject, signal, untracked } from '@angular/core';
import { LucideHistory } from '@lucide/angular';
import { LibraryActions } from '../../core/actions/library-actions';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { SessionRecord } from '../../core/ipc/bindings/SessionRecord';
import { CoreApi } from '../../core/ipc/core-api';
import { LibraryStore } from '../../core/state/library.store';
import { Native } from '../../core/window/native';
import { SESSION_STATES } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { EmptyState } from '../../shared/ui/empty-state';
import { Failure } from '../../shared/ui/failure';
import { Page } from '../../shared/ui/page';
import { duration } from './duration';

const START = new Intl.DateTimeFormat('fr', { dateStyle: 'medium', timeStyle: 'short' });

@Component({
  selector: 'app-history-page',
  imports: [Button, EmptyState, Failure, Page],
  template: `
    <app-page heading="Historique" subtitle="Début, fin et résultat de vos sessions">
      <button pageActions appButton type="button" [disabled]="!finished().length" (click)="clear()">
        Effacer…
      </button>
      @if (failure(); as failure) {
        <app-failure [failure]="failure" (retry)="load()" />
      } @else if (records(); as list) {
        @if (list.length) {
          <div class="p-5 pt-2">
            <table class="w-full table-fixed border-collapse text-left">
              <thead class="text-xs text-muted">
                <tr class="border-b border-line">
                  <th scope="col" class="w-[28%] px-2 py-1.5 font-normal">Serveur</th>
                  <th scope="col" class="px-2 py-1.5 font-normal">Hôte</th>
                  <th scope="col" class="w-[22%] px-2 py-1.5 font-normal">Début</th>
                  <th scope="col" class="w-[12%] px-2 py-1.5 font-normal">Durée</th>
                  <th scope="col" class="w-[16%] px-2 py-1.5 font-normal">État</th>
                </tr>
              </thead>
              <tbody>
                @for (item of list; track item.id) {
                  <tr class="h-(--row) mac:even:bg-group">
                    <td class="truncate px-2">
                      @if (library.serverById().has(item.connectionId)) {
                        <button type="button" (click)="actions.reveal(item.connectionId)">
                          {{ item.name }}
                        </button>
                      } @else {
                        <span class="text-muted" title="Connexion supprimée">{{ item.name }}</span>
                      }
                    </td>
                    <td class="truncate px-2 font-mono text-[0.92em]">{{ item.host }}</td>
                    <td class="truncate px-2 text-muted tabular-nums">{{ start(item) }}</td>
                    <td class="truncate px-2 text-muted tabular-nums">{{ length(item) }}</td>
                    <td class="px-2">
                      <span class="flex items-center gap-2">
                        <span
                          class="size-2 shrink-0 rounded-full"
                          [class]="states[item.state].dot"
                        ></span>
                        <span class="truncate">{{ states[item.state].label }}</span>
                      </span>
                    </td>
                  </tr>
                }
              </tbody>
            </table>
          </div>
        } @else {
          <app-empty-state
            [icon]="icon"
            heading="Aucune session"
            text="Le début, la fin et le résultat de vos sessions s’afficheront ici. Le contenu des terminaux n’est jamais enregistré."
          />
        }
      }
    </app-page>
  `,
})
export class HistoryPage {
  private readonly api = inject(CoreApi);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  protected readonly actions = inject(LibraryActions);
  protected readonly library = inject(LibraryStore);
  protected readonly icon = LucideHistory;
  protected readonly states = SESSION_STATES;

  protected readonly records = signal<readonly SessionRecord[] | null>(null);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly finished = computed(() => (this.records() ?? []).filter((r) => r.endedAt));

  constructor() {
    // La bibliothèque est relue à chaque début et fin de session.
    effect(() => {
      this.library.connections();
      untracked(() => void this.load());
    });
  }

  protected start = ({ startedAt }: SessionRecord) => START.format(new Date(startedAt));

  protected length({ startedAt, endedAt, state }: SessionRecord): string {
    if (state === 'failed') return '–';
    return duration((endedAt ? Date.parse(endedAt) : Date.now()) - Date.parse(startedAt));
  }

  protected async load(): Promise<void> {
    try {
      this.records.set(await this.api.sessionHistory());
      this.failure.set(null);
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    }
  }

  protected async clear(): Promise<void> {
    const agreed = await this.native.confirm(
      'Effacer l’historique des sessions ?',
      'Les serveurs récents seront aussi oubliés. Vos connexions ne changent pas.',
      'Effacer',
    );
    if (!agreed) return;
    try {
      await this.library.apply((api) => api.clearSessionHistory());
    } catch (cause) {
      this.notices.report(cause);
    }
  }
}
