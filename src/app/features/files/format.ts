import type { FileEntry } from '../../core/ipc/bindings/FileEntry';

const number = new Intl.NumberFormat('fr', { maximumFractionDigits: 1 });
const whole = new Intl.NumberFormat('fr', { maximumFractionDigits: 0 });

/** Unités décimales, comme le Finder. */
export function sizeText(bytes: number): string {
  if (bytes < 1000) return `${bytes} o`;
  const units = ['ko', 'Mo', 'Go', 'To', 'Po'];
  let value = bytes;
  let unit = -1;
  // 999 950 octets s'arrondissent à 1 Mo, pas à 1 000 ko.
  while (value >= 999.95 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  return `${(value < 100 ? number : whole).format(value)} ${units[unit]}`;
}

const recent = new Intl.DateTimeFormat('fr', {
  day: 'numeric',
  month: 'short',
  hour: '2-digit',
  minute: '2-digit',
});
const old = new Intl.DateTimeFormat('fr', { day: 'numeric', month: 'short', year: 'numeric' });

export function dateText(seconds: number | null, now = new Date()): string {
  if (seconds === null) return '';
  const date = new Date(seconds * 1000);
  return (date.getFullYear() === now.getFullYear() ? recent : old).format(date);
}

const TRIPLETS = ['---', '--x', '-w-', '-wx', 'r--', 'r-x', 'rw-', 'rwx'];

/** « rwxr-xr-x », comme `ls`, bits spéciaux compris. */
export function rightsText(mode: number): string {
  const triplets = [mode >> 6, mode >> 3, mode].map((bits) => TRIPLETS[bits & 7]);
  const special = [mode & 0o4000, mode & 0o2000, mode & 0o1000];
  return triplets
    .map((text, index) => {
      if (!special[index]) return text;
      const letter = index === 2 ? 't' : 's';
      return text.slice(0, 2) + (text[2] === 'x' ? letter : letter.toUpperCase());
    })
    .join('');
}

export function modeText({ mode, kind, link }: FileEntry): string {
  if (mode === null) return '';
  return (link ? 'l' : kind === 'folder' ? 'd' : '-') + rightsText(mode);
}

/** « 45 s », « 3 min », « 1 h 20 ». */
export function durationText(seconds: number): string {
  if (seconds < 60) return `${seconds} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`;
}

export type SortKey = 'name' | 'size' | 'modified' | 'mode';
export interface Sort {
  readonly key: SortKey;
  readonly descending: boolean;
}

const collator = new Intl.Collator('fr', { numeric: true, sensitivity: 'base' });

/** Les dossiers d'abord, puis le tri demandé. À égalité, le nom départage. */
export function sortEntries(entries: readonly FileEntry[], { key, descending }: Sort): FileEntry[] {
  const names = (a: FileEntry, b: FileEntry) =>
    collator.compare(a.name, b.name) || (a.name < b.name ? -1 : 1);
  const compare =
    key === 'name'
      ? names
      : (a: FileEntry, b: FileEntry) => (a[key] ?? 0) - (b[key] ?? 0) || names(a, b);
  const folder = (entry: FileEntry) => Number(entry.kind !== 'folder');
  return [...entries].sort(
    (a, b) => folder(a) - folder(b) || (descending ? -compare(a, b) : compare(a, b)),
  );
}
