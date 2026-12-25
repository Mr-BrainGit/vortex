import { Component, computed, inject, signal } from '@angular/core';
import { LucideDynamicIcon, LucideFolderOpen, LucideSearch } from '@lucide/angular';
import { LibraryActions } from '../../core/actions/library-actions';
import { matches } from '../../core/search/matches';
import { hasFiles } from '../../core/sessions/protocols';
import { Sessions } from '../../core/sessions/sessions';
import { LibraryStore, type Server } from '../../core/state/library.store';
import { serverClass, serverIcon } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { EmptyState } from '../../shared/ui/empty-state';
import { Page } from '../../shared/ui/page';

const SHOWN = 200;

/** Choix du serveur dont on veut les fichiers. Les serveurs déjà connectés viennent en tête. */
@Component({
  selector: 'app-files-page',
  imports: [Button, EmptyState, LucideDynamicIcon, LucideSearch, Page],
  template: `
    <app-page heading="Fichiers" subtitle="Choisissez un serveur pour parcourir ses fichiers.">
      @if (library.servers().length) {
        <label
          pageActions
          class="flex h-(--control-h) w-56 items-center gap-2 rounded-control border border-line bg-field px-2.5 has-focus-visible:outline-2 has-focus-visible:outline-accent-ink"
        >
          <svg lucideSearch [size]="14" class="shrink-0 text-muted"></svg>
          <input
            #field
            type="text"
            autocomplete="off"
            spellcheck="false"
            placeholder="Filtrer"
            aria-label="Filtrer les serveurs"
            class="min-w-0 flex-1 border-0 bg-transparent outline-none"
            [value]="search()"
            (input)="search.set(field.value)"
          />
        </label>
      }
      @if (library.servers().length) {
        <ul class="m-0 list-none p-2.5">
          @for (row of rows(); track row.server.connection.id) {
            <li>
              <button
                type="button"
                class="flex h-(--row) w-full items-center gap-2.5 rounded-row px-2.5 text-left hover:bg-hover"
                (click)="actions.openFiles(row.server.connection.id)"
              >
                <svg
                  [lucideIcon]="icon(row.server)"
                  [size]="15"
                  class="shrink-0"
                  [class]="color(row.server)"
                ></svg>
                <span class="min-w-0 flex-[0_1_260px] truncate">{{
                  row.server.connection.name
                }}</span>
                <span class="min-w-0 flex-1 truncate text-muted">{{ row.server.path }}</span>
                @if (row.connected) {
                  <span class="flex items-center gap-1.5 text-xs text-muted">
                    <span class="size-2 rounded-full bg-ok"></span>Connecté
                  </span>
                }
              </button>
            </li>
          } @empty {
            <li class="py-6 text-center text-muted" role="status">
              Aucun résultat pour « {{ search() }} »
            </li>
          }
        </ul>
      } @else if (library.loaded()) {
        <app-empty-state
          [icon]="emptyIcon"
          heading="Aucun serveur"
          text="Créez une connexion pour parcourir les fichiers d’un serveur et en échanger avec lui."
        >
          <button
            appButton
            kind="primary"
            type="button"
            class="mt-3"
            (click)="actions.createConnection()"
          >
            Nouvelle connexion
          </button>
        </app-empty-state>
      }
    </app-page>
  `,
})
export class FilesPage {
  protected readonly library = inject(LibraryStore);
  protected readonly actions = inject(LibraryActions);
  private readonly sessions = inject(Sessions);

  protected readonly search = signal('');
  protected readonly emptyIcon = LucideFolderOpen;
  protected readonly rows = computed(() => {
    const connected = this.sessions.connectedServers();
    return this.library
      .servers()
      .filter(
        ({ connection, text }) =>
          hasFiles(connection.protocol) && matches(text, this.search().trim()),
      )
      .map((server) => ({ server, connected: connected.has(server.connection.id) }))
      .sort(
        (a, b) =>
          Number(b.connected) - Number(a.connected) ||
          a.server.connection.name.localeCompare(b.server.connection.name, 'fr'),
      )
      .slice(0, SHOWN);
  });

  protected readonly icon = ({ connection }: Server) => serverIcon(connection.icon);
  protected readonly color = ({ connection, folder }: Server) =>
    serverClass(connection.color, folder);
}
