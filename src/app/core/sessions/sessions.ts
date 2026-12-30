import { Injectable, computed, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { NavigationEnd, Router } from '@angular/router';
import { filter, map } from 'rxjs';
import { Notices } from '../errors/notices';
import { Transfers } from '../files/transfers';
import type { Color } from '../ipc/bindings/Color';
import type { Connection } from '../ipc/bindings/Connection';
import type { SavedLayout } from '../ipc/bindings/SavedLayout';
import type { SavedTab } from '../ipc/bindings/SavedTab';
import type { SplitDirection } from '../ipc/bindings/SplitDirection';
import { CoreApi } from '../ipc/core-api';
import { AppStore } from '../state/app.store';
import { LibraryStore, type Server } from '../state/library.store';
import { Native } from '../window/native';
import {
  MAX_PANES,
  grid,
  neighbour,
  pane,
  paneIds,
  removePane,
  resize,
  splitPane,
  type Layout,
  type Side,
} from './layout';
import { hasFiles, hasScreen, hasTerminal } from './protocols';
import { Session } from './session';

export type PaneKind = 'terminal' | 'files' | 'screen';

/** Un panneau : une session, terminal, fichiers ou écran distant, et le serveur auquel elle s'adresse. */
export interface Pane {
  readonly id: string;
  readonly kind: PaneKind;
  readonly connectionId: string;
  readonly session: Session;
  /** Garde sa dernière valeur connue si la connexion est supprimée pendant la session. */
  readonly server: () => Server;
}

export interface Tab {
  readonly id: string;
  /** Nom choisi. Sinon, celui du serveur. */
  readonly name: string | null;
  /** Couleur choisie. Sinon, celle du serveur. */
  readonly color: Color | null;
  readonly layout: Layout;
  readonly focused: string;
}

export const SESSIONS_PATH = '/sessions';

const kindOf = (connection: Connection): PaneKind =>
  hasTerminal(connection.protocol)
    ? 'terminal'
    : hasScreen(connection.protocol)
      ? 'screen'
      : 'files';

/** Onglets et panneaux ouverts. */
@Injectable({ providedIn: 'root' })
export class Sessions {
  private readonly api = inject(CoreApi);
  private readonly app = inject(AppStore);
  private readonly library = inject(LibraryStore);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly router = inject(Router);
  private readonly transfers = inject(Transfers);

  private readonly url = toSignal(
    this.router.events.pipe(
      filter((event) => event instanceof NavigationEnd),
      map((event) => event.urlAfterRedirects),
    ),
    { initialValue: this.router.url },
  );

  readonly tabs = signal<readonly Tab[]>([]);
  readonly panes = signal<ReadonlyMap<string, Pane>>(new Map());
  private readonly activeId = signal<string | null>(null);

  readonly active = computed(() => this.tabs().find((tab) => tab.id === this.activeId()) ?? null);
  /** L'écran des sessions est affiché. */
  readonly visible = computed(() => this.url().startsWith(SESSIONS_PATH) && this.active() !== null);
  readonly current = computed(() =>
    this.visible() ? (this.panes().get(this.active()?.focused ?? '') ?? null) : null,
  );
  private readonly live = computed(() =>
    [...this.panes().values()].filter(({ session }) => session.status() === 'connected'),
  );
  /** Terminaux connectés. */
  readonly connected = computed(() => this.live().filter(({ kind }) => kind === 'terminal'));
  /** Un panneau connecté par serveur, de quoi atteindre ses fichiers. */
  readonly reachable = computed(() => [
    ...new Map(
      this.live()
        .filter((item) => hasFiles(item.server().connection.protocol))
        .map((item) => [item.connectionId, item]),
    ).values(),
  ]);
  readonly connectedServers = computed<ReadonlySet<string>>(
    () => new Set(this.live().map(({ connectionId }) => connectionId)),
  );

  panesOf(tab: Tab): Pane[] {
    return paneIds(tab.layout).flatMap((id) => this.panes().get(id) ?? []);
  }

  title(tab: Tab): string {
    if (tab.name) return tab.name;
    const servers = this.panesOf(tab).map((item) => item.server().connection.name);
    const others = new Set(servers).size - 1;
    const focused = this.panes().get(tab.focused);
    const name = focused?.server().connection.name ?? servers[0] ?? '';
    if (focused?.kind === 'files' && !others) return `${name}, fichiers`;
    return others > 0 ? `${name} + ${others}` : name;
  }

  /** Un onglet par connexion, ou toutes côte à côte dans un onglet nommé. */
  open(connections: readonly Connection[], together: string | null = null): void {
    const panes = connections.map((connection) => this.create(connection, kindOf(connection)));
    if (!panes.length) return;
    const ids = panes.map(({ id }) => id);
    if (together === null) ids.forEach((id) => this.addTab(null, pane(id)));
    else this.addTab(together, grid(ids.slice(0, MAX_PANES)));
    panes.forEach(({ session }) => void session.connect());
  }

  /** Fichiers d'un serveur, dans leur propre onglet. Une connexion ouverte est réutilisée. */
  openFiles(connection: Connection): void {
    const same = [...this.panes().values()].filter((item) => item.connectionId === connection.id);
    const open = same.find((item) => item.kind === 'files');
    const tab = open && this.tabs().find(({ layout }) => paneIds(layout).includes(open.id));
    if (tab) {
      this.focus(open.id);
      this.show(tab.id);
      if (open.session.status() === 'idle' || open.session.status() === 'ended')
        void open.session.connect();
      return;
    }
    const share = same.find(({ session }) => session.status() === 'connected') ?? null;
    const added = this.create(connection, 'files', share);
    this.addTab(null, pane(added.id));
    void added.session.connect();
  }

  /** Terminal d'un serveur dont on parcourt les fichiers, dans un nouvel onglet. */
  openTerminal(from: Pane): void {
    const added = this.create(from.server().connection, 'terminal', from);
    this.addTab(null, pane(added.id));
    void added.session.connect();
  }

  /** Nouveau panneau à côté de celui qui a le focus, vers le même serveur ou un autre. */
  split(direction: SplitDirection, connection?: Connection): void {
    const tab = this.active();
    const from = tab && this.panes().get(tab.focused);
    if (!tab || !from || paneIds(tab.layout).length >= MAX_PANES) return;
    const added = this.create(
      connection ?? from.server().connection,
      'terminal',
      connection ? null : from,
    );
    this.update(tab.id, {
      layout: splitPane(tab.layout, from.id, direction, added.id),
      focused: added.id,
    });
    this.show(tab.id);
    void added.session.connect();
  }

  show(tabId: string): void {
    this.activeId.set(tabId);
    void this.router.navigateByUrl(SESSIONS_PATH);
  }

  focus(paneId: string): void {
    const tab = this.tabs().find((item) => paneIds(item.layout).includes(paneId));
    if (tab && tab.focused !== paneId) this.update(tab.id, { focused: paneId });
  }

  focusSide(side: Side): void {
    const tab = this.active();
    const next = tab && neighbour(tab.layout, tab.focused, side);
    if (!next) return;
    this.focus(next);
    this.panes().get(next)?.session.focus();
  }

  cycle(step: 1 | -1): void {
    const tabs = this.tabs();
    if (!tabs.length) return;
    const index = tabs.findIndex((tab) => tab.id === this.activeId());
    this.show(tabs[(index + (this.visible() ? step : 0) + tabs.length) % tabs.length].id);
  }

  rename(tabId: string, name: string): void {
    this.update(tabId, { name: name.trim().slice(0, 120) || null });
  }

  paint(tabId: string, color: Color | null): void {
    this.update(tabId, { color });
  }

  resizePanes(tabId: string, path: string, ratio: number): void {
    const tab = this.tabs().find((item) => item.id === tabId);
    if (tab) this.update(tabId, { layout: resize(tab.layout, path, ratio) });
  }

  async closePane(id: string): Promise<void> {
    const target = this.panes().get(id);
    if (target && (await this.agree([target]))) this.drop([id]);
  }

  async closeTab(tabId: string): Promise<void> {
    const tab = this.tabs().find((item) => item.id === tabId);
    if (tab && (await this.agree(this.panesOf(tab)))) this.drop(paneIds(tab.layout));
  }

  /** Terminaux et leur disposition, sans aucun contenu. Les onglets de fichiers n'en font pas partie. */
  snapshot(): SavedTab[] {
    const save = (layout: Layout): SavedLayout | null => {
      if (layout.kind === 'pane') {
        const found = this.panes().get(layout.id);
        return found?.kind === 'terminal'
          ? { kind: 'pane', connectionId: found.connectionId }
          : null;
      }
      const [first, second] = [save(layout.first), save(layout.second)];
      return first && second ? { ...layout, first, second } : (first ?? second);
    };
    return this.tabs().flatMap(({ name, color, layout }) => {
      const saved = save(layout);
      return saved ? { name, color, layout: saved } : [];
    });
  }

  /** Remet les onglets en place sans rien connecter. Rend les panneaux créés. */
  restore(tabs: readonly SavedTab[]): Pane[] {
    const created: Pane[] = [];
    const build = (saved: SavedLayout): Layout | null => {
      if (saved.kind === 'pane') {
        const connection = this.library.serverById().get(saved.connectionId)?.connection;
        if (!connection) return null;
        const added = this.create(connection, 'terminal');
        created.push(added);
        return pane(added.id);
      }
      const [first, second] = [build(saved.first), build(saved.second)];
      return first && second ? { ...saved, first, second } : (first ?? second);
    };
    for (const tab of tabs) {
      const layout = build(tab.layout);
      if (layout) this.addTab(tab.name, layout, tab.color);
    }
    return created;
  }

  private create(connection: Connection, kind: PaneKind, share: Pane | null = null): Pane {
    const connectionId = connection.id;
    const snapshot = this.library.serverById().get(connectionId) ?? {
      connection,
      folder: null,
      path: '',
      text: '',
    };
    const session = new Session({
      api: this.api,
      start: (id, size, receive) => {
        const shared = share?.session.handle || null;
        if (kind === 'screen') return this.api.openScreen(id, connectionId, size, receive);
        return kind === 'files'
          ? this.api.openFiles(id, connectionId, shared, receive)
          : this.api.openSession(id, connectionId, shared, size, receive);
      },
      autoReconnect: () => this.app.settings()?.autoReconnect ?? false,
      // Les serveurs récents et le tableau de bord en dépendent.
      changed: () => void this.library.load(),
      remembered: ({ name, error }) => {
        if (error) this.notices.report(error);
        else this.notices.inform(`Enregistré dans le coffre : ${name}.`);
        void this.library.load();
      },
    });
    const added: Pane = {
      id: crypto.randomUUID(),
      kind,
      connectionId,
      session,
      server: computed(() => this.library.serverById().get(connectionId) ?? snapshot),
    };
    this.panes.update((panes) => new Map(panes).set(added.id, added));
    return added;
  }

  private addTab(name: string | null, layout: Layout, color: Color | null = null): void {
    const focused = paneIds(layout)[0];
    const tab: Tab = { id: crypto.randomUUID(), name, color, layout, focused };
    this.tabs.update((tabs) => [...tabs, tab]);
    this.show(tab.id);
  }

  private update(tabId: string, change: Partial<Tab>): void {
    this.tabs.update((tabs) => tabs.map((tab) => (tab.id === tabId ? { ...tab, ...change } : tab)));
  }

  private async agree(panes: readonly Pane[]): Promise<boolean> {
    const transfers = this.transfers.involving(panes.map(({ id }) => id));
    if (transfers.length) {
      const agreed = await this.native.confirm(
        transfers.length === 1
          ? 'Interrompre le transfert en cours ?'
          : `Interrompre ${transfers.length} transferts en cours ?`,
        'Les fichiers déjà arrivés restent en place. Les autres ne seront pas copiés.',
        'Interrompre',
      );
      if (!agreed) return false;
    }
    // Fermer un explorateur sans transfert n'interrompt rien.
    const open = panes.filter(
      ({ kind, session }) => kind === 'terminal' && session.status() === 'connected',
    );
    if (!open.length) return true;
    return this.native.confirm(
      open.length === 1
        ? `Fermer la session « ${open[0].server().connection.name} » ?`
        : `Fermer ${open.length} sessions ?`,
      'La connexion sera coupée, avec les commandes en cours.',
      'Fermer',
    );
  }

  private drop(ids: readonly string[]): void {
    this.transfers.involving(ids).forEach((transfer) => this.transfers.cancel(transfer));
    for (const id of ids) this.panes().get(id)?.session.close();
    const index = this.tabs().findIndex((tab) => tab.id === this.activeId());
    this.tabs.update((tabs) =>
      tabs.flatMap((tab) => {
        const layout = ids.reduce<Layout | null>(
          (left, id) => left && removePane(left, id),
          tab.layout,
        );
        if (!layout) return [];
        const left = paneIds(layout);
        return [{ ...tab, layout, focused: left.includes(tab.focused) ? tab.focused : left[0] }];
      }),
    );
    this.panes.update((panes) => new Map([...panes].filter(([id]) => !ids.includes(id))));
    if (this.active()) return;
    const next = this.tabs()[Math.min(index, this.tabs().length - 1)];
    this.activeId.set(next?.id ?? null);
    if (!next && this.url().startsWith(SESSIONS_PATH))
      void this.router.navigateByUrl('/connexions');
  }
}
