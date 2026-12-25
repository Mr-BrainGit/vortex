const UNITS: readonly (readonly [Intl.RelativeTimeFormatUnit, number])[] = [
  ['day', 86_400],
  ['hour', 3_600],
  ['minute', 60],
];

const relative = new Intl.RelativeTimeFormat('fr', { numeric: 'auto' });
const absolute = new Intl.DateTimeFormat('fr', { day: 'numeric', month: 'short', year: 'numeric' });

/** « il y a 5 minutes », « hier », puis la date au-delà d'une semaine. */
export function relativeTime(iso: string, now = Date.now()): string {
  const date = new Date(iso);
  const seconds = (now - date.getTime()) / 1000;
  if (Number.isNaN(seconds)) return '';
  if (seconds > 7 * 86_400) return absolute.format(date);
  for (const [unit, size] of UNITS) {
    if (seconds >= size) return relative.format(-Math.floor(seconds / size), unit);
  }
  return 'à l’instant';
}
