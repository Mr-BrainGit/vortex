import { binarySize, uptimeText } from './units';

describe('unités', () => {
  // Intl sépare par des espaces insécables.
  const plain = (text: string) => text.replace(/\s/g, ' ');

  it('les tailles sont en unités binaires', () => {
    expect(plain(binarySize(0))).toBe('0 o');
    expect(plain(binarySize(1536))).toBe('1,5 Kio');
    expect(plain(binarySize(1024 ** 2 - 1))).toBe('1 Mio');
    expect(plain(binarySize(98 * 1024 ** 3))).toBe('98 Gio');
  });

  it('la durée garde ses deux plus grandes unités', () => {
    expect(uptimeText(212 * 86_400 + 3 * 3600)).toBe('212 j 3 h');
    expect(uptimeText(5 * 3600 + 12 * 60)).toBe('5 h 12 min');
    expect(uptimeText(59)).toBe('0 min');
  });
});
