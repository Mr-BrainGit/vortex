import { commonName, daysLeft } from './certificate';
import { fromBase64, toBase64, uuid7 } from './encode';
import { portOf } from './field';
import { parseHeaders } from './http-text';
import { formatJson, scanJson } from './json';
import { levelOf, pattern, readLog, repeated } from './logs';

describe('Base64', () => {
  it('garde les accents et les émojis', () => {
    expect(toBase64('Élysée 🗼', false)).toBe('w4lseXPDqWUg8J+XvA==');
    expect(toBase64('Élysée 🗼', true)).toBe('w4lseXPDqWUg8J-XvA');
    for (const text of ['w4lseXPDqWUg8J+XvA==', 'w4lseXPDqWUg\n8J-XvA'])
      expect(fromBase64(text)).toEqual({ text: 'Élysée 🗼' });
  });

  it('explique ce qui ne se décode pas', () => {
    expect(fromBase64('pas du base64 !')).toHaveProperty('error');
    expect(fromBase64('abcde')).toHaveProperty('error');
    expect(fromBase64('/w==')).toEqual({ error: expect.stringContaining('1 octets') });
  });
});

describe('UUID version 7', () => {
  it('commence par l’heure et porte sa version', () => {
    const id = uuid7(0x0123456789ab);
    expect(id).toMatch(/^01234567-89ab-7[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/);
    expect(uuid7(1000) < uuid7(2000)).toBe(true);
  });
});

describe('JSON', () => {
  const format = (text: string, indent = 2) => formatJson(scanJson(text).tokens, indent);

  it('se met en forme sans rien perdre', () => {
    const text = '{"id":12345678901234567890,"a":[],"a":{ },"n":[1.0,-2e3,"\\u00e9, {"]}';
    expect(scanJson(text).error).toBeNull();
    expect(format(text)).toBe(
      '{\n  "id": 12345678901234567890,\n  "a": [],\n  "a": {},\n  "n": [\n    1.0,\n    -2e3,\n    "\\u00e9, {"\n  ]\n}',
    );
    expect(format(format(text), 0)).toBe(text.replace('{ }', '{}'));
    expect(format('"seul"')).toBe('"seul"');
  });

  it.each([
    ['{\n  "a": 1,\n}', 3, 1, 'virgule finale'],
    ['[1 2]', 1, 4, 'virgule'],
    ["{'a': 1}", 1, 2, 'guillemets doubles'],
    ['{"a" 1}', 1, 6, 'après la clé'],
    ['{"a": 01}', 1, 7, 'valeur'],
    ['[1}', 1, 3, 'fermeture'],
    ['{"a": "b\n"}', 1, 7, 'mal fermée'],
    ['[true', 1, 6, 'avant la fin'],
    ['{} {}', 1, 4, 'après la fin'],
    ['nul', 1, 1, 'valeur'],
    ['  ', 1, 3, 'vide'],
  ])('situe l’erreur de %j', (text, line, column, message) => {
    const { error } = scanJson(text);
    expect(error).toMatchObject({ line, column });
    expect(error?.message).toContain(message);
    expect(() => JSON.parse(text)).toThrow();
  });
});

describe('journaux', () => {
  it('la gravité vient du début de la ligne, ou du code HTTP', () => {
    expect(levelOf('2026-12-25T10:00:00Z ERROR disque plein')).toBe('error');
    expect(levelOf('2026-12-25 [info] 0 error found')).toBe('info');
    expect(levelOf('Dec 25 10:00:00 web sshd[12]: warning: x')).toBe('warn');
    expect(levelOf('192.0.2.1 - - [25/Dec/2026] "GET / HTTP/1.1" 502 157 "-"')).toBe('error');
    expect(levelOf('192.0.2.1 - - [25/Dec/2026] "GET / HTTP/1.1" 200 157 "-"')).toBe('info');
    expect(levelOf('une information perdue')).toBe('info');
    expect(levelOf('terror')).toBe('none');
  });

  it('une pile d’appels garde la gravité de son erreur', () => {
    const lines = readLog('ERROR x\n  at y\nCaused by: z\nsuite\n');
    expect(lines.map(({ level }) => level)).toEqual(['error', 'error', 'error', 'none']);
    expect(lines.at(-1)?.number).toBe(4);
  });

  it('les messages semblables sont comptés ensemble', () => {
    expect(pattern('2026-12-25T10:00:00.123Z délai de 35 ms vers 192.0.2.1:80')).toBe(
      'délai de … ms vers …',
    );
    const lines = readLog('10 essais\n12 essais\nseul\n3 essais');
    expect(repeated(lines)).toEqual([{ text: '… essais', count: 3, level: 'none' }]);
  });
});

describe('saisies des outils réseau', () => {
  it('un port est un nombre de 1 à 65535', () => {
    expect([' 443 ', '65535'].map(portOf)).toEqual([443, 65_535]);
    expect(['', '0', '65536', '4a', '-1', '1e3'].map(portOf)).toEqual(Array(6).fill(null));
  });

  it('les en-têtes gardent les deux-points de leur valeur', () => {
    expect(parseHeaders('Accept: */*\n\n Host : a:80 ')).toEqual([
      ['Accept', '*/*'],
      ['Host', 'a:80'],
    ]);
    expect(parseHeaders('Accept */*')).toBe('Accept */*');
  });

  it('un certificat se nomme par son sujet et compte ses jours', () => {
    expect(commonName('C=FR, O=Exemple, CN=exemple.fr')).toBe('exemple.fr');
    expect(commonName('C=FR, O=Exemple')).toBe('Exemple');
    expect(daysLeft(86_400 * 53 + 5, 0)).toBe(53);
  });
});
