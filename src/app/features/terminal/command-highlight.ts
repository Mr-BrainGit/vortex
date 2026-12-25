import type { IDecoration, IDisposable, IMarker, Terminal } from '@xterm/xterm';
import { type TokenKind, tokenize } from './command-line';

/** Au-delà, les couleurs des plus anciennes commandes sont retirées : la mémoire reste bornée. */
const MAX_DECORATIONS = 600;
/** Une commande plus longue n'est plus colorée : elle vient presque toujours d'un collage. */
const MAX_ROWS = 12;
/** Ctrl+R remplace l'invite par une recherche, qui n'est pas une commande. */
const SEARCH_HISTORY = '\x12';

/**
 * Colore la commande pendant la saisie. Le shell signale la fin de son invite (`OSC 133;B`) ; ce qui
 * suit à l'écran est la commande. Rien n'est envoyé au serveur ni gardé : seul l'affichage change.
 */
export class CommandHighlight implements IDisposable {
  private readonly listeners: IDisposable[];
  private prompt: { marker: IMarker; column: number } | null = null;
  private current: IDecoration[] = [];
  private past: IDecoration[] = [];
  private shown = '';
  private frame = 0;

  constructor(
    private readonly term: Terminal,
    private readonly color: (kind: TokenKind) => string | undefined,
  ) {
    this.listeners = [
      term.parser.registerOscHandler(133, (data) => {
        if (data.startsWith('B')) this.start();
        else if (data.startsWith('C')) this.stop();
        return true;
      }),
      term.onWriteParsed(() => this.schedule()),
      // Entrée lance la commande, mais ses dernières lettres peuvent encore être en route : un shell
      // qui reconnaît le collage le désactive juste après les avoir affichées.
      term.onData((data) => {
        const sent = /[\r\n]/.test(data) && !term.modes.bracketedPasteMode;
        if (sent || data === SEARCH_HISTORY) this.stop();
      }),
      term.parser.registerCsiHandler({ prefix: '?', final: 'l' }, (params) => {
        if (params.includes(2004)) this.stop();
        return false;
      }),
      // Les lignes ont pu être recoupées autrement, même sans nouveau texte.
      term.onResize(() => {
        this.shown = '';
        this.schedule();
      }),
    ];
  }

  dispose(): void {
    cancelAnimationFrame(this.frame);
    this.listeners.forEach((listener) => listener.dispose());
    this.forget();
    this.past.forEach((decoration) => decoration.dispose());
    this.past = [];
  }

  private start(): void {
    this.forget();
    if (this.term.buffer.active.type !== 'normal') return;
    const marker = this.term.registerMarker(0);
    if (marker) this.prompt = { marker, column: this.term.buffer.active.cursorX };
  }

  /** La commande est partie : ses couleurs restent, la suite de l'écran est la sortie du serveur. */
  private stop(): void {
    if (!this.prompt) return;
    this.paint();
    this.prompt.marker.dispose();
    this.prompt = null;
    this.shown = '';
    this.past.push(...this.current);
    this.current = [];
    this.past = this.past.filter((decoration) => !decoration.isDisposed);
    this.past
      .splice(0, Math.max(0, this.past.length - MAX_DECORATIONS))
      .forEach((decoration) => decoration.dispose());
  }

  private forget(): void {
    this.prompt?.marker.dispose();
    this.prompt = null;
    this.shown = '';
    this.erase();
  }

  private erase(): void {
    this.current.forEach((decoration) => decoration.dispose());
    this.current = [];
  }

  private schedule(): void {
    if (!this.prompt || this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.paint();
    });
  }

  private paint(): void {
    const buffer = this.term.buffer.active;
    if (!this.prompt || buffer.type !== 'normal') return;
    const { marker, column } = this.prompt;
    const cursor = buffer.baseY + buffer.cursorY;
    if (marker.isDisposed || cursor < marker.line || cursor - marker.line >= MAX_ROWS) {
      return this.erase();
    }
    // Un caractère large occupe deux cases : chaque caractère garde la sienne.
    let text = '';
    const cells: { row: number; x: number; width: number; plain: boolean }[] = [];
    for (let row = marker.line; row <= cursor || buffer.getLine(row)?.isWrapped; row++) {
      const line = buffer.getLine(row);
      if (!line || row - marker.line >= MAX_ROWS) break;
      for (let x = row === marker.line ? column : 0; x < line.length; x++) {
        const cell = line.getCell(x);
        if (!cell?.getWidth()) continue;
        const chars = cell.getChars() || ' ';
        const spot = { row, x, width: cell.getWidth(), plain: cell.isFgDefault() };
        cells.push(...Array<typeof spot>(chars.length).fill(spot));
        text += chars;
      }
    }
    const key = `${marker.line}:${text.trimEnd()}`;
    if (key === this.shown && this.current.every((decoration) => !decoration.isDisposed)) return;
    this.shown = key;
    this.erase();
    for (const token of tokenize(text.trimEnd())) {
      const color = this.color(token.kind);
      if (!color) continue;
      for (let at = token.start; at < token.end;) {
        const first = cells[at];
        let last = first;
        let next = at + 1;
        while (
          next < token.end &&
          cells[next].row === first.row &&
          cells[next].plain === first.plain
        )
          last = cells[next++];
        at = next;
        // Une couleur choisie par le shell, comme une suggestion en gris, reste la sienne.
        if (!first.plain) continue;
        const line = this.term.registerMarker(first.row - cursor);
        const decoration =
          line &&
          this.term.registerDecoration({
            marker: line,
            x: first.x,
            width: last.x + last.width - first.x,
            foregroundColor: color,
          });
        if (!decoration) continue;
        // Un repère sans décoration resterait en mémoire.
        decoration.onDispose(() => line.dispose());
        this.current.push(decoration);
      }
    }
  }
}
