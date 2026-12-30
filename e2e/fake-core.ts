import type { Page } from '@playwright/test';
import type { AppError } from '../src/app/core/ipc/bindings/AppError';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { DashboardSummary } from '../src/app/core/ipc/bindings/DashboardSummary';
import type { FileEntry } from '../src/app/core/ipc/bindings/FileEntry';
import type { FolderNode } from '../src/app/core/ipc/bindings/FolderNode';
import type { ImportPreview } from '../src/app/core/ipc/bindings/ImportPreview';
import type { Platform } from '../src/app/core/ipc/bindings/Platform';
import type { SecretEntry } from '../src/app/core/ipc/bindings/SecretEntry';
import type { SessionEvent } from '../src/app/core/ipc/bindings/SessionEvent';
import type { SessionRecord } from '../src/app/core/ipc/bindings/SessionRecord';
import type { TerminalRenderer } from '../src/app/core/ipc/bindings/TerminalRenderer';
import type { VaultStatus } from '../src/app/core/ipc/bindings/VaultStatus';
import type { Workspace } from '../src/app/core/ipc/bindings/Workspace';
import type { ThemePreference } from '../src/app/core/ipc/bindings/ThemePreference';

export interface FakeCore {
  platform: Platform;
  theme?: ThemePreference;
  /** « dom » par défaut ; l'application réelle utilise WebGL. */
  terminalRenderer?: TerminalRenderer;
  accent?: string;
  dashboard?: DashboardSummary;
  folders?: FolderNode[];
  connections?: Connection[];
  sshConfig?: ImportPreview;
  history?: SessionRecord[];
  workspaces?: Workspace[];
  secrets?: SecretEntry[];
  /** Contenu de chaque dossier, par chemin complet. */
  remoteFiles?: Record<string, FileEntry[]>;
  localFiles?: Record<string, FileEntry[]>;
  /** Noms que le premier essai d'un transfert trouve déjà pris. */
  conflicts?: { name: string; folder: boolean }[];
  /** Absent par défaut. Le bon mot de passe maître est « maître ». */
  vault?: Partial<VaultStatus>;
  /** Bouton choisi dans les alertes du système. */
  answer?: string;
  /** Commandes qui échouent, avec leur erreur. */
  failures?: Record<string, AppError>;
  /** Réponses des commandes sans comportement propre, comme celles des outils. */
  results?: Record<string, unknown>;
  /** Messages envoyés dans le canal d'une commande avant sa réponse. */
  streams?: Record<string, unknown[]>;
  bootstrapError?: AppError;
}

const EMPTY: DashboardSummary = {
  serverCount: 0,
  activeSessionCount: 0,
  favoriteCount: 0,
  recent: [],
  favorites: [],
};

