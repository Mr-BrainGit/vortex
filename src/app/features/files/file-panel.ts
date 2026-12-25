import { CdkVirtualScrollViewport, ScrollingModule } from '@angular/cdk/scrolling';
import {
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import type { LucideIcon } from '@lucide/angular';
import {
  LucideArrowUp,
  LucideChevronDown,
  LucideChevronRight,
  LucideChevronUp,
  LucideCornerUpRight,
  LucideDynamicIcon,
  LucideFile,
  LucideFileQuestionMark,
  LucideFileText,
  LucideFolder,
  LucideRefreshCw,
  LucideUnlink,
} from '@lucide/angular';
import { DragSession } from '../../core/drag/drag-session';
import type { FileEntry } from '../../core/ipc/bindings/FileEntry';
import { AppStore } from '../../core/state/app.store';
import { FileDrop } from '../../core/window/file-drop';
import { ENVIRONMENTS, environmentClass } from '../../shared/look';
import { Failure } from '../../shared/ui/failure';
import type { FileBrowser } from './file-browser';
import { FileActions, type FilesView } from './files-view';
import { dateText, modeText, sizeText, type SortKey } from './format';

const COLUMNS: readonly { key: SortKey; label: string }[] = [
  { key: 'name', label: 'Nom' },
  { key: 'size', label: 'Taille' },
  { key: 'modified', label: 'Modifié' },
  { key: 'mode', label: 'Droits' },
];
const TEXT = /\.(txt|md|log|conf|cfg|ini|ya?ml|json|toml|xml|sh|py|js|ts|css|html?|env|service)$/i;
/** Au-delà, la frappe commence un nouveau nom. */
const TYPING = 800;
/** Chemin long : on garde la racine et les derniers dossiers. */
const SHOWN_CRUMBS = 4;

/** Une liste de fichiers, avec son chemin. */
@Component({
  selector: 'app-file-panel',
  imports: [
    Failure,
    LucideArrowUp,
    LucideChevronDown,
    LucideChevronRight,
    LucideChevronUp,
    LucideCornerUpRight,
    LucideDynamicIcon,
    LucideRefreshCw,
    ScrollingModule,
  ],
  host: { class: 'relative flex min-h-0 min-w-0 flex-1 flex-col' },
  templateUrl: './file-panel.html',
  styleUrl: './file-panel.css',
})
export class FilePanel {
  protected readonly actions = inject(FileActions);
  protected readonly app = inject(AppStore);
  protected readonly drag = inject(DragSession);
  private readonly viewport = viewChild(CdkVirtualScrollViewport);

  readonly view = input.required<FilesView>();
  readonly side = input.required<'left' | 'right'>();

  protected readonly browser = computed<FileBrowser>(() => this.view()[this.side()]);
  protected readonly columns = computed(() =>
    this.browser().machine() ? COLUMNS : COLUMNS.slice(0, 3),
  );
  protected readonly focused = signal(false);
  protected readonly rowHeight = computed(() => (this.app.isMac() ? 26 : 32));
  protected readonly label = computed(
    () => this.browser().machine()?.server().connection.name ?? 'Cet ordinateur',
  );
  protected readonly environment = computed(() => {
    const environment = this.browser().machine()?.server().folder?.environment ?? null;
    const label = ENVIRONMENTS.find(({ value }) => value === environment)?.label ?? '';
    return { label, color: environmentClass(environment) };
  });
  protected readonly crumbs = computed(() => {
    const crumbs = this.browser().listing()?.crumbs ?? [];
    return crumbs.length > SHOWN_CRUMBS + 1
      ? [
          crumbs[0],
          { name: '…', path: crumbs[crumbs.length - SHOWN_CRUMBS].path },
          ...crumbs.slice(1 - SHOWN_CRUMBS),
        ]
      : crumbs;
  });
  protected readonly status = computed(() => {
    const [selected, total] = [this.browser().selected(), this.browser().rows().length];
    if (!selected.length) return total > 1 ? `${total} éléments` : `${total} élément`;
    const bytes = selected.reduce((sum, { kind, size }) => sum + (kind === 'file' ? size : 0), 0);
    return `${selected.length} sur ${total}${bytes ? `, ${sizeText(bytes)}` : ''}`;
  });

  /** Cible du dépôt en cours, si elle est dans cette liste. */
  private readonly over = computed(() => {
    const target = this.drag.target();
    return target?.filesId === this.browser().id ? target : null;
  });
  protected readonly overFolder = computed(() => this.over()?.folderId === null);
  protected readonly overName = computed(() => this.over()?.folderId ?? null);

  protected readonly size = sizeText;
  protected readonly date = (seconds: number | null) => dateText(seconds);
  protected readonly mode = modeText;
  protected readonly trackName = (_: number, row: FileEntry) => row.name;
  private typed = { text: '', at: 0 };

  constructor() {
    const drop = inject(FileDrop);
    effect((onCleanup) => {
      const browser = this.browser();
      if (!browser.machine()) return;
      onCleanup(
        drop.accept(browser.id, (paths, folder) => {
          void this.actions.upload(browser, paths, folder);
        }),
      );
    });
    // Nouveau dossier : retour en haut, ou sur l'élément à montrer.
    let shown = '';
    effect(() => {
      const path = this.browser().listing()?.path ?? '';
      const active = this.browser().selection.active();
      untracked(() => {
        if (path !== shown) this.viewport()?.scrollToIndex(0);
        shown = path;
        if (active >= 0) setTimeout(() => this.show(active));
      });
    });
    inject(DestroyRef).onDestroy(() => this.focused.set(false));
  }

  protected rowId(index: number): string {
    return `file-${this.browser().id}-${index}`;
  }

  protected icon({ kind, name }: FileEntry): LucideIcon {
    if (kind === 'folder') return LucideFolder;
    if (kind === 'broken_link') return LucideUnlink;
    if (kind === 'other') return LucideFileQuestionMark;
    return TEXT.test(name) ? LucideFileText : LucideFile;
  }

  protected ariaSort(key: SortKey): 'ascending' | 'descending' | 'none' {
    const sort = this.browser().sort();
    return sort.key !== key ? 'none' : sort.descending ? 'descending' : 'ascending';
  }

  protected press(event: PointerEvent, row: FileEntry): void {
    if (event.button !== 0 || (this.app.isMac() && event.ctrlKey)) return;
    event.stopPropagation();
    const { selection } = this.browser();
    if (event.shiftKey) selection.extend(row.name);
    else if (this.adds(event)) selection.toggle(row.name);
    else if (!selection.ids().has(row.name)) selection.only(row.name);
    if (event.shiftKey || this.adds(event)) return;

    const from = this.browser();
    const view = this.view();
    const count = selection.ids().size;
    this.drag.arm(
      event,
      { kind: 'files', from: from.id },
      {
        label: count > 1 ? `${count} éléments` : row.name,
        accepts: ({ filesId, folderId }) => {
          const to = [view.left, view.right].find(({ id }) => id === filesId);
          if (!to || (to !== from && !to.machine() && !from.machine())) return false;
          // Dans la même liste, seul un autre dossier du serveur est une destination.
          return (
            to !== from || (folderId !== null && !!from.machine() && !selection.ids().has(folderId))
          );
        },
        drop: ({ filesId, folderId }) => {
          const to = filesId === view.left.id ? view.left : view.right;
          void this.actions.drop(from, to, folderId);
        },
      },
    );
  }

  /** Un clic simple dans une sélection multiple la réduit, mais seulement une fois relâché. */
  protected click(event: MouseEvent, row: FileEntry): void {
    if (!event.shiftKey && !this.adds(event)) this.browser().selection.only(row.name);
  }

  protected pressEmpty(event: PointerEvent): void {
    const inside = event.target as Element;
    // La barre de défilement fait partie de la liste.
    if (event.button === 0 && event.offsetX < inside.clientWidth) this.browser().selection.clear();
  }

  protected menu(event: MouseEvent, row: FileEntry | null): void {
    event.stopPropagation();
    const { selection } = this.browser();
    const keyboard = event.button !== 2 && !event.ctrlKey;
    if (row && !selection.ids().has(row.name)) selection.only(row.name);
    else if (!row && !keyboard) selection.clear();
    this.actions.menu(event, this.view(), this.browser());
  }

  protected onKey(event: KeyboardEvent): void {
    const browser = this.browser();
    const { selection } = browser;
    const command = this.adds(event);
    const key = event.key;
    const last = browser.rows().length - 1;
    const active = selection.active();
    const page = Math.max(
      1,
      Math.floor((this.viewport()?.getViewportSize() ?? 0) / this.rowHeight()) - 1,
    );
    const entries = browser.selected();
    const single = entries.length === 1 ? entries[0] : null;

    if (command && key === 'ArrowUp') browser.up();
    else if (command && key === 'ArrowDown') {
      if (single) this.actions.open(browser, single);
    } else if (key === 'ArrowDown') this.go(event, Math.min(last, active + 1));
    else if (key === 'ArrowUp') this.go(event, active < 0 ? last : Math.max(0, active - 1));
    else if (key === 'PageDown') this.go(event, Math.min(last, active + page));
    else if (key === 'PageUp') this.go(event, Math.max(0, active - page));
    else if (key === 'Home') this.go(event, 0);
    else if (key === 'End') this.go(event, last);
    else if (command && key.toLowerCase() === 'a') selection.all();
    else if (command && key.toLowerCase() === 'i') this.actions.rights(browser);
    else if (key === 'Enter') {
      if (single) this.actions.open(browser, single);
    } else if (key === 'F2') {
      if (single) this.actions.rename(browser, single);
    } else if (key === 'F5') void this.actions.copy(this.view(), browser);
    else if (key === 'Delete' || (command && key === 'Backspace'))
      void this.actions.remove(browser);
    else if (key === 'Backspace') browser.up();
    else if (key === 'Escape') selection.clear();
    else if (key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) this.seek(key);
    else return;
    event.preventDefault();
  }

  /** Taper le début d'un nom le sélectionne. */
  private seek(key: string): void {
    const now = Date.now();
    this.typed = { text: (now - this.typed.at < TYPING ? this.typed.text : '') + key, at: now };
    const start = this.typed.text.toLocaleLowerCase();
    const index = this.browser()
      .rows()
      .findIndex(({ name }) => name.toLocaleLowerCase().startsWith(start));
    if (index >= 0) this.browser().selection.only(this.browser().rows()[index].name);
  }

  /** Cmd sur Mac, Ctrl ailleurs. */
  private adds(event: MouseEvent | KeyboardEvent): boolean {
    return this.app.isMac() ? event.metaKey : event.ctrlKey;
  }

  private go(event: KeyboardEvent, index: number): void {
    const row = this.browser().rows()[index];
    if (!row) return;
    if (event.shiftKey) this.browser().selection.extend(row.name);
    else this.browser().selection.only(row.name);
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
