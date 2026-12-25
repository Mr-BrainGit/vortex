import { grid, neighbour, pane, paneIds, place, removePane, resize, splitPane } from './layout';

describe('disposition des panneaux', () => {
  // a | b
  //   | c
  const layout = splitPane(splitPane(pane('a'), 'a', 'row', 'b'), 'b', 'column', 'c');

  it('divise puis rend la place au voisin', () => {
    expect(paneIds(layout)).toEqual(['a', 'b', 'c']);
    expect(place(layout).panes.get('c')).toEqual({ x: 0.5, y: 0.5, width: 0.5, height: 0.5 });
    expect(removePane(layout, 'b')).toEqual(splitPane(pane('a'), 'a', 'row', 'c'));
    expect(removePane(pane('a'), 'a')).toBeNull();
  });

  it('redimensionne la bonne division, sans jamais faire disparaître un panneau', () => {
    const { dividers } = place(layout);
    expect(dividers.map((d) => d.path)).toEqual(['', '1']);
    expect(place(resize(layout, '1', 0.25)).panes.get('b')?.height).toBe(0.25);
    expect(place(resize(layout, '', 5)).panes.get('a')?.width).toBe(0.9);
  });

  it('se parcourt dans les quatre directions', () => {
    expect(neighbour(layout, 'a', 'right')).toBe('b');
    expect(neighbour(layout, 'b', 'down')).toBe('c');
    expect(neighbour(layout, 'c', 'left')).toBe('a');
    expect(neighbour(layout, 'a', 'up')).toBeNull();
  });

  it('répartit plusieurs serveurs en parts égales', () => {
    const { panes } = place(grid(['1', '2', '3', '4', '5', '6']));
    for (const rect of panes.values()) {
      expect(rect.width).toBeCloseTo(1 / 3);
      expect(rect.height).toBeCloseTo(1 / 2);
    }
    expect(grid(['1'])).toEqual(pane('1'));
  });
});
