import type { Server } from '../../core/state/library.store';
import { normalize } from '../../core/search/matches';
import { listServers, type ListQuery } from './list-view';

const server = (name: string, host: string, folderId: string | null = null, favorite = false) =>
  ({
    connection: { name, host, username: null, tags: [], favorite, lastSession: null },
    folder: folderId && { id: folderId },
    path: folderId ?? '',
    text: normalize(`${name} ${host} ${folderId ?? ''}`),
  }) as unknown as Server;

const servers = [
  server('web-10', '192.0.2.10', 'PROD'),
  server('web-2', '192.0.2.9', 'PROD', true),
  server('Élan', '192.0.2.100'),
];
const names = (query: Partial<ListQuery>) =>
  listServers(servers, {
    kind: 'all',
    folders: new Set(),
    search: '',
    sort: { key: 'name', descending: false },
    ...query,
  }).map(({ connection }) => connection.name);

describe('listServers', () => {
  it('trie les nombres et les accents comme on les lit', () => {
    expect(names({})).toEqual(['Élan', 'web-2', 'web-10']);
    expect(names({ sort: { key: 'host', descending: false } })).toEqual([
      'web-2',
      'web-10',
      'Élan',
    ]);
  });
  it('garde les valeurs vides en bas dans les deux sens', () => {
    expect(names({ sort: { key: 'path', descending: false } }).at(-1)).toBe('Élan');
    expect(names({ sort: { key: 'path', descending: true } }).at(-1)).toBe('Élan');
  });
  it('filtre par dossier, favori et sessions', () => {
    expect(names({ kind: 'folder', folders: new Set(['PROD']) })).toEqual(['web-2', 'web-10']);
    expect(names({ kind: 'favorites' })).toEqual(['web-2']);
    expect(names({ kind: 'recent' })).toEqual([]);
  });
  it('cherche dans le nom, l’hôte et le dossier', () => {
    expect(names({ search: 'elan' })).toEqual(['Élan']);
    expect(names({ search: 'prod .10' })).toEqual(['web-10']);
  });
  it('filtre et trie 1 000 connexions sans attente visible', () => {
    const many = Array.from({ length: 1000 }, (_, i) =>
      server(`srv-${i}`, `192.0.2.${i % 255}`, 'PROD'),
    );
    const start = performance.now();
    const result = listServers(many, {
      kind: 'all',
      folders: new Set(),
      search: 'srv 9',
      sort: { key: 'host', descending: true },
    });
    expect(result.length).toBeGreaterThan(100);
    expect(performance.now() - start).toBeLessThan(100);
  });
});
