import type { Color } from '../ipc/bindings/Color';
import type { MenuEntry } from '../window/native';

/** Dans l'ordre où elles sont proposées. */
export const COLOR_NAMES: Readonly<Record<Color, string>> = {
  red: 'Rouge',
  orange: 'Orange',
  amber: 'Ambre',
  green: 'Vert',
  teal: 'Turquoise',
  blue: 'Bleu',
  violet: 'Violet',
  pink: 'Rose',
  grey: 'Gris',
};

/** `none` nomme la couleur prise sans choix. `current` est `undefined` si la sélection en mêle plusieurs. */
export function colorMenu(
  none: string,
  current: Color | null | undefined,
  pick: (color: Color | null) => void,
): MenuEntry {
  const entry = (label: string, color: Color | null) => ({
    label,
    checked: color === current,
    run: () => pick(color),
  });
  return {
    label: 'Couleur',
    items: [
      entry(none, null),
      'separator',
      ...Object.entries(COLOR_NAMES).map(([color, label]) => entry(label, color as Color)),
    ],
  };
}
