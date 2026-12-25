export type TokenKind =
  'command' | 'keyword' | 'option' | 'string' | 'variable' | 'operator' | 'comment';

export interface Token {
  readonly start: number;
  readonly end: number;
  readonly kind: TokenKind;
}

const KEYWORDS = new Set(
  '! { } [[ ]] case do done elif else esac fi for function if in select then time until while'.split(
    ' ',
  ),
);
/** Après eux, le mot suivant est encore une commande. */
const WRAPPERS = new Set(
  'sudo doas env nohup exec command builtin time nice watch xargs'.split(' '),
);
/** Ces mots-clés sont suivis d'un nom ou d'une valeur, pas d'une commande. */
const NAMED = new Set(['for', 'case', 'select', 'in', 'function']);

const ASSIGNMENT = /^[A-Za-z_]\w*\+?=/;
const VARIABLE = /\$(?:\w+|\{[^}]*\}|[?$!#@*-])/y;

/**
 * Découpe une ligne de shell pour la colorer. Volontairement tolérante : la ligne est en cours de
 * saisie, donc souvent incomplète, et une couleur fausse ne change rien à ce qui s'exécute.
 */
export function tokenize(line: string): Token[] {
  const tokens: Token[] = [];
  const push = (start: number, end: number, kind: TokenKind) => {
    if (end > start) tokens.push({ start, end, kind });
  };
  let expectsCommand = true;
  let wrapped = false;
  let at = 0;

  while (at < line.length) {
    const char = line[at];
    if (/\s/.test(char)) {
      at++;
      continue;
    }
    if (char === '#') {
      push(at, line.length, 'comment');
      break;
    }
    const operator = /^(?:\d*(?:&>>?|>>|<<<?|[<>]&[\d-]?|>|<)|&&|\|\||[|&;()])/.exec(
      line.slice(at),
    );
    if (operator) {
      push(at, at + operator[0].length, 'operator');
      at += operator[0].length;
      // Après une redirection vient un fichier ; après les autres, une nouvelle commande.
      if (!/[<>]/.test(operator[0])) [expectsCommand, wrapped] = [true, false];
      else if (expectsCommand && /[<>]$/.test(operator[0])) {
        while (line[at] === ' ') at++;
        at = word(line, at, () => undefined);
      }
      continue;
    }

    const start = at;
    const parts: Token[] = [];
    at = word(line, at, (from, to, kind) => parts.push({ start: from, end: to, kind }));
    const text = line.slice(start, at);
    const plain = (kind: TokenKind) => {
      let from = start;
      for (const part of parts) {
        push(from, part.start, kind);
        tokens.push(part);
        from = part.end;
      }
      push(from, at, kind);
    };
    if (expectsCommand && KEYWORDS.has(text)) {
      push(start, at, 'keyword');
      expectsCommand = !NAMED.has(text);
    } else if (expectsCommand && ASSIGNMENT.test(text)) {
      push(start, start + text.indexOf('='), 'variable');
      tokens.push(...parts);
    } else if (expectsCommand && !(wrapped && text.startsWith('-'))) {
      plain('command');
      wrapped = WRAPPERS.has(text);
      expectsCommand = wrapped;
    } else if (text.startsWith('-')) {
      plain('option');
    } else {
      tokens.push(...parts);
    }
  }
  return tokens;
}

/** Avance jusqu'à la fin du mot en signalant ses textes entre guillemets et ses variables. */
function word(
  line: string,
  at: number,
  found: (start: number, end: number, kind: TokenKind) => void,
): number {
  while (at < line.length && !/[\s|&;()<>]/.test(line[at])) {
    const char = line[at];
    if (char === '\\') {
      at += 2;
    } else if (char === "'" || char === '"') {
      let start = at++;
      while (at < line.length && line[at] !== char) {
        const variable = char === '"' ? variableAt(line, at) : 0;
        if (variable) {
          found(start, at, 'string');
          found(at, at + variable, 'variable');
          start = at += variable;
        } else {
          at += line[at] === '\\' && char === '"' ? 2 : 1;
        }
      }
      at = Math.min(at + 1, line.length);
      if (at > start) found(start, at, 'string');
    } else {
      const variable = variableAt(line, at);
      if (variable) found(at, at + variable, 'variable');
      at += variable || 1;
    }
  }
  return Math.min(at, line.length);
}

function variableAt(line: string, at: number): number {
  VARIABLE.lastIndex = at;
  return VARIABLE.exec(line)?.[0].length ?? 0;
}
