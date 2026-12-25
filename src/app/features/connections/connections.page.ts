import { CdkVirtualScrollViewport, ScrollingModule } from '@angular/cdk/scrolling';
import {
  Component,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import {
  LucideChevronDown,
  LucideChevronUp,
  LucideDownload,
  LucideDynamicIcon,
  LucideFolderPlus,
  LucidePlus,
  LucideSearch,
  LucideServer,
  LucideStar,
} from '@lucide/angular';
import { Actions } from '../../core/actions/actions';
import { LibraryActions } from '../../core/actions/library-actions';
import { ALL_SECTIONS } from '../../core/actions/sections';
import { DragSession } from '../../core/drag/drag-session';
import { Sessions } from '../../core/sessions/sessions';
import { AppStore } from '../../core/state/app.store';
import { LibraryStore, type Server } from '../../core/state/library.store';
import { serverClass, serverIcon } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { EmptyState } from '../../shared/ui/empty-state';
import { Page } from '../../shared/ui/page';
import { listServers, type ListKind, type Sort, type SortKey } from './list-view';
import { Selection } from '../../shared/selection';

const EMPTY: Readonly<Record<ListKind, readonly [string, string]>> = {
  all: [
    'Aucune connexion',
    'Créez votre première connexion, ou importez celles que vous avez déjà.',
  ],
  folder: ['Dossier vide', 'Créez une connexion ici, ou glissez-y des connexions existantes.'],
  favorites: [
    'Aucun favori',
    'Ajoutez un serveur depuis son menu, par un clic droit dans la liste.',
  ],
  recent: ['Aucun serveur ouvert', 'Les derniers serveurs ouverts apparaîtront ici.'],
};
const COUNT = (n: number, one: string, many: string) => `${n} ${n > 1 ? many : one}`;

@Component({
  selector: 'app-connections-page',
  imports: [
    Button,
    EmptyState,
    LucideChevronDown,
    LucideChevronUp,
    LucideDownload,
    LucideDynamicIcon,
    LucideFolderPlus,
    LucidePlus,
    LucideSearch,
    LucideStar,
    Page,
    ScrollingModule,
  ],
  templateUrl: './connections.page.html',
  styleUrl: './connections.page.css',
})
export class ConnectionsPage {
  protected readonly library = inject(LibraryStore);
  protected readonly actions = inject(LibraryActions);
  protected readonly global = inject(Actions);
  protected readonly app = inject(AppStore);
  protected readonly sessions = inject(Sessions);
  private readonly drag = inject(DragSession);
  private readonly injector = inject(Injector);
  private readonly viewport = viewChild(CdkVirtualScrollViewport);

  readonly kind = input<ListKind>('all');
  readonly folderId = input<string>();

  protected readonly columns: readonly { key: SortKey; label: string }[] = [
    { key: 'name', label: 'Nom' },
    { key: 'host', label: 'Hôte' },
    { key: 'username', label: 'Utilisateur' },
    { key: 'path', label: 'Dossier' },
    { key: 'tags', label: 'Tags' },
  ];
  protected readonly search = signal('');
  protected readonly focused = signal(false);
  private readonly chosenSort = signal<Sort | null>(null);
  protected readonly sort = computed<Sort>(
    () =>
      this.chosenSort() ??
      (this.kind() === 'recent'
        ? { key: 'recent', descending: true }
        : { key: 'name', descending: false }),
  );
  protected readonly rowHeight = computed(() => (this.app.isMac() ? 26 : 34));

  protected readonly folder = computed(
    () => this.library.folderById().get(this.folderId() ?? '') ?? null,
  );
  private readonly scope = computed(() => {
    const id = this.folderId();
    return id ? this.library.subtree(id) : new Set<string>();
  });
  protected readonly total = computed(
    () =>
      listServers(this.library.servers(), {
        kind: this.kind(),
        folders: this.scope(),
        search: '',
        sort: { key: 'name', descending: false },
      }).length,
  );
  protected readonly rows = computed(() =>
    listServers(this.library.servers(), {
      kind: this.kind(),
      folders: this.scope(),
      search: this.search().trim(),
      sort: this.sort(),
    }),
  );
  protected readonly selection = new Selection(
    computed(() => this.rows().map((row) => row.connection.id)),
  );

  protected readonly heading = computed(() => {
    if (this.kind() === 'folder') return this.folder()?.name ?? 'Dossier introuvable';
    const id = { all: 'connections', favorites: 'favorites', recent: 'recent' }[
      this.kind() as 'all'
    ];
    return ALL_SECTIONS.find((section) => section.id === id)?.label ?? '';
  });
  protected readonly subtitle = computed(() => {
    if (!this.total() && this.kind() !== 'folder') return '';
    const folders = this.scope().size - 1;
    const text = COUNT(this.total(), 'connexion', 'connexions');
    return folders > 0 ? `${text}, ${COUNT(folders, 'sous-dossier', 'sous-dossiers')}` : text;
  });
  protected readonly empty = computed(() => EMPTY[this.kind()]);
  protected readonly status = computed(() => {
    const [selected, shown, total] = [this.selection.ids().size, this.rows().length, this.total()];
    if (selected)
      return `${COUNT(selected, 'connexion sélectionnée', 'connexions sélectionnées')} sur ${total}`;
    return shown === total
      ? COUNT(total, 'connexion', 'connexions')
      : `${COUNT(shown, 'résultat', 'résultats')} sur ${total}`;
  });

  constructor() {
    // Une autre liste s'affiche dans le même composant : elle repart sans filtre ni sélection.
    effect(() => {
      this.kind();
      this.folderId();
      untracked(() => {
        this.search.set('');
        this.chosenSort.set(null);
        this.selection.clear();
        this.viewport()?.scrollToIndex(0);
      });
    });
    effect(() => {
      const revealed = this.actions.revealed();
      const index = revealed
        ? this.rows().findIndex((row) => row.connection.id === revealed.id)
        : -1;
      if (!revealed || index < 0) return;
      untracked(() => {
        this.actions.revealed.set(null);
        this.selection.only(revealed.id);
        afterNextRender(() => this.show(index), { injector: this.injector });
      });
    });
  }

  protected readonly emptyIcon = LucideServer;
  protected readonly icon = (row: Server) => serverIcon(row.connection.icon);
  protected readonly color = (row: Server) => serverClass(row.connection.color, row.folder);
  protected readonly trackId = (_: number, row: Server) => row.connection.id;

  protected address({ connection }: Server): string {
    const { host, port } = connection;
    if (port === 22) return host;
    return host.includes(':') ? `[${host}]:${port}` : `${host}:${port}`;
  }

  protected sortBy(key: SortKey): void {
    const { key: current, descending } = this.sort();
    this.chosenSort.set({ key, descending: key === current && !descending });
  }

  protected ariaSort(key: SortKey): 'ascending' | 'descending' | 'none' {
    if (this.sort().key !== key) return 'none';
    return this.sort().descending ? 'descending' : 'ascending';
  }

  protected press(event: PointerEvent, row: Server): void {
    // Sur Mac, Ctrl+clic est un clic droit.
    if (event.button !== 0 || (this.app.isMac() && event.ctrlKey)) return;
    const { id } = row.connection;
    if (event.shiftKey) this.selection.extend(id);
    else if (this.adds(event)) this.selection.toggle(id);
    else if (!this.selection.ids().has(id)) this.selection.only(id);
    if (event.shiftKey || this.adds(event)) return;

    const ids = [...this.selection.ids()];
    this.drag.arm(
      event,
      { kind: 'connections', ids },
      {
        label: ids.length > 1 ? `${ids.length} connexions` : row.connection.name,
        accepts: () => true,
        drop: (target) => void this.actions.moveConnections(ids, target.folderId),
      },
    );
  }

  /** Un clic simple dans une sélection multiple la réduit, mais seulement une fois relâché. */
  protected click(event: MouseEvent, row: Server): void {
    if (!event.shiftKey && !this.adds(event)) this.selection.only(row.connection.id);
  }

  protected menu(event: MouseEvent, row: Server): void {
    event.stopPropagation();
    if (!this.selection.ids().has(row.connection.id)) this.selection.only(row.connection.id);
    this.actions.connectionMenu(event, [...this.selection.ids()]);
  }

  /** Touche Menu ou Maj+F10 : le menu s'ouvre pour la sélection. */
  protected keyboardMenu(event: MouseEvent): void {
    if (this.selection.ids().size) {
      this.actions.connectionMenu(event, [...this.selection.ids()]);
    }
  }

  protected onKey(event: KeyboardEvent): void {
    const command = this.adds(event);
    const ids = [...this.selection.ids()];
    const page = Math.max(
      1,
      Math.floor((this.viewport()?.getViewportSize() ?? 0) / this.rowHeight()) - 1,
    );
    const last = this.rows().length - 1;
    const active = this.selection.active();
    const single = ids.length === 1 ? ids[0] : null;
    const key = event.key.toLowerCase();

    if (key === 'arrowdown') this.go(event, Math.min(last, active + 1));
    else if (key === 'arrowup') this.go(event, active < 0 ? last : Math.max(0, active - 1));
    else if (key === 'pagedown') this.go(event, Math.min(last, active + page));
    else if (key === 'pageup') this.go(event, Math.max(0, active - page));
    else if (key === 'home') this.go(event, 0);
    else if (key === 'end') this.go(event, last);
    else if (command && key === 'a') this.selection.all();
    else if (command && key === 'd') {
      if (single) void this.actions.duplicate(single);
    } else if (key === 'enter') {
      this.actions.connect(ids);
    } else if (key === 'f4' || (command && key === 'e')) {
      if (single) this.actions.editConnection(single);
    } else if (key === 'delete' || (command && key === 'backspace'))
      void this.actions.deleteConnections(ids);
    else if (key === 'escape') this.selection.clear();
    else return;
    event.preventDefault();
  }

  protected searchKey(event: KeyboardEvent, field: HTMLInputElement): void {
    if (event.key === 'Escape' && this.search()) this.search.set((field.value = ''));
    else if (event.key === 'ArrowDown' && this.rows().length) {
      this.viewport()?.elementRef.nativeElement.focus();
      if (this.selection.active() < 0) this.selection.only(this.rows()[0].connection.id);
    } else return;
    event.preventDefault();
  }

  /** Cmd sur Mac, Ctrl ailleurs. */
  private adds(event: MouseEvent | KeyboardEvent): boolean {
    return this.app.isMac() ? event.metaKey : event.ctrlKey;
  }

  private go(event: KeyboardEvent, index: number): void {
    const row = this.rows()[index];
    if (!row) return;
    if (event.shiftKey) this.selection.extend(row.connection.id);
    else this.selection.only(row.connection.id);
    this.show(index);
  }

  private show(index: number): void {
    const viewport = this.viewport();
    if (!viewport) return;
    const height = this.rowHeight();
    const top = viewport.measureScrollOffset('top');
    const size = viewport.getViewportSize();
    if (index * height < top) viewport.scrollToOffset(index * height);
    else if ((index + 1) * height > top + size)
      viewport.scrollToOffset((index + 1) * height - size);
  }
}
