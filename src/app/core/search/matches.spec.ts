import { matches } from './matches';

describe('matches', () => {
  it('ignore les accents et la casse', () => expect(matches('Clés SSH', 'cles')).toBe(true));
  it('accepte les mots dans le désordre', () =>
    expect(matches('Boîte à outils', 'outils boite')).toBe(true));
  it('accepte une recherche vide', () => expect(matches('Réglages', ' ')).toBe(true));
  it('refuse un mot absent', () => expect(matches('Réglages', 'ssh')).toBe(false));
});
