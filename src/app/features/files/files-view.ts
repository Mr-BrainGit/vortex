import { Injectable, inject, signal } from '@angular/core';
import { Notices } from '../../core/errors/notices';
import { Transfers, type Machine } from '../../core/files/transfers';
import type { FileEntry } from '../../core/ipc/bindings/FileEntry';
import { CoreApi } from '../../core/ipc/core-api';
import { Sessions, type Pane } from '../../core/sessions/sessions';
import { AppStore } from '../../core/state/app.store';
import { Editors } from '../../core/state/editors';
import { Native, type MenuEntry } from '../../core/window/native';
import { FileBrowser } from './file-browser';

const plural = (count: number) => (count > 1 ? `${count} éléments` : '1 élément');
export const machineName = (machine: Machine) =>
  machine ? machine.server().connection.name : 'cet ordinateur';

/** Les deux listes d'un panneau. À droite, le serveur ; à gauche, cet ordinateur ou un autre serveur. */
export class FilesView {
  readonly left: FileBrowser;
  readonly right: FileBrowser;
  readonly twoPanels = signal(true);

  constructor(
    readonly pane: Pane,
    api: CoreApi,
    report: (cause: unknown) => void,
  ) {
    this.left = new FileBrowser(api, report, null);
    this.right = new FileBrowser(api, report, pane);
  }

  other(browser: FileBrowser): FileBrowser {
    return browser === this.left ? this.right : this.left;
  }
}

/** Opérations sur les fichiers, communes aux boutons, au clavier, aux menus et au glisser-déposer. */
@Injectable({ providedIn: 'root' })
export class FileActions {
  private readonly api = inject(CoreApi);
  private readonly app = inject(AppStore);
  private readonly editors = inject(Editors);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly sessions = inject(Sessions);
  private readonly transfers = inject(Transfers);
  private readonly views = new Map<string, FilesView>();

  view(pane: Pane): FilesView {
    let view = this.views.get(pane.id);
    if (!view) {
      view = new FilesView(pane, this.api, (cause) => this.notices.report(cause));
      this.views.set(pane.id, view);
    }
    return view;
  }

  forget(pane: Pane): void {
    this.views.delete(pane.id);
    this.transfers.forget(({ source, target }) => source === pane || target === pane);
  }

  /** Copie la sélection d'une liste vers le dossier affiché dans l'autre. */
  async copy(view: FilesView, from: FileBrowser): Promise<void> {
    const to = view.other(from);
    const paths = from.paths(from.selected());
    const listing = to.listing();
    if (!paths.length) return;
    if (view.twoPanels() && listing) {
      return this.transfers.start(from.machine(), paths, to.machine(), listing.path);
    }
    // Un seul panneau : la destination se choisit dans le sélecteur du système.
    const folder = await this.attempt(() => this.api.pickLocalFolder());
    if (folder) await this.transfers.start(from.machine(), paths, null, folder);
  }

  /** Envoie la sélection de gauche ou, sans sélection, des fichiers choisis dans le système. */
  async send(view: FilesView): Promise<void> {
    if (view.twoPanels() && view.left.selected().length) return this.copy(view, view.left);
    const paths = await this.attempt(() => this.api.pickLocalFiles());
    if (paths?.length) await this.upload(view.right, paths, null);
  }

  /** Fichiers de cet ordinateur vers un dossier du serveur affiché. */
  async upload(to: FileBrowser, paths: readonly string[], folder: string | null): Promise<void> {
    const listing = to.listing();
    if (!listing || !to.machine()) return;
    await this.transfers.start(
      null,
      paths,
      to.machine(),
      folder === null ? listing.path : to.path(folder),
    );
  }

  /** Dépôt d'une liste dans une autre, ou dans un dossier de la même liste. */
  async drop(from: FileBrowser, to: FileBrowser, folder: string | null): Promise<void> {
    const entries = from.selected();
    const listing = to.listing();
    if (!entries.length || !listing) return;
    if (from !== to) {
      const target = folder === null ? listing.path : to.path(folder);
      await this.transfers.start(from.machine(), from.paths(entries), to.machine(), target);
    } else if (folder !== null) {
      await this.move(from, entries, folder);
    }
  }

  open(browser: FileBrowser, entry: FileEntry): void {
    const path = browser.path(entry.name);
    const machine = browser.machine();
    if (entry.kind === 'folder') void browser.open(path);
    else if (entry.kind === 'broken_link')
      this.notices.inform(`Le lien « ${entry.name} » ne mène nulle part.`);
    else if (!machine) void this.attempt(() => this.api.revealLocal(path));
    else this.edit(browser, entry);
  }

  edit(browser: FileBrowser, entry: FileEntry): void {
    const pane = browser.machine();
    if (!pane) return;
    this.editors.open({
      kind: 'file-text',
      pane,
      path: browser.path(entry.name),
      saved: () => void browser.refresh(),
    });
  }

  create(browser: FileBrowser, folder: boolean): void {
    const listing = browser.listing();
    if (!listing) return;
    this.editors.open({
      kind: 'file-name',
      heading: folder ? 'Nouveau dossier' : 'Nouveau fichier',
      primary: 'Créer',
      value: '',
      submit: async (name) => {
        const machine = browser.machine();
        if (machine) {
          await this.api.createRemote(machine.session.handle, browser.path(name), folder);
        } else await this.api.createLocalFolder(listing.path, name);
        void browser.refresh(name);
      },
    });
  }

  rename(browser: FileBrowser, entry: FileEntry): void {
    const machine = browser.machine();
    if (!machine) return;
    const from = browser.path(entry.name);
    this.editors.open({
      kind: 'file-name',
      heading: `Renommer « ${entry.name} »`,
      primary: 'Renommer',
      value: entry.name,
      submit: async (name) => {
        await this.api.renameRemote(machine.session.handle, from, browser.path(name));
        void browser.refresh(name);
      },
    });
  }

