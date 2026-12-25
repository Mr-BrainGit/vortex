import { relativeTime } from './relative-time';

describe('relativeTime', () => {
  const now = Date.parse('2026-12-24T12:00:00Z');
  const cases: [string, string][] = [
    ['2026-12-24T11:59:40Z', 'à l’instant'],
    ['2026-12-24T11:55:00Z', 'il y a 5 minutes'],
    ['2026-12-24T09:00:00Z', 'il y a 3 heures'],
    ['2026-12-23T11:00:00Z', 'hier'],
    ['2026-11-02T11:00:00Z', '2 nov. 2026'],
    ['invalide', ''],
  ];
  for (const [iso, expected] of cases) {
    it(`${iso} donne « ${expected} »`, () => expect(relativeTime(iso, now)).toBe(expected));
  }
});
