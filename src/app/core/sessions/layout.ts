import type { SplitDirection } from '../ipc/bindings/SplitDirection';

/** Disposition d'un onglet : un arbre dont les feuilles sont des panneaux. Fonctions pures. */
export type Layout =
  | { readonly kind: 'pane'; readonly id: string }
  | {
      readonly kind: 'split';
      readonly direction: SplitDirection;
      /** Part du premier côté, entre 0 et 1. */
      readonly ratio: number;
      readonly first: Layout;
      readonly second: Layout;
    };

/** Position en fractions de l'onglet. */
export interface Rect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

export interface Divider extends Rect {
  /** Chemin vers la division : `0` pour le premier côté, `1` pour le second. */
  readonly path: string;
  readonly direction: SplitDirection;
  readonly ratio: number;
}

export type Side = 'left' | 'right' | 'up' | 'down';

export const MAX_PANES = 16;
const [MIN_RATIO, MAX_RATIO] = [0.1, 0.9];
const WHOLE: Rect = { x: 0, y: 0, width: 1, height: 1 };

export const pane = (id: string): Layout => ({ kind: 'pane', id });

export function paneIds(layout: Layout): string[] {
  return layout.kind === 'pane'
    ? [layout.id]
    : [...paneIds(layout.first), ...paneIds(layout.second)];
}

export function splitPane(
  layout: Layout,
  id: string,
  direction: SplitDirection,
  added: string,
): Layout {
  if (layout.kind === 'pane') {
    if (layout.id !== id) return layout;
    return { kind: 'split', direction, ratio: 0.5, first: layout, second: pane(added) };
  }
  return {
    ...layout,
    first: splitPane(layout.first, id, direction, added),
    second: splitPane(layout.second, id, direction, added),
  };
}

/** L'autre côté de la division prend toute la place. `null` s'il ne reste rien. */
export function removePane(layout: Layout, id: string): Layout | null {
  if (layout.kind === 'pane') return layout.id === id ? null : layout;
  const [first, second] = [removePane(layout.first, id), removePane(layout.second, id)];
  return first && second ? { ...layout, first, second } : (first ?? second);
}

export function resize(layout: Layout, path: string, ratio: number): Layout {
  if (layout.kind === 'pane') return layout;
  if (!path) return { ...layout, ratio: Math.min(MAX_RATIO, Math.max(MIN_RATIO, ratio)) };
  const side = path[0] === '0' ? 'first' : 'second';
  return { ...layout, [side]: resize(layout[side], path.slice(1), ratio) };
}

export function place(
  layout: Layout,
  area: Rect = WHOLE,
  path = '',
): { panes: ReadonlyMap<string, Rect>; dividers: readonly Divider[] } {
  if (layout.kind === 'pane') return { panes: new Map([[layout.id, area]]), dividers: [] };
  const [a, b] = divide(area, layout.direction, layout.ratio);
  const first = place(layout.first, a, `${path}0`);
  const second = place(layout.second, b, `${path}1`);
  const { direction, ratio } = layout;
  return {
    panes: new Map([...first.panes, ...second.panes]),
    dividers: [{ ...area, path, direction, ratio }, ...first.dividers, ...second.dividers],
  };
}

function divide(area: Rect, direction: SplitDirection, ratio: number): [Rect, Rect] {
  const { x, y, width, height } = area;
  return direction === 'row'
    ? [
        { x, y, width: width * ratio, height },
        { x: x + width * ratio, y, width: width * (1 - ratio), height },
      ]
    : [
        { x, y, width, height: height * ratio },
        { x, y: y + height * ratio, width, height: height * (1 - ratio) },
      ];
}

/** Grille équilibrée, plus large que haute. */
export function grid(ids: readonly string[]): Layout {
  const columns = Math.ceil(Math.sqrt(ids.length));
  const rows: Layout[] = [];
  for (let i = 0; i < ids.length; i += columns) {
    rows.push(chain(ids.slice(i, i + columns).map(pane), 'row'));
  }
  return chain(rows, 'column');
}

function chain(layouts: readonly Layout[], direction: SplitDirection): Layout {
  const [first, ...rest] = layouts;
  if (!rest.length) return first;
  const ratio = 1 / layouts.length;
  return { kind: 'split', direction, ratio, first, second: chain(rest, direction) };
}

/** Panneau voisin le plus proche dans une direction. */
export function neighbour(layout: Layout, id: string, side: Side): string | null {
  const { panes } = place(layout);
  const from = panes.get(id);
  if (!from) return null;
  const horizontal = side === 'left' || side === 'right';
  const forward = side === 'right' || side === 'down';
  const start = (r: Rect) => (horizontal ? r.x : r.y);
  const end = (r: Rect) => start(r) + (horizontal ? r.width : r.height);
  const middle = (r: Rect) => (horizontal ? r.y + r.height / 2 : r.x + r.width / 2);
  let best: { id: string; distance: number } | null = null;
  for (const [other, rect] of panes) {
    const gap = forward ? start(rect) - end(from) : start(from) - end(rect);
    if (other === id || gap < -1e-6) continue;
    const distance = gap * 10 + Math.abs(middle(rect) - middle(from));
    if (!best || distance < best.distance) best = { id: other, distance };
  }
  return best?.id ?? null;
}
