import type { FileEntry } from '../../core/ipc/bindings/FileEntry';
import { dateText, durationText, modeText, rightsText, sizeText, sortEntries } from './format';

const entry = (name: string, patch: Partial<FileEntry> = {}): FileEntry => ({
  name,
  kind: 'file',
  link: false,
  hidden: false,
  size: 0,
  modified: null,
  mode: 0o644,
  ...patch,
});
const plain = (text: string) => text.replace(/[\u00a0\u202f]/g, ' ');

describe('affichage des fichiers', () => {
  it('écrit les tailles comme le Finder', () => {
    expect([0, 999, 3100, 48_200_000, 127_400_000, 999_950].map((n) => plain(sizeText(n)))).toEqual(
      ['0 o', '999 o', '3,1 ko', '48,2 Mo', '127 Mo', '1 Mo'],
    );
  });

  it('écrit les droits comme ls', () => {
    expect(rightsText(0o755)).toBe('rwxr-xr-x');
    expect(rightsText(0o4755)).toBe('rwsr-xr-x');
    expect(rightsText(0o1777)).toBe('rwxrwxrwt');
    expect(rightsText(0o2640)).toBe('rw-r-S---');
    expect(modeText(entry('d', { kind: 'folder', mode: 0o700 }))).toBe('drwx------');
    expect(modeText(entry('f', { mode: null }))).toBe('');
  });

  it('montre l’heure cette année, l’année sinon', () => {
    const now = new Date(2026, 11, 25);
    expect(dateText(new Date(2026, 11, 24, 14, 2).getTime() / 1000, now)).toContain('14:02');
    expect(dateText(new Date(2024, 0, 2).getTime() / 1000, now)).toContain('2024');
    expect([5, 170, 4800].map(durationText)).toEqual(['5 s', '3 min', '1 h 20']);
  });

  it('garde les dossiers en tête, quel que soit le sens du tri', () => {
    const list = [
      entry('b10', { size: 1 }),
      entry('b2', { size: 5 }),
      entry('Été', { kind: 'folder' }),
      entry('a', { size: 5 }),
    ];
    const names = (key: 'name' | 'size', descending: boolean) =>
      sortEntries(list, { key, descending }).map(({ name }) => name);
    expect(names('name', false)).toEqual(['Été', 'a', 'b2', 'b10']);
    expect(names('name', true)).toEqual(['Été', 'b10', 'b2', 'a']);
    expect(names('size', false)).toEqual(['Été', 'b10', 'a', 'b2']);
  });
});