/** Remplace le pont Tauri avant le chargement de la page. Les préférences survivent au rechargement. */
export async function open(page: Page, core: FakeCore, path = ''): Promise<void> {
  await page.addInitScript(
    ({ core, empty }) => {
      const read = () =>
        JSON.parse(sessionStorage.getItem('settings') ?? 'null') ?? {
          theme: core.theme ?? 'light',
          sidebarCollapsed: false,
          sidebarWidth: 248,
          logLevel: 'info',
          logRetentionDays: 14,
          terminalFont: '',
          terminalFontSize: 13,
          terminalScrollback: 1000,
          terminalTheme: 'vortex',
          terminalRenderer: core.terminalRenderer ?? 'dom',
          terminalColors: true,
          autoReconnect: true,
          telnetEnabled: false,
          vaultLockMinutes: 10,
          clipboardSeconds: 30,
          shareClipboard: true,
        };
      const sessions = new Map<string, (message: unknown) => void>();
      const calls: { name: string; args: object }[] = [];
      const folders = core.folders ?? [];
      let connections = core.connections ?? [];
      let next = 100;
      const vault = { exists: false, unlocked: false, recovery: false, ...core.vault };
      let secrets = core.secrets ?? [];
      const events = new Map<string, number[]>();
      const callbacks: ((message: unknown) => void)[] = [];
      const remote = core.remoteFiles ?? { '/home/admin': [] };
      const local = core.localFiles ?? { '/Users/moi': [] };
      const split = (path: string) => {
        const cut = path.lastIndexOf('/');
        return [path.slice(0, cut) || '/', path.slice(cut + 1)] as const;
      };
      const listing = (files: Record<string, FileEntry[]>, path: string) => {
        const parts = path.split('/').filter(Boolean);
        return {
          path,
          separator: '/',
          crumbs: [
            { name: '/', path: '/' },
            ...parts.map((name, i) => ({ name, path: '/' + parts.slice(0, i + 1).join('/') })),
          ],
          entries: files[path] ?? [],
        };
      };
      const add = (path: string, entry: Partial<FileEntry>) => {
        const [folder, name] = split(path);
        remote[folder] = [
          ...(remote[folder] ?? []).filter((item) => item.name !== name),
          {
            name,
            kind: 'file',
            link: false,
            hidden: name.startsWith('.'),
            size: 0,
            modified: 1766650000,
            mode: 0o644,
            ...entry,
          },
        ];
      };
      const take = (path: string) => {
        const [folder, name] = split(path);
        const found = remote[folder]?.find((item) => item.name === name);
        remote[folder] = (remote[folder] ?? []).filter((item) => item !== found);
        return found;
      };
      const change = (ids: string[], patch: object) => {
        connections = connections.map((c) => (ids.includes(c.id) ? { ...c, ...patch } : c));
      };
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const commands: Record<string, (args: any) => unknown> = {
        app_bootstrap: () => {
          if (core.bootstrapError) throw core.bootstrapError;
          return {
            version: '0.1.0',
            platform: core.platform,
            accent: core.accent ?? null,
            dataDir: '/data',
            logDir: '/logs',
            settings: read(),
          };
        },
        screen_clipboard: ({ active }) =>
          active ? (sessionStorage.getItem('offer') ?? 'text') : 'off',
        settings_update: ({ patch }) => {
          const next = { ...read(), ...patch };
          sessionStorage.setItem('settings', JSON.stringify(next));
          return next;
        },
        dashboard_get: () => core.dashboard ?? empty,
        library_get: () => ({ folders: [...folders], connections: [...connections] }),
        connection_save: ({ id, draft }) => {
          if (id) change([id], draft);
          else connections.push({ ...draft, id: String(next), favorite: false, lastSession: null });
          return id ?? String(next++);
        },
        connections_move: ({ ids, folderId }) => change(ids, { folderId }),
        connections_color: ({ ids, color }) => change(ids, { color }),
        connections_favorite: ({ ids, favorite }) => change(ids, { favorite }),
        connections_delete: ({ ids }) => {
          connections = connections.filter((c) => !ids.includes(c.id));
        },
        import_ssh_config: () => core.sshConfig ?? null,
        import_apply: ({ items }) => items.filter((i: { selected: boolean }) => i.selected).length,
        connection_probe: () => 'refused',
        session_open: ({ id, channel }) => {
          sessions.set(id, channel.onmessage);
        },
        session_test: ({ id, channel }) => {
          sessions.set(id, channel.onmessage);
        },
        screen_open: ({ id, channel }) => {
          sessions.set(id, channel.onmessage);
        },
        files_open: ({ id, channel }) => {
          sessions.set(id, channel.onmessage);
        },
        remote_list: ({ path }) => listing(remote, path ?? Object.keys(remote)[0]),
        remote_create: ({ path, folder }) => add(path, { kind: folder ? 'folder' : 'file' }),
        remote_rename: ({ from, to }) => {
          const found = take(from);
          if (found) add(to, { ...found, name: split(to)[1] });
        },
        remote_delete: ({ paths }) => paths.forEach(take),
        remote_set_mode: ({ paths, mode }) =>
          paths.forEach((path: string) => {
            const found = take(path);
            if (found) add(path, { ...found, mode });
          }),
        remote_read_text: () => ({
          text: 'server {\n  listen 80;\n}\n',
          crlf: false,
          version: { size: 25, modified: 1 },
        }),
        remote_write_text: ({ text, expected }) => {
          if (expected && sessionStorage.getItem('changed'))
            throw {
              code: 'file_conflict',
              message: 'Ce fichier a changé sur le serveur.',
              action: null,
              detail: null,
            };
          return { size: text.length, modified: 2 };
        },
        local_places: () => [{ name: 'Dossier personnel', path: Object.keys(local)[0] }],
        local_list: ({ path }) => listing(local, path),
        local_pick_files: () => ['/Users/moi/choisi.txt'],
        local_pick_folder: () => '/Users/moi/Downloads',
        transfer_start: ({ order }) =>
          core.conflicts && !order.conflict
            ? { kind: 'conflicts', existing: core.conflicts }
            : {
                kind: 'started',
                state: {
                  id: `t${next++}`,
                  status: 'running',
                  name: split(order.paths[0])[1],
                  items: order.paths.length,
                  filesDone: 0,
                  filesTotal: order.paths.length,
                  bytesDone: 0,
                  bytesTotal: 48_200_000,
                  skipped: 0,
                  failed: 0,
                  failures: [],
                  error: null,
                },
              },
        'plugin:event|listen': ({ event, handler }) =>
          void events.set(event, [...(events.get(event) ?? []), handler]),
        sessions_broadcast: () => [],
        session_history_get: () => core.history ?? [],
        workspaces_get: () => core.workspaces ?? [],
        workspace_save: () => 'w',
        terminal_export: () => true,
        vault_status: () => ({ ...vault }),
        vault_create: () => void Object.assign(vault, { exists: true, unlocked: true }),
        vault_unlock: ({ password }) => {
          if (password !== 'maître')
            throw {
              code: 'vault_password',
              message: 'Mot de passe maître incorrect.',
              action: null,
              detail: null,
            };
          vault.unlocked = true;
        },
        vault_lock: () => {
          vault.unlocked = false;
        },
        vault_recovery_create: () => {
          vault.recovery = true;
          return 'ABCD-EFGH';
        },
        secrets_get: () => [...secrets],
        secret_save: ({ id, draft }) => {
          const { name, category, username } = draft;
          const date = '2026-12-25T10:00:00.000Z';
          const entry = {
            id: id ?? `s${next++}`,
            name,
            category,
            username,
            publicKey: null,
            createdAt: date,
            updatedAt: date,
            versions: [{ id: 'v', createdAt: date }],
          };
          secrets = [...secrets.filter((s) => s.id !== entry.id), entry];
          return entry.id;
        },
        secret_delete: ({ id }) => {
          secrets = secrets.filter((s) => s.id !== id);
        },
        secret_reveal: () => ({ value: 's3cret', passphrase: null, notes: null }),
        secret_copy: () => 30,
        secret_copy_text: () => 30,
        password_generate: ({ recipe }) =>
          recipe.kind === 'passphrase' ? 'abeille-bijou-cactus-dauphin' : 'x7!generated-secret',
        'plugin:menu|new': ({ options }) => {
          menu = options.items;
          return [1, 'menu'];
        },
        'plugin:menu|popup': () => undefined,
        'plugin:resources|close': () => undefined,
        folder_save: ({ id, draft }) => {
          const found = folders.find((folder) => folder.id === id);
          // Seul ce dossier reçoit la couleur : l'héritage est l'affaire du cœur.
          if (found) Object.assign(found, draft, { tint: draft.color });
          return id;
        },
        'plugin:dialog|message': () => core.answer ?? 'Annuler',
        'plugin:window|is_maximized': () => false,
        'plugin:window|is_fullscreen': () => fullscreen,
        'plugin:window|set_fullscreen': ({ value }) => {
          fullscreen = value;
        },
      };
      let fullscreen = false;
      interface Item {
        text?: string;
        checked?: boolean;
        items?: Item[];
        handler?: { onmessage: (id: string) => void };
      }
      let menu: Item[] = [];
      const items = (list: Item[]): Item[] =>
        list.flatMap((item) => [item, ...items(item.items ?? [])]);
      Object.assign(window, {
        calls,
        choose: (text: string) =>
          items(menu)
            .find((item) => item.text === text)
            ?.handler?.onmessage(''),
        checked: () =>
          items(menu)
            .filter((item) => item.checked)
            .map((item) => item.text),
        /** Événement envoyé par le cœur à toute la fenêtre. */
        fire: (event: string, payload: unknown) =>
          events.get(event)?.forEach((id) => callbacks[id]({ event, id: 0, payload })),
        /** Fait parler le serveur : un texte est la sortie du terminal, un objet est un événement. */
        emit: (id: string, message: unknown) =>
          sessions.get(id)?.(
            typeof message === 'string' ? new TextEncoder().encode(message).buffer : message,
          ),
        __TAURI_INTERNALS__: {
          metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
          transformCallback: (callback: (message: unknown) => void) => callbacks.push(callback) - 1,
          invoke: async (name: string, args: object) => {
            calls.push({ name, args });
            if (core.failures?.[name]) throw core.failures[name];
            const { channel } = args as { channel?: { onmessage: (message: unknown) => void } };
            core.streams?.[name]?.forEach((message) => channel?.onmessage(message));
            return core.results?.[name] ?? commands[name]?.(args) ?? null;
          },
        },
      });
    },
    { core, empty: EMPTY },
  );
  await page.goto(`/#/${path}`);
  // Sur une machine lente, une touche envoyée avant l'affichage se perdrait.
  await page.locator('main').waitFor();
}

