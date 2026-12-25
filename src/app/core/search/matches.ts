/** Minuscules et sans accents, pour comparer ce que l'on tape à ce que l'on voit. */
export const normalize = (text: string) =>
  text
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .toLowerCase();

/** Chaque mot saisi doit apparaître. `target` est déjà normalisé. */
export function matchesNormalized(target: string, query: string): boolean {
  return normalize(query)
    .split(/\s+/)
    .every((word) => target.includes(word));
}

export const matches = (label: string, query: string) => matchesNormalized(normalize(label), query);
