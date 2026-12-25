/** Débit d'un transfert, lissé pour que le temps restant ne saute pas à chaque mesure. */
export interface Pace {
  readonly at: number;
  readonly bytes: number;
  /** Octets par seconde. `null` avant la première mesure. */
  readonly speed: number | null;
}

export const INITIAL_PACE: Pace = { at: 0, bytes: 0, speed: null };
const INTERVAL = 500;
const WEIGHT = 0.3;

export function measure(pace: Pace, bytes: number, now: number): Pace {
  if (!pace.at) return { at: now, bytes, speed: null };
  const elapsed = now - pace.at;
  if (elapsed < INTERVAL) return pace;
  const latest = (Math.max(0, bytes - pace.bytes) * 1000) / elapsed;
  const speed = pace.speed === null ? latest : pace.speed + (latest - pace.speed) * WEIGHT;
  return { at: now, bytes, speed };
}

/** Secondes restantes, ou `null` si elles ne peuvent pas être estimées. */
export function remaining(pace: Pace, bytesLeft: number): number | null {
  return pace.speed && pace.speed > 1 ? Math.ceil(bytesLeft / pace.speed) : null;
}
