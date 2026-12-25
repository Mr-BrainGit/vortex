import type { FolderNode } from '../../core/ipc/bindings/FolderNode';
import type { Server } from '../../core/state/library.store';
import { treeRows } from './tree-rows';

const folder = (id: string, parentId: string | null, depth: number) =>
  ({ id, parentId, depth, name: id }) as FolderNode;
const [a, b, c, d] = [
  folder('a', null, 0),
  folder('b', 'a', 1),
  folder('c', 'b', 2),
  folder('d', null, 0),
];
const server = (id: string, folder: FolderNode | null) =>
  ({ connection: { id }, folder }) as Server;
const servers = [server('racine', null), server('1', a), server('2', c)];
const ids = (...open: string[]) =>
  treeRows([a, b, c, d], servers, new Set(open)).map((row) => row.id);

describe('treeRows', () => {
  it('ne montre que les dossiers racine au départ', () => expect(ids()).toEqual(['a', 'd']));
  it('place les sous-dossiers avant les connexions', () =>
    expect(ids('a')).toEqual(['a', 'b', '1', 'd']));
  it('cache ce qu’un ancêtre fermé contient', () => expect(ids('b', 'c')).toEqual(['a', 'd']));
  it('ouvre toute la profondeur', () => {
    expect(ids('a', 'b', 'c')).toEqual(['a', 'b', 'c', '2', '1', 'd']);
  });
  it('ne rend ouvrables que les dossiers non vides', () => {
    const rows = treeRows([a, b, c, d], servers, new Set());
    expect(rows.map((row) => row.kind === 'folder' && row.expandable)).toEqual([true, false]);
  });
});
