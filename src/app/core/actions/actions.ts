import { Injectable, computed, inject, signal } from '@angular/core';
import { Router } from '@angular/router';
import type { LucideIcon } from '@lucide/angular';
import {
  LucideColumns2,
  LucideDownload,
  LucideEraser,
  LucideFileOutput,
  LucideFolderOpen,
  LucideFolderPlus,
  LucideLayers,
  LucideLock,
  LucideMaximize,
  LucidePanelLeft,
  LucidePlus,
  LucideRefreshCw,
  LucideRows2,
  LucideSearch,
  LucideSend,
  LucideTerminal,
  LucideUpload,
  LucideX,
  LucideZap,
} from '@lucide/angular';
import { Notices } from '../errors/notices';
import { CoreApi } from '../ipc/core-api';
import { overSsh } from '../sessions/protocols';
import { Sessions, type Pane } from '../sessions/sessions';
import { AppStore } from '../state/app.store';
import { Editors } from '../state/editors';
import { SidebarState } from '../state/sidebar-state';
import { DesktopWindow } from '../window/desktop-window';
import { FullScreen } from '../window/full-screen';
import { LibraryActions } from './library-actions';
import type { Side } from '../sessions/layout';
import { ALL_SECTIONS } from './sections';
import { TOOLS, toolPath } from './tools';

export interface Action {
  readonly id: string;
  readonly label: string;
  readonly icon: LucideIcon;
  readonly keys?: string;
  readonly run: () => void;
}

const MAC_KEYS: Readonly<Record<string, string>> = {
  'new-connection': '⌘N',
  'new-folder': '⇧⌘N',
  import: '⇧⌘I',
  export: '⇧⌘E',
  dashboard: '⌘1',
  connections: '⌘2',
  files: '⌘3',
  secrets: '⌘4',
  toolbox: '⌘5',
  settings: '⌘,',
  'toggle-sidebar': '⌃⌘S',
  fullscreen: '⌃⌘F',
  search: '⌘K',
  'split-right': '⇧⌘D',
  'split-down': '⇧⌘S',
  find: '⌘F',
  clear: '⇧⌘K',
  reconnect: '⌘R',
  broadcast: '⇧⌘G',
  'close-pane': '⌘W',
  'send-password': '⇧⌘P',
  'session-files': '⇧⌘F',
};

/** Ctrl+lettre appartient au terminal : les raccourcis de Vortex ajoutent Maj. */
const OTHER_KEYS: Readonly<Record<string, string>> = {
  'new-connection': 'Ctrl+Maj+N',
  settings: 'Ctrl+,',
  'toggle-sidebar': 'Ctrl+Maj+B',
  fullscreen: 'Ctrl+Maj+Entrée',
  search: 'Ctrl+Maj+K',
  'split-right': 'Ctrl+Maj+D',
  'split-down': 'Ctrl+Maj+S',
  find: 'Ctrl+Maj+F',
  reconnect: 'Ctrl+Maj+R',
  broadcast: 'Ctrl+Maj+G',
  'close-pane': 'Ctrl+Maj+W',
  'send-password': 'Ctrl+Maj+P',
  'session-files': 'Ctrl+Maj+E',
};

/** Touches physiques, combinées à Ctrl+Maj hors de macOS. */
const SHIFTED: Readonly<Record<string, string>> = {
  KeyN: 'new-connection',
  KeyK: 'search',
  KeyB: 'toggle-sidebar',
  KeyD: 'split-right',
  KeyS: 'split-down',
  KeyF: 'find',
  KeyR: 'reconnect',
  KeyG: 'broadcast',
  KeyW: 'close-pane',
  KeyP: 'send-password',
  KeyE: 'session-files',
  Enter: 'fullscreen',
};
const ARROWS: Readonly<Record<string, Side>> = {
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'up',
  ArrowDown: 'down',
};

/** Actions communes à la palette, aux raccourcis et à la barre de menus native. */
@Injectable({ providedIn: 'root' })
export class Actions {
  private readonly router = inject(Router);
  private readonly store = inject(AppStore);
  private readonly sidebar = inject(SidebarState);
  private readonly editors = inject(Editors);
  private readonly library = inject(LibraryActions);
  private readonly sessions = inject(Sessions);
  private readonly api = inject(CoreApi);
  private readonly notices = inject(Notices);
  private readonly window = inject(DesktopWindow);

  private readonly fullScreen = inject(FullScreen);

  readonly paletteOpen = signal(false);

  readonly list = computed<readonly Action[]>(() => [
    ...this.sessionActions(),
    this.action('new-connection', 'Nouvelle connexion', LucidePlus, () =>
      this.library.createConnection(),
    ),
    this.action('new-folder', 'Nouveau dossier', LucideFolderPlus, () =>
      this.library.createFolder(),
    ),
    this.action('import', 'Importer des connexions', LucideDownload, () =>
      this.editors.open({ kind: 'import' }),
    ),
    this.action(
      'export',
      'Exporter les connexions',
      LucideUpload,
      () => void this.library.exportAll(),
    ),
    ...ALL_SECTIONS.map((section) => ({
      id: section.id,
      label: section.label,
      icon: section.icon,
      keys: this.keys(section.id),
      run: () => void this.router.navigateByUrl(section.path),
    })),
    {
      id: 'toggle-sidebar',
      label: this.sidebar.collapsed() ? 'Afficher la barre latérale' : 'Masquer la barre latérale',
      icon: LucidePanelLeft,
      keys: this.keys('toggle-sidebar'),
      run: () => this.sidebar.toggle(),
    },
    this.action(
      'fullscreen',
      this.fullScreen.on() ? 'Quitter le plein écran' : 'Plein écran',
      LucideMaximize,
      () => this.fullScreen.toggle(),
    ),
  ]);

