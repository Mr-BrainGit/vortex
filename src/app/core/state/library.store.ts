import { computed, inject } from '@angular/core';
import { patchState, signalStore, withComputed, withMethods, withState } from '@ngrx/signals';
import { Notices } from '../errors/notices';
import type { Connection } from '../ipc/bindings/Connection';
import type { FolderNode } from '../ipc/bindings/FolderNode';
import { CoreApi } from '../ipc/core-api';
import { normalize } from '../search/matches';

/** Une connexion, son dossier et le texte dans lequel la recherche s'effectue. */
export interface Server {
  readonly connection: Connection;
  readonly folder: FolderNode | null;
  /** « PRODUCTION / Kubernetes », vide à la racine. */
  readonly path: string;
  readonly text: string;
}

interface LibraryState {
  folders: readonly FolderNode[];
  connections: readonly Connection[];
  loaded: boolean;
}

/** Dossiers et connexions. Rust reste la référence : chaque modification est suivie d'une relecture. */
export const LibraryStore = signalStore(
  { providedIn: 'root' },
  withState<LibraryState>({ folders: [], connections: [], loaded: false }),
  withComputed(({ folders, connections }) => {
    const folderById = computed(() => new Map(folders().map((folder) => [folder.id, folder])));
    const paths = computed(() => {
      const known = new Map<string, string>();
      // Un parent précède toujours ses enfants dans la liste reçue.
      for (const folder of folders()) {
        const parent = folder.parentId && known.get(folder.parentId);
        known.set(folder.id, parent ? `${parent} / ${folder.name}` : folder.name);
      }
      return known;
    });
    const servers = computed<readonly Server[]>(() =>
      connections().map((connection) => {
        const folder = (connection.folderId && folderById().get(connection.folderId)) || null;
        const path = folder ? (paths().get(folder.id) ?? '') : '';
        const { name, host, username, description, tags } = connection;
        return {
          connection,
          folder,
          path,
          text: normalize([name, host, username, path, description, ...tags].join(' ')),
        };
      }),
    );
    return {
      folderById,
      paths,
      servers,
      serverById: computed(
        () => new Map(servers().map((server) => [server.connection.id, server])),
      ),
      favoriteCount: computed(
        () => connections().filter((connection) => connection.favorite).length,
      ),
    };
  }),
  withMethods((store, api = inject(CoreApi), notices = inject(Notices)) => {
    const load = async () => patchState(store, { ...(await api.library()), loaded: true });
    return {
      async load(): Promise<void> {
        await load().catch((cause: unknown) => notices.report(cause));
      },

      /** Relit la bibliothèque après `change`. L'erreur éventuelle revient à l'appelant. */
      async apply<T>(change: (api: CoreApi) => Promise<T>): Promise<T> {
        const result = await change(api);
        await load();
        return result;
      },

      /** Le dossier et tous ses descendants. */
      subtree(id: string): ReadonlySet<string> {
        const ids = new Set([id]);
        for (const folder of store.folders()) {
          if (folder.parentId && ids.has(folder.parentId)) ids.add(folder.id);
        }
        return ids;
      },
    };
  }),
);
