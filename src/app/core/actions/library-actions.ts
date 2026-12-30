import { Injectable, computed, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { NavigationEnd, Router } from '@angular/router';
import { filter, map } from 'rxjs';
import { Notices } from '../errors/notices';
import type { Color } from '../ipc/bindings/Color';
import type { FolderNode } from '../ipc/bindings/FolderNode';
import type { CoreApi } from '../ipc/core-api';
import { hasFiles, hasTerminal } from '../sessions/protocols';
import { Sessions } from '../sessions/sessions';
import { AppStore } from '../state/app.store';
import { Editors } from '../state/editors';
import { LibraryStore } from '../state/library.store';
import { Native, type MenuEntry } from '../window/native';
import { colorMenu } from './color-menu';

const plural = (count: number, one: string, many: string) => `${count} ${count > 1 ? many : one}`;

/** Actions sur les connexions et les dossiers, communes à la liste, à l'arborescence et aux menus. */
@Injectable({ providedIn: 'root' })
export class LibraryActions {
  private readonly router = inject(Router);
  private readonly app = inject(AppStore);
  private readonly library = inject(LibraryStore);
  private readonly editors = inject(Editors);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly sessions = inject(Sessions);

  private readonly url = toSignal(
    this.router.events.pipe(
      filter((event) => event instanceof NavigationEnd),
      map((event) => event.urlAfterRedirects),
    ),
    { initialValue: this.router.url },
  );
  readonly currentFolderId = computed(() => /^\/dossiers\/([^/?]+)/.exec(this.url())?.[1] ?? null);

  /** Dernière connexion à montrer dans la liste. Un nouvel objet à chaque demande. */
  readonly revealed = signal<{ readonly id: string } | null>(null);

  reveal(id: string): void {
    const connection = this.library.connections().find((item) => item.id === id);
    if (!connection) return;
    this.revealed.set({ id });
    void this.router.navigateByUrl(
      connection.folderId ? `/dossiers/${connection.folderId}` : '/connexions',
    );
  }

  /** Un seul serveur s'ouvre aussitôt. À partir de deux, la liste est d'abord montrée. */
  connect(ids: readonly string[]): void {
    const connections = this.library.connections().filter((item) => ids.includes(item.id));
    if (connections.length === 1) {
      const [connection] = connections;
      if (hasFiles(connection.protocol) && !hasTerminal(connection.protocol))
        this.sessions.openFiles(connection);
      else this.sessions.open(connections);
    } else if (connections.length) {
      this.editors.open({ kind: 'open', name: '', ids: connections.map(({ id }) => id) });
    }
  }

  connectFolder(folder: FolderNode): void {
    const inside = this.library.subtree(folder.id);
    const ids = this.library
      .connections()
      .filter((item) => item.folderId && inside.has(item.folderId) && item.protocol === 'ssh')
      .map(({ id }) => id);
    if (ids.length) this.editors.open({ kind: 'open', name: folder.name, ids });
    else this.notices.inform(`Le dossier « ${folder.name} » ne contient aucun serveur SSH.`);
  }

  openFiles(id: string): void {
    const connection = this.library.connections().find((item) => item.id === id);
    if (connection) this.sessions.openFiles(connection);
  }

  openFolder(id: string): void {
    void this.router.navigateByUrl(`/dossiers/${id}`);
  }

  createConnection(folderId = this.currentFolderId()): void {
    this.editors.open({ kind: 'connection', id: null, folderId });
  }

  createFolder(parentId = this.currentFolderId()): void {
    this.editors.open({ kind: 'folder', id: null, parentId });
  }

  editConnection(id: string): void {
    this.editors.open({ kind: 'connection', id, folderId: null });
  }

  editFolder(id: string): void {
    this.editors.open({ kind: 'folder', id, parentId: null });
  }

  async duplicate(id: string): Promise<void> {
    const copy = await this.attempt((api) => api.duplicateConnection(id));
    if (copy) this.reveal(copy);
  }

  async setFavorite(ids: readonly string[], favorite: boolean): Promise<void> {
    await this.attempt((api) => api.setFavorite(ids, favorite));
  }

  async setColor(ids: readonly string[], color: Color | null): Promise<void> {
    await this.attempt((api) => api.setColor(ids, color));
  }

  async setFolderColor(folder: FolderNode, color: Color | null): Promise<void> {
    const { name, parentId, ownEnvironment: environment, icon, defaults } = folder;
    await this.attempt((api) =>
      api.saveFolder(folder.id, { name, parentId, environment, color, icon, defaults }),
    );
  }

  async moveConnections(ids: readonly string[], folderId: string | null): Promise<void> {
    await this.attempt((api) => api.moveConnections(ids, folderId));
  }

  async moveFolder(id: string, parentId: string | null, beforeId: string | null): Promise<void> {
    await this.attempt((api) => api.moveFolder(id, parentId, beforeId));
  }

  async copyHost(id: string): Promise<void> {
    const connection = this.library.connections().find((item) => item.id === id);
    if (connection)
      await this.native.copy(connection.host).catch((cause: unknown) => this.notices.report(cause));
  }

  async deleteConnections(ids: readonly string[]): Promise<void> {
    if (!ids.length) return;
    const name = this.library.connections().find((item) => item.id === ids[0])?.name;
    const title =
      ids.length === 1 ? `Supprimer « ${name} » ?` : `Supprimer ${ids.length} connexions ?`;
    const confirmed = await this.native.confirm(
      title,
      'Seul l’enregistrement dans Vortex est supprimé. Rien ne change sur le serveur.',
      'Supprimer',
    );
    if (confirmed) await this.attempt((api) => api.deleteConnections(ids));
  }

  async deleteFolder(folder: FolderNode): Promise<void> {
    const folders = this.library.subtree(folder.id).size - 1;
    const connections = folder.connectionCount;
    const title = `Supprimer le dossier « ${folder.name} » ?`;
    let contents: 'move_to_parent' | 'delete' = 'move_to_parent';
    if (folders || connections) {
      const inside = [
        connections && plural(connections, 'connexion', 'connexions'),
        folders && plural(folders, 'sous-dossier', 'sous-dossiers'),
      ]
        .filter(Boolean)
        .join(' et ');
      const choice = await this.native.choose(
        title,
        `Il contient ${inside}. Garder le contenu le déplace d’un niveau vers le haut.`,
        'Garder le contenu',
        'Tout supprimer',
      );
      if (!choice) return;
      if (choice === 2) contents = 'delete';
    } else if (!(await this.native.confirm(title, 'Ce dossier est vide.', 'Supprimer'))) {
      return;
    }
    const current = this.currentFolderId();
    const leaving = current !== null && this.library.subtree(folder.id).has(current);
    const done = await this.attempt(async (api) => {
      await api.deleteFolder(folder.id, contents);
      return true;
    });
    if (done && leaving) {
      void this.router.navigateByUrl(
        folder.parentId ? `/dossiers/${folder.parentId}` : '/connexions',
      );
    }
  }

  async exportAll(): Promise<void> {
    const count = await this.attempt((api) => api.exportConnections());
    if (count) {
      this.notices.inform(
        `${plural(count, 'connexion exportée', 'connexions exportées')}.`,
        'Le fichier contient des adresses et des noms d’utilisateur, mais aucun mot de passe.',
      );
    }
  }

  connectionMenu(event: MouseEvent, ids: readonly string[]): void {
    const selected = this.library.connections().filter((item) => ids.includes(item.id));
    if (!selected.length) return;
    const [first] = selected;
    const single = selected.length === 1;
    const favorite = selected.every((item) => item.favorite);
    const mac = this.app.isMac();
    const beside = this.sessions.active();
    const sameColor = selected.every((item) => item.color === first.color);
    this.popup(event, [
      {
        label: single ? 'Se connecter' : 'Se connecter…',
        keys: 'Enter',
        run: () => this.connect(ids),
      },
      {
        label: 'Ouvrir ses fichiers',
        disabled: !single || !hasFiles(first.protocol),
        run: () => this.openFiles(first.id),
      },
      {
        label: 'Ouvrir à côté du terminal actif',
        disabled: !single || !beside || !hasTerminal(first.protocol),
        run: () => this.sessions.split('row', first),
      },
      'separator',
      {
        label: 'Modifier…',
        keys: mac ? 'Cmd+E' : 'F4',
        disabled: !single,
        run: () => this.editConnection(first.id),
      },
      {
        label: 'Dupliquer',
        keys: mac ? 'Cmd+D' : 'Ctrl+D',
        disabled: !single,
        run: () => void this.duplicate(first.id),
      },
      { label: 'Déplacer vers', items: this.destinations(ids) },
      colorMenu(
        first.folderId ? 'Celle du dossier' : 'Aucune',
        sameColor ? first.color : undefined,
        (color) => void this.setColor(ids, color),
      ),
      {
        label: favorite ? 'Retirer des favoris' : 'Ajouter aux favoris',
        run: () => void this.setFavorite(ids, !favorite),
      },
      'separator',
      { label: 'Copier l’adresse', disabled: !single, run: () => void this.copyHost(first.id) },
      'separator',
      {
        label: 'Supprimer…',
        keys: mac ? 'Cmd+Backspace' : 'Delete',
        run: () => void this.deleteConnections(ids),
      },
    ]);
  }

  folderMenu(event: MouseEvent, folder: FolderNode): void {
    this.popup(event, [
      { label: 'Se connecter à tous les serveurs…', run: () => this.connectFolder(folder) },
      'separator',
      { label: 'Nouvelle connexion…', run: () => this.createConnection(folder.id) },
      { label: 'Nouveau sous-dossier…', run: () => this.createFolder(folder.id) },
      'separator',
      { label: 'Modifier…', keys: 'F2', run: () => this.editFolder(folder.id) },
      colorMenu('Par défaut', folder.color, (color) => void this.setFolderColor(folder, color)),
      'separator',
      { label: 'Supprimer…', run: () => void this.deleteFolder(folder) },
    ]);
  }

  private destinations(ids: readonly string[]): MenuEntry[] {
    const move = (folderId: string | null) => () => void this.moveConnections(ids, folderId);
    return [
      { label: 'Aucun dossier', run: move(null) },
      ...(this.library.folders().length ? (['separator'] as const) : []),
      ...this.library.folders().map((folder) => ({
        label: `${'    '.repeat(folder.depth)}${folder.name}`,
        run: move(folder.id),
      })),
    ];
  }

  private popup(event: MouseEvent, entries: readonly MenuEntry[]): void {
    this.native.contextMenu(event, entries).catch((cause: unknown) => this.notices.report(cause));
  }

  private async attempt<T>(change: (api: CoreApi) => Promise<T>): Promise<T | undefined> {
    try {
      return await this.library.apply(change);
    } catch (cause) {
      this.notices.report(cause);
      return undefined;
    }
  }
}
