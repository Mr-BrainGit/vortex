type Rgb = readonly [number, number, number];

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];

function parse(hex: string): Rgb | null {
  const match = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex);
  return match ? [parseInt(match[1], 16), parseInt(match[2], 16), parseInt(match[3], 16)] : null;
}

const format = (rgb: Rgb) =>
  `#${rgb.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')}`;

const mix = (from: Rgb, to: Rgb, amount: number): Rgb => [
  from[0] + (to[0] - from[0]) * amount,
  from[1] + (to[1] - from[1]) * amount,
  from[2] + (to[2] - from[2]) * amount,
];

function luminance(rgb: Rgb): number {
  const [r, g, b] = rgb.map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function ratio(a: Rgb, b: Rgb): number {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
}

/** Rapport de contraste WCAG entre deux couleurs `#rrggbb`. */
export function contrast(a: string, b: string): number {
  const [x, y] = [parse(a), parse(b)];
  return x && y ? ratio(x, y) : 1;
}

/** Rapproche `color` de `target` jusqu'au contraste demandé avec `against`. */
function reach(color: Rgb, target: Rgb, against: Rgb, minimum: number): Rgb {
  for (let amount = 0; amount < 1; amount += 0.02) {
    const candidate = mix(color, target, amount);
    // Arrondi avant la mesure : c'est la couleur réellement affichée.
    const shown = parse(format(candidate)) ?? candidate;
    if (ratio(shown, against) >= minimum) return shown;
  }
  return target;
}

export interface AccentTokens {
  /** Fond des boutons et des lignes sélectionnées. */
  accent: string;
  /** Texte posé sur ce fond. */
  onAccent: string;
  /** Accent utilisé comme texte ou icône sur la surface. */
  accentInk: string;
}

/**
 * Adapte l'accent du système pour que ses textes restent lisibles (4,5:1).
 * Un accent clair, comme le jaune, garde sa teinte et reçoit un texte noir.
 */
export function accentTokens(systemAccent: string, surface: string): AccentTokens | null {
  const [accent, background] = [parse(systemAccent), parse(surface)];
  if (!accent || !background) return null;
  const light = ratio(accent, WHITE) < 3;
  return {
    accent: format(light ? accent : reach(accent, BLACK, WHITE, 4.5)),
    onAccent: light ? '#000000' : '#ffffff',
    accentInk: format(reach(accent, luminance(background) > 0.18 ? BLACK : WHITE, background, 4.5)),
  };
}
