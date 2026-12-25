import type { FolderNode } from '../../core/ipc/bindings/FolderNode';
import type { Server } from '../../core/state/library.store';

export type TreeRow =
  | {
      readonly kind: 'folder';
      readonly id: string;
      readonly depth: number;
      readonly parentId: string | null;
      readonly folder: FolderNode;
      readonly expandable: boolean;
      readonly expanded: boolean;
    }
  | {
      readonly kind: 'server';
      readonly id: string;
      readonly depth: number;
      readonly parentId: string;
      readonly server: Server;
    };

/** `Map.groupBy` manque aux WebView de macOS avant la version 14.4. */
function groupBy<K, T>(items: readonly T[], key: (item: T) => K): ReadonlyMap<K, T[]> {
  const groups = new Map<K, T[]>();
  for (const item of items) {
    const group = groups.get(key(item));
    if (group) group.push(item);
    else groups.set(key(item), [item]);
  }
  return groups;
}

/**
 * Lignes visibles : un dossier ouvert montre ses sous-dossiers, puis ses connexions.
 * La liste reçue place chaque parent avant ses enfants. Les connexions sans dossier
 * n'apparaissent que dans « Toutes les connexions ».
 */
export function treeRows(
  folders: readonly FolderNode[],
  servers: readonly Server[],
  expanded: ReadonlySet<string>,
): readonly TreeRow[] {
  const children = groupBy(folders, (folder) => folder.parentId);
  const inside = groupBy(
    servers.filter((server) => server.folder),
    (server) => server.folder!.id,
  );
  const rows: TreeRow[] = [];

  const visit = (folder: FolderNode) => {
    const own = children.get(folder.id) ?? [];
    const connections = inside.get(folder.id) ?? [];
    const open = expanded.has(folder.id);
    rows.push({
      kind: 'folder',
      id: folder.id,
      depth: folder.depth,
      parentId: folder.parentId,
      folder,
      expandable: own.length + connections.length > 0,
      expanded: open,
    });
    if (!open) return;
    own.forEach(visit);
    for (const server of connections) {
      rows.push({
        kind: 'server',
        id: server.connection.id,
        depth: folder.depth + 1,
        parentId: folder.id,
        server,
      });
    }
  };
  children.get(null)?.forEach(visit);
  return rows;
}
