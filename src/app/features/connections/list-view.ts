import type { Server } from '../../core/state/library.store';
import { matchesNormalized } from '../../core/search/matches';

export type ListKind = 'all' | 'folder' | 'favorites' | 'recent';
export type SortKey = 'name' | 'host' | 'username' | 'path' | 'tags' | 'recent';

export interface Sort {
  readonly key: SortKey;
  readonly descending: boolean;
}

export interface ListQuery {
  readonly kind: ListKind;
  /** Dossier affiché et ses descendants. */
  readonly folders: ReadonlySet<string>;
  readonly search: string;
  readonly sort: Sort;
}

/** « web-2 » avant « web-10 », et 192.0.2.9 avant 192.0.2.10. */
const collator = new Intl.Collator('fr', { numeric: true, sensitivity: 'base' });

const VALUES: Readonly<Record<SortKey, (server: Server) => string>> = {
  name: ({ connection }) => connection.name,
  host: ({ connection }) => connection.host,
  username: ({ connection }) => connection.username ?? '',
  path: ({ path }) => path,
  tags: ({ connection }) => connection.tags.join(' '),
  recent: ({ connection }) => connection.lastSession?.startedAt ?? '',
};

export function listServers(servers: readonly Server[], query: ListQuery): readonly Server[] {
  const { kind, folders, search, sort } = query;
  const value = VALUES[sort.key];
  const direction = sort.descending ? -1 : 1;
  return servers
    .filter(({ connection, folder, text }) => {
      if (kind === 'folder' && !(folder && folders.has(folder.id))) return false;
      if (kind === 'favorites' && !connection.favorite) return false;
      if (kind === 'recent' && !connection.lastSession) return false;
      return !search || matchesNormalized(text, search);
    })
    .map((server) => ({ server, value: value(server) }))
    .sort((a, b) => {
      // Les valeurs vides restent en bas, quel que soit le sens du tri.
      if (!a.value !== !b.value) return a.value ? -1 : 1;
      return (
        direction * collator.compare(a.value, b.value) ||
        collator.compare(a.server.connection.name, b.server.connection.name)
      );
    })
    .map(({ server }) => server);
}
