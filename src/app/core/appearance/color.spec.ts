import { accentTokens, contrast } from './color';

describe('accentTokens', () => {
  // Accents proposés par macOS et Windows, dont les plus difficiles.
  const accents = [
    '#007aff',
    '#ffc600',
    '#ff5257',
    '#62ba46',
    '#8c8c8c',
    '#0078d4',
    '#000000',
    '#ffffff',
  ];
  const floors = ['#e6e7ec', '#3c3c41', '#eff2f6', '#373737'];

  for (const accent of accents) {
    for (const floor of floors) {
      it(`garde des textes lisibles avec ${accent} sur ${floor}`, () => {
        const tokens = accentTokens(accent, floor)!;
        expect(contrast(tokens.accent, tokens.onAccent)).toBeGreaterThanOrEqual(4.5);
        expect(contrast(tokens.accentInk, floor)).toBeGreaterThanOrEqual(4.5);
      });
    }
  }

  it('ignore une couleur illisible', () => {
    expect(accentTokens('rouge', '#ffffff')).toBeNull();
  });
});
