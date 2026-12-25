const number = new Intl.NumberFormat('fr', { maximumFractionDigits: 1 });
const whole = new Intl.NumberFormat('fr', { maximumFractionDigits: 0 });

/** Unités binaires, comme `free -h` et `df -h`. */
export function binarySize(bytes: number): string {
  const units = ['o', 'Kio', 'Mio', 'Gio', 'Tio', 'Pio'];
  let unit = 0;
  // 1 023,96 Kio s'arrondissent à 1 Mio.
  while (bytes >= 1023.95 && unit < units.length - 1) {
    bytes /= 1024;
    unit++;
  }
  return `${(bytes < 100 && unit ? number : whole).format(bytes)} ${units[unit]}`;
}

export const milliseconds = (value: number) => `${(value < 10 ? number : whole).format(value)} ms`;

/** « 212 j 3 h », « 5 h 12 min », « 4 min ». */
export function uptimeText(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);
  if (days) return `${days} j ${hours % 24} h`;
  return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
}