/** Arguments reçus par une commande, dans l'ordre des appels. */
export const received = (page: Page, name: string) =>
  page.evaluate(
    (name) =>
      (window as unknown as { calls: { name: string; args: Record<string, unknown> }[] }).calls
        .filter((call) => call.name === name)
        .map((call) => call.args),
    name,
  );

/** Message du serveur vers la dernière session ouverte, ou vers celle de rang `index`. */
export async function say(
  page: Page,
  message: string | SessionEvent,
  index = -1,
  opened: 'session_open' | 'files_open' | 'screen_open' = 'session_open',
): Promise<void> {
  const id = (await received(page, opened)).at(index)?.['id'];
  await page.evaluate(
    ([id, message]) =>
      (window as unknown as { emit: (id: unknown, message: unknown) => void }).emit(id, message),
    [id, message] as const,
  );
}

export const CONNECTED: SessionEvent = {
  kind: 'connected',
  info: {
    address: '192.0.2.1',
    username: 'admin',
    algorithm: 'ED25519',
    fingerprint: 'SHA256:abc',
    encrypted: true,
    via: [],
  },
};

export const fire = (page: Page, event: string, payload: unknown) =>
  page.evaluate(
    ([event, payload]) =>
      (window as unknown as { fire: (event: unknown, payload: unknown) => void }).fire(
        event,
        payload,
      ),
    [event, payload] as const,
  );