  /** Les outils un par un. La palette ne les propose qu'une fois la recherche commencée. */
  readonly tools: readonly Action[] = TOOLS.map(({ id, label, icon }) => ({
    id: `tool-${id}`,
    label,
    icon,
    run: () => void this.router.navigateByUrl(toolPath(id)),
  }));

  keys(id: string): string | undefined {
    return (this.store.isMac() ? MAC_KEYS : OTHER_KEYS)[id];
  }

  /** Une feuille de saisie ouverte doit d'abord être terminée. */
  run(id: string): void {
    if (this.editors.current()) return;
    if (id === 'search') {
      this.paletteOpen.set(true);
      return;
    }
    // Sans terminal affiché, « Fermer » vise la fenêtre, comme partout sur Mac.
    if (id === 'close-window' || (id === 'close-pane' && !this.sessions.current())) {
      void this.window.close();
      return;
    }
    this.list()
      .find((action) => action.id === id)
      ?.run();
  }

  /** Un écran distant garde toutes les touches pour le serveur, sauf celles qui en font sortir. */
  leavesScreen(event: KeyboardEvent): boolean {
    return this.store.isMac()
      ? event.ctrlKey && event.metaKey && !event.altKey && !event.shiftKey && event.code === 'KeyF'
      : event.ctrlKey &&
          event.shiftKey &&
          !event.altKey &&
          !event.metaKey &&
          event.code === 'Enter';
  }

  /** Sur Mac, la barre de menus native capte déjà les autres raccourcis. */
  handleKey(event: KeyboardEvent): void {
    if (event.key === 'Tab' && event.ctrlKey && this.sessions.tabs().length) {
      event.preventDefault();
      if (!this.editors.current()) this.sessions.cycle(event.shiftKey ? -1 : 1);
      return;
    }
    const side = ARROWS[event.key];
    const moves = this.store.isMac()
      ? event.metaKey && event.altKey
      : event.ctrlKey && event.shiftKey && !event.altKey;
    if (side && moves && this.sessions.current()) {
      event.preventDefault();
      this.sessions.focusSide(side);
      return;
    }
    if (this.store.isMac() || !event.ctrlKey || event.altKey || event.metaKey) return;
    const id = event.shiftKey ? SHIFTED[event.code] : event.key === ',' ? 'settings' : undefined;
    if (!id) return;
    event.preventDefault();
    // Sous Windows et Linux, ce raccourci ne doit pas fermer Vortex par surprise.
    if (id !== 'close-pane' || this.sessions.current()) this.run(id);
  }

  private sessionActions(): Action[] {
    const pane = this.sessions.current();
    const workspaces = this.action('workspaces', 'Espaces de travail', LucideLayers, () =>
      this.editors.open({ kind: 'workspaces' }),
    );
    if (!pane) return [workspaces];
    const { session } = pane;
    const reconnect =
      session.status() === 'connected' || session.status() === 'connecting'
        ? []
        : [this.action('reconnect', 'Reconnecter', LucideRefreshCw, () => void session.connect())];
    const close = this.action(
      'close-pane',
      pane.kind === 'files' ? 'Fermer les fichiers' : 'Fermer la session',
      LucideX,
      () => void this.sessions.closePane(pane.id),
    );
    if (pane.kind === 'files') {
      return [
        ...(overSsh(pane.server().connection.protocol)
          ? [
              this.action(
                'session-terminal',
                'Ouvrir un terminal sur ce serveur',
                LucideTerminal,
                () => this.sessions.openTerminal(pane),
              ),
            ]
          : []),
        ...reconnect,
        workspaces,
        close,
      ];
    }
    if (pane.kind === 'screen') return [...reconnect, workspaces, close];
    return [
      ...(overSsh(pane.server().connection.protocol)
        ? [
            this.action(
              'session-files',
              'Ouvrir les fichiers de ce serveur',
              LucideFolderOpen,
              () => this.sessions.openFiles(pane.server().connection),
            ),
          ]
        : [
            this.action('send-break', 'Envoyer un signal Break', LucideZap, () =>
              session.interrupt(),
            ),
          ]),
      ...(session.passwordPrompt()
        ? [
            this.action('send-password', 'Envoyer le mot de passe du coffre', LucideLock, () =>
              session.sendPassword?.(),
            ),
          ]
        : []),
      this.action('split-right', 'Diviser à droite', LucideColumns2, () =>
        this.sessions.split('row'),
      ),
      this.action('split-down', 'Diviser en bas', LucideRows2, () => this.sessions.split('column')),
      this.action('find', 'Rechercher dans le terminal', LucideSearch, () => session.find()),
      this.action('clear', 'Effacer l’écran du terminal', LucideEraser, () => session.clear()),
      this.action(
        'export-output',
        'Exporter la sortie du terminal',
        LucideFileOutput,
        () => void this.exportOutput(pane),
      ),
      ...reconnect,
      ...(this.sessions.connected().length
        ? [
            this.action('broadcast', 'Envoi groupé', LucideSend, () =>
              this.editors.open({ kind: 'broadcast' }),
            ),
          ]
        : []),
      workspaces,
      close,
    ];
  }

  private async exportOutput({ session, server }: Pane): Promise<void> {
    try {
      const name = `${server().connection.name}-${new Date().toISOString().slice(0, 10)}`;
      if (await this.api.exportTerminal(name, session.text())) {
        this.notices.inform(
          'Sortie du terminal exportée.',
          'Relisez ce fichier avant de le partager : il peut contenir des informations sensibles.',
        );
      }
    } catch (cause) {
      this.notices.report(cause);
    }
  }

  private action(id: string, label: string, icon: LucideIcon, run: () => void): Action {
    return { id, label, icon, keys: this.keys(id), run };
  }
}
