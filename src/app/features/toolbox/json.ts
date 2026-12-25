/**
 * Lecture de JSON qui garde chaque valeur telle qu'elle est écrite. `JSON.parse` arrondirait les
 * grands nombres, supprimerait les clés en double, et WebKit ne dit pas où se trouve une erreur.
 */
export interface JsonError {
  readonly message: string;
  readonly line: number;
  readonly column: number;
}

export interface JsonScan {
  /** Ponctuation et valeurs, sans les espaces. */
  readonly tokens: readonly string[];
  readonly error: JsonError | null;
}

// JSON interdit les caractères de contrôle dans une chaîne : il faut bien les nommer.
const TOKEN =
  // eslint-disable-next-line no-control-regex
  /[{}[\],:]|"(?:[^"\\\u0000-\u001f]|\\(?:["\\/bfnrt]|u[\da-fA-F]{4}))*"|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?(?![\w.])|(?:true|false|null)(?!\w)/y;
const SPACE = /[ \t\n\r]*/y;

type Expected = 'value' | 'value-or-end' | 'key' | 'key-or-end' | 'colon' | 'comma-or-end' | 'end';

const MESSAGES: Readonly<Record<Expected, string>> = {
  value: 'Une valeur est attendue ici.',
  'value-or-end': 'Une valeur ou « ] » est attendue ici.',
  key: 'Une clé entre guillemets doubles est attendue ici.',
  'key-or-end': 'Une clé entre guillemets doubles ou « } » est attendue ici.',
  colon: '« : » est attendu après la clé.',
  'comma-or-end': 'Une virgule ou une fermeture est attendue ici.',
  end: 'Rien n’est attendu après la fin du document.',
};

export function scanJson(text: string): JsonScan {
  const tokens: string[] = [];
  const open: string[] = [];
  let expected: Expected = 'value';
  let at = 0;
  const fail = (message: string): JsonScan => {
    const before = text.slice(0, at).split('\n');
    return {
      tokens,
      error: { message, line: before.length, column: (before.at(-1) ?? '').length + 1 },
    };
  };
  const afterValue = (): Expected => (open.length ? 'comma-or-end' : 'end');

  for (;;) {
    SPACE.lastIndex = at;
    at += SPACE.exec(text)?.[0].length ?? 0;
    if (at >= text.length) {
      if (expected === 'end') return { tokens, error: null };
      return fail(tokens.length ? 'Le document s’arrête avant la fin.' : 'Le document est vide.');
    }
    TOKEN.lastIndex = at;
    const token = TOKEN.exec(text)?.[0];
    if (token === undefined) {
      if (text[at] === '"')
        return fail('Cette chaîne est mal fermée ou contient un caractère interdit.');
      if (text[at] === "'") return fail('JSON demande des guillemets doubles.');
      return fail(MESSAGES[expected]);
    }
    const value = expected === 'value' || expected === 'value-or-end';
    const key = expected === 'key' || expected === 'key-or-end';
    if (token === '{' || token === '[') {
      if (!value) return fail(MESSAGES[expected]);
      open.push(token);
      expected = token === '{' ? 'key-or-end' : 'value-or-end';
    } else if (token === '}' || token === ']') {
      const pair = token === '}' ? '{' : '[';
      const allowed =
        expected === 'comma-or-end' || expected === (token === '}' ? 'key-or-end' : 'value-or-end');
      if (!allowed || open.at(-1) !== pair) {
        const trailing = tokens.at(-1) === ',';
        return fail(trailing ? 'JSON n’accepte pas de virgule finale.' : MESSAGES[expected]);
      }
      open.pop();
      expected = afterValue();
    } else if (token === ',') {
      if (expected !== 'comma-or-end') return fail(MESSAGES[expected]);
      expected = open.at(-1) === '{' ? 'key' : 'value';
    } else if (token === ':') {
      if (expected !== 'colon') return fail(MESSAGES[expected]);
      expected = 'value';
    } else if (key && token.startsWith('"')) {
      expected = 'colon';
    } else if (value) {
      expected = afterValue();
    } else {
      return fail(MESSAGES[expected]);
    }
    tokens.push(token);
    at += token.length;
  }
}

/** `indent` à 0 : tout sur une ligne, sans espace. */
export function formatJson(tokens: readonly string[], indent: number): string {
  if (!indent) return tokens.join('');
  const parts: string[] = [];
  let depth = 0;
  const line = () => '\n' + ' '.repeat(depth * indent);
  tokens.forEach((token, index) => {
    if (token === '{' || token === '[') {
      const empty = tokens[index + 1] === '}' || tokens[index + 1] === ']';
      depth++;
      parts.push(token, empty ? '' : line());
    } else if (token === '}' || token === ']') {
      const empty = tokens[index - 1] === '{' || tokens[index - 1] === '[';
      depth--;
      parts.push(empty ? '' : line(), token);
    } else if (token === ',') parts.push(token, line());
    else if (token === ':') parts.push(': ');
    else parts.push(token);
  });
  return parts.join('');
}
