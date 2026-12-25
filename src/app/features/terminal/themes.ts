import type { ITheme } from '@xterm/xterm';
import type { TerminalTheme } from '../../core/ipc/bindings/TerminalTheme';
import type { TokenKind } from './command-line';

const NAMES = [
  'black',
  'red',
  'green',
  'yellow',
  'blue',
  'magenta',
  'cyan',
  'white',
  'brightBlack',
  'brightRed',
  'brightGreen',
  'brightYellow',
  'brightBlue',
  'brightMagenta',
  'brightCyan',
  'brightWhite',
] as const;

/** Fond, texte et sélection, puis les 16 couleurs dans l'ordre ANSI. */
function palette(background: string, foreground: string, selection: string, ansi: string): ITheme {
  const colors = ansi.split(' ').map((color) => `#${color}`);
  return {
    background,
    foreground,
    cursor: foreground,
    cursorAccent: background,
    selectionBackground: selection,
    ...Object.fromEntries(NAMES.map((name, i) => [name, colors[i]])),
  };
}

const SOLARIZED =
  '073642 dc322f 859900 b58900 268bd2 d33682 2aa198 eee8d5 002b36 cb4b16 586e75 657b83 839496 6c71c4 93a1a1 fdf6e3';

/** Toutes sombres : un terminal garde son fond, quel que soit le thème de l'application. */
const THEMES: Readonly<Record<TerminalTheme, ITheme>> = {
  vortex: palette(
    '#16181d',
    '#e3e5ea',
    '#3a4356',
    '3a3e48 ff7a72 5fd787 f5c04a 6cb2ff d9a0f0 5fd0e0 d3d6dd 858b99 ff9c96 8aeaa6 ffd98a 8cc4ff ecc4fa 92e4ef ffffff',
  ),
  solarized_dark: palette('#002b36', '#839496', '#1c4a56', SOLARIZED),
  nord: palette(
    '#2e3440',
    '#d8dee9',
    '#4c566a',
    '3b4252 bf616a a3be8c ebcb8b 81a1c1 b48ead 88c0d0 e5e9f0 4c566a bf616a a3be8c ebcb8b 81a1c1 b48ead 8fbcbb eceff4',
  ),
  dracula: palette(
    '#282a36',
    '#f8f8f2',
    '#44475a',
    '21222c ff5555 50fa7b f1fa8c bd93f9 ff79c6 8be9fd f8f8f2 6272a4 ff6e6e 69ff94 ffffa5 d6acff ff92df a4ffff ffffff',
  ),
};

const TOKENS: Readonly<Record<TokenKind, keyof ITheme>> = {
  command: 'brightGreen',
  keyword: 'magenta',
  option: 'cyan',
  string: 'yellow',
  variable: 'brightMagenta',
  operator: 'brightCyan',
  comment: 'brightBlack',
};

export function terminalTheme(name: TerminalTheme): ITheme {
  return THEMES[name];
}

/** Couleur d'un élément de la commande en cours, prise dans la même palette. */
export function tokenColor(name: TerminalTheme, kind: TokenKind): string {
  return THEMES[name][TOKENS[kind]] as string;
}
