export type Level = 'error' | 'warn' | 'info' | 'debug' | 'none';

export interface LogLine {
  /** Rang dans le journal, à partir de 1. */
  readonly number: number;
  readonly text: string;
  readonly level: Level;
}

const WORDS: readonly (readonly [Level, RegExp])[] = [
  ['error', /\b(?:error|err|erreur|fatal|critical|crit|panic|emerg|alert|severe)\b/i],
  ['warn', /\b(?:warning|warn|avertissement)\b/i],
  ['info', /\b(?:info|notice|information)\b/i],
  ['debug', /\b(?:debug|trace|verbose)\b/i],
];
/** Code de réponse d'un journal web : « "GET / HTTP/1.1" 502 ». */
const STATUS = /" ([1-5])\d\d /;

/**
 * Gravité d'une ligne, cherchée dans son début : plus loin, « error » fait souvent partie du message.
 * `none` si la ligne n'en dit rien.
 */
export function levelOf(text: string): Level {
  const start = text.slice(0, 120);
  let found: Level = 'none';
  let at = Infinity;
  for (const [level, pattern] of WORDS) {
    const index = start.search(pattern);
    if (index >= 0 && index < at) [found, at] = [level, index];
  }
  if (found !== 'none') return found;
  const status = STATUS.exec(text)?.[1];
  return status === '5' ? 'error' : status === '4' ? 'warn' : status ? 'info' : 'none';
}

/** Une ligne en retrait, comme une pile d'appels, prend la gravité de celle qui la précède. */
export function readLog(text: string): LogLine[] {
  const lines = text.split('\n');
  if (lines.at(-1) === '') lines.pop();
  let previous: Level = 'none';
  return lines.map((line, index) => {
    const follows = /^\s+\S/.test(line) || /^(Caused by|Traceback)\b/.test(line);
    const own = levelOf(line);
    const level = own === 'none' && follows ? previous : own;
    previous = level;
    return { number: index + 1, text: line, level };
  });
}

// eslint-disable-next-line no-control-regex
const COLORS = /\u001b\[[\d;]*m/g;

/** Ce qui change d'une occurrence à l'autre est remplacé, pour compter les messages semblables. */
export function pattern(text: string): string {
  return text
    .replace(COLORS, '')
    .replace(/\b[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}\b/gi, '…')
    .replace(/\b(?:0x)?(?=[a-f]*\d)[\da-f]{8,}\b/gi, '…')
    .replace(
      /^(?:[A-Z][a-z]{2} +\d+ [\d:]+|[[(]?\d{4}[-/]\d\d[-/]\d\d[T ]?[\d:.,]*(?:Z|[+-]\d\d:?\d\d)?[\])]?)\s*/,
      '',
    )
    .replace(/\d+(?:[.:]\d+)*/g, '…')
    .trim();
}

export interface Repeated {
  readonly text: string;
  readonly count: number;
  readonly level: Level;
}

/** Messages semblables qui reviennent le plus, au moins deux fois. */
export function repeated(lines: readonly LogLine[], limit = 8): Repeated[] {
  const found = new Map<string, { count: number; level: Level }>();
  for (const { text, level } of lines) {
    const key = pattern(text.slice(0, 400));
    if (!key || /^\s/.test(text)) continue;
    const known = found.get(key);
    if (known) known.count++;
    else found.set(key, { count: 1, level });
  }
  return [...found]
    .map(([text, rest]) => ({ text, ...rest }))
    .filter(({ count }) => count > 1)
    .sort((a, b) => b.count - a.count)
    .slice(0, limit);
}
