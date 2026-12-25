import {
  Component,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import { LucideChevronRight, LucideDynamicIcon } from '@lucide/angular';
import { LibraryActions } from '../../core/actions/library-actions';
import { DragSession, type DropTarget } from '../../core/drag/drag-session';
import { Sessions } from '../../core/sessions/sessions';
import { LibraryStore } from '../../core/state/library.store';
import { folderClass, folderIcon, serverClass, serverIcon } from '../../shared/look';
import { ExpandedFolders } from './expanded-folders';
import { treeRows, type TreeRow } from './tree-rows';

const OPEN_DELAY = 600;

@Component({
  selector: 'app-folder-tree',
  imports: [LucideChevronRight, LucideDynamicIcon],
  templateUrl: './folder-tree.html',
})
export class FolderTree {
  protected readonly library = inject(LibraryStore);
  protected readonly actions = inject(LibraryActions);
  protected readonly drag = inject(DragSession);
  protected readonly sessions = inject(Sessions);
  private readonly expanded = inject(ExpandedFolders);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);

  protected readonly rows = computed(() =>
    treeRows(this.library.folders(), this.library.servers(), this.expanded.ids()),
  );
  private readonly focusedId = signal<string | null>(null);
  protected readonly focused = computed(() =>
    Math.max(
      0,
      this.rows().findIndex((row) => row.id === this.focusedId()),
    ),
  );

  constructor() {
    // Survoler un dossier fermé pendant un déplacement l'ouvre.
    effect((onCleanup) => {
      const target = this.drag.target();
      if (target?.zone !== 'inside' || !target.folderId) return;
      const { folderId } = target;
      const timer = setTimeout(() => this.expanded.set(folderId, true), OPEN_DELAY);
      onCleanup(() => clearTimeout(timer));
    });
  }

  protected icon(row: TreeRow) {
    return row.kind === 'folder' ? folderIcon(row.folder) : serverIcon(row.server.connection.icon);
  }

  protected color(row: TreeRow): string {
    return row.kind === 'folder'
      ? folderClass(row.folder)
      : serverClass(row.server.connection.color, row.server.folder);
  }

  protected name(row: TreeRow): string {
    return row.kind === 'folder' ? row.folder.name : row.server.connection.name;
  }

  protected zone(row: TreeRow): DropTarget['zone'] | null {
    const target = this.drag.target();
    return row.kind === 'folder' && target?.folderId === row.id ? target.zone : null;
  }

  protected open(row: TreeRow): void {
    this.focusedId.set(row.id);
    if (row.kind === 'folder') this.actions.openFolder(row.id);
    else this.actions.reveal(row.id);
  }

  /** Double-clic : un dossier s'ouvre, un serveur se connecte. */
  protected activate(row: TreeRow): void {
    if (row.kind === 'folder') this.toggle(row);
    else this.actions.connect([row.id]);
  }

  protected toggle(row: TreeRow, event?: Event): void {
    event?.stopPropagation();
    if (row.kind === 'folder' && row.expandable) this.expanded.toggle(row.id);
  }

  protected menu(event: MouseEvent, row: TreeRow): void {
    this.focusedId.set(row.id);
    if (row.kind === 'folder') this.actions.folderMenu(event, row.folder);
    else this.actions.connectionMenu(event, [row.id]);
  }

  protected startDrag(event: PointerEvent, row: TreeRow): void {
    if (row.kind === 'server') {
      const ids = [row.id];
      this.drag.arm(
        event,
        { kind: 'connections', ids },
        {
          label: this.name(row),
          accepts: (target) => target.folderId !== row.parentId,
          drop: (target) => void this.actions.moveConnections(ids, target.folderId),
        },
      );
      return;
    }
    const own = this.library.subtree(row.id);
    this.drag.arm(
      event,
      { kind: 'folder', id: row.id },
      {
        label: this.name(row),
        accepts: (target) => !target.folderId || !own.has(target.folderId),
        drop: (target) => this.drop(row.id, target),
      },
    );
  }

  private drop(id: string, target: DropTarget): void {
    if (target.zone === 'inside' || !target.folderId) {
      void this.actions.moveFolder(id, target.folderId, null);
      return;
    }
    const parentId = this.library.folderById().get(target.folderId)?.parentId ?? null;
    const siblings = this.library.folders().filter((f) => f.parentId === parentId && f.id !== id);
    const index = siblings.findIndex((folder) => folder.id === target.folderId);
    const before = siblings[target.zone === 'before' ? index : index + 1];
    void this.actions.moveFolder(id, parentId, before?.id ?? null);
  }

  /** Lit l'état courant et non la ligne affichée : deux frappes peuvent précéder le rendu. */
  protected onKey(event: KeyboardEvent): void {
    const index = this.focused();
    const row = this.rows()[index];
    if (!row) return;
    const folder = row.kind === 'folder' ? row : null;
    switch (event.key) {
      case 'ArrowDown':
        this.focus(index + 1);
        break;
      case 'ArrowUp':
        this.focus(index - 1);
        break;
      case 'Home':
        this.focus(0);
        break;
      case 'End':
        this.focus(this.rows().length - 1);
        break;
      case 'ArrowRight':
        if (folder?.expanded) this.focus(index + 1);
        else this.toggle(row);
        break;
      case 'ArrowLeft':
        if (folder?.expanded) this.toggle(row);
        else this.focus(this.rows().findIndex((r) => r.id === row.parentId));
        break;
      case 'Enter':
        if (folder) this.open(row);
        else this.activate(row);
        break;
      case ' ':
        this.toggle(row);
        break;
      case 'F2':
        if (folder) this.actions.editFolder(row.id);
        else this.actions.editConnection(row.id);
        break;
      case 'Delete':
        this.remove(row);
        break;
      case 'Backspace':
        if (!event.metaKey) return;
        this.remove(row);
        break;
      default:
        return;
    }
    event.preventDefault();
  }

  private remove(row: TreeRow): void {
    if (row.kind === 'folder') void this.actions.deleteFolder(row.folder);
    else void this.actions.deleteConnections([row.id]);
  }

  private focus(index: number): void {
    const row = this.rows()[index];
    if (!row) return;
    this.focusedId.set(row.id);
    afterNextRender(
      () =>
        this.host.nativeElement.querySelectorAll<HTMLElement>('[role=treeitem]')[index]?.focus(),
      { injector: this.injector },
    );
  }
}
