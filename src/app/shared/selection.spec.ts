import { signal } from '@angular/core';
import { Selection } from './selection';

describe('Selection', () => {
  const order = signal(['a', 'b', 'c', 'd']);
  let selection: Selection;
  beforeEach(() => {
    order.set(['a', 'b', 'c', 'd']);
    selection = new Selection(order);
  });
  const ids = () => [...selection.ids()];

  it('étend depuis la dernière ligne choisie, dans les deux sens', () => {
    selection.only('c');
    selection.extend('d');
    expect(ids()).toEqual(['c', 'd']);
    selection.extend('a');
    expect(ids()).toEqual(['a', 'b', 'c']);
  });
  it('ajoute et retire une ligne', () => {
    selection.only('a');
    selection.toggle('c');
    expect(ids()).toEqual(['a', 'c']);
    selection.toggle('a');
    expect(ids()).toEqual(['c']);
  });
  it('oublie une ligne qui n’est plus affichée', () => {
    selection.all();
    order.set(['b']);
    expect(ids()).toEqual(['b']);
    expect(selection.active()).toBe(-1);
  });
});