  rights(browser: FileBrowser): void {
    const machine = browser.machine();
    const entries = browser.selected().filter(({ mode }) => mode !== null);
    if (!machine || !entries.length) return;
    const paths = browser.paths(entries);
    this.editors.open({
      kind: 'file-mode',
      label: entries.length > 1 ? plural(entries.length) : `« ${entries[0].name} »`,
      mode: entries[0].mode ?? 0,
      submit: async (mode) => {
        await this.api.setRemoteMode(machine.session.handle, paths, mode);
        void browser.refresh();
      },
    });
  }

  async remove(browser: FileBrowser): Promise<void> {
    const machine = browser.machine();
    const entries = browser.selected();
    if (!machine || !entries.length) return;
    const paths = browser.paths(entries);
    const folders = entries.some(({ kind, link }) => kind === 'folder' && !link);
    const confirmed = await this.native.confirm(
      entries.length === 1
        ? `Supprimer « ${entries[0].name} » de ${machineName(machine)} ?`
        : `Supprimer ${entries.length} éléments de ${machineName(machine)} ?`,
      `${folders ? 'Les dossiers sont supprimés avec tout leur contenu. ' : ''}Un serveur n’a pas de corbeille : cette suppression est définitive.`,
      'Supprimer',
    );
    if (!confirmed) return;
    await this.attempt(() => this.api.deleteRemote(machine.session.handle, paths));
    await browser.refresh();
  }

  menu(event: MouseEvent, view: FilesView, browser: FileBrowser): void {
    const entries = browser.selected();
    this.popup(
      event,
      entries.length ? this.entryMenu(view, browser, entries) : this.folderMenu(browser),
    );
  }

  /** Dossiers courants, disques, et serveurs connectés que la liste de gauche peut montrer. */
  async sources(event: MouseEvent, view: FilesView): Promise<void> {
    const { left } = view;
    const places = (await this.attempt(() => this.api.localPlaces())) ?? [];
    const servers = this.sessions
      .reachable()
      .filter(({ connectionId }) => connectionId !== view.pane.connectionId);
    this.popup(event, [
      ...places.map(({ name, path }) => ({
        label: name,
        run: () => {
          if (left.machine()) {
            left.machine.set(null);
            left.listing.set(null);
            left.showHidden.set(false);
          }
          void left.open(path);
        },
      })),
      ...(servers.length ? (['separator'] as const) : []),
      ...servers.map((server) => ({
        label: `Serveur ${server.server().connection.name}`,
        run: () => left.use(server),
      })),
    ]);
  }

  private entryMenu(
    view: FilesView,
    browser: FileBrowser,
    entries: readonly FileEntry[],
  ): MenuEntry[] {
    const [first] = entries;
    const single = entries.length === 1;
    const mac = this.app.isMac();
    const remote = browser.machine() !== null;
    const to = view.twoPanels() ? machineName(view.other(browser).machine()) : null;
    const copy: MenuEntry = {
      label: to ? `Copier vers ${to}` : 'Télécharger vers…',
      run: () => void this.copy(view, browser),
    };
    const path: MenuEntry = {
      label: 'Copier le chemin',
      disabled: !single,
      run: () => void this.attempt(() => this.native.copy(browser.path(first.name))),
    };
    if (!remote) {
      return [
        copy,
        'separator',
        {
          label: mac ? 'Afficher dans le Finder' : 'Afficher dans le dossier',
          disabled: !single,
          run: () => void this.attempt(() => this.api.revealLocal(browser.path(first.name))),
        },
        path,
      ];
    }
    return [
      {
        label: first.kind === 'folder' ? 'Ouvrir' : 'Modifier…',
        disabled: !single,
        run: () => this.open(browser, first),
      },
      copy,
      'separator',
      {
        label: 'Renommer…',
        keys: 'F2',
        disabled: !single,
        run: () => this.rename(browser, first),
      },
      { label: 'Droits…', keys: 'CmdOrCtrl+I', run: () => this.rights(browser) },
      path,
      'separator',
      {
        label: 'Supprimer…',
        keys: mac ? 'Cmd+Backspace' : 'Delete',
        run: () => void this.remove(browser),
      },
    ];
  }

  private folderMenu(browser: FileBrowser): MenuEntry[] {
    return [
      { label: 'Nouveau dossier…', run: () => this.create(browser, true) },
      ...(browser.machine()
        ? [{ label: 'Nouveau fichier…', run: () => this.create(browser, false) }]
        : []),
      'separator',
      { label: 'Actualiser', run: () => void browser.refresh() },
      {
        label: browser.showHidden()
          ? 'Masquer les fichiers cachés'
          : 'Afficher les fichiers cachés',
        run: () => browser.showHidden.set(!browser.showHidden()),
      },
    ];
  }

  private async move(
    browser: FileBrowser,
    entries: readonly FileEntry[],
    folder: string,
  ): Promise<void> {
    const machine = browser.machine();
    if (!machine || entries.some(({ name }) => name === folder)) return;
    const target = browser.path(folder);
    const separator = browser.listing()?.separator ?? '/';
    await this.attempt(async () => {
      for (const { name } of entries) {
        await this.api.renameRemote(
          machine.session.handle,
          browser.path(name),
          target + separator + name,
        );
      }
    });
    await browser.refresh();
  }

  private popup(event: MouseEvent, entries: readonly MenuEntry[]): void {
    void this.attempt(() => this.native.contextMenu(event, entries));
  }

  private async attempt<T>(work: () => Promise<T>): Promise<T | undefined> {
    try {
      return await work();
    } catch (cause) {
      this.notices.report(cause);
      return undefined;
    }
  }
}
