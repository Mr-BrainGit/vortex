import { tokenize } from './command-line';

const read = (line: string) =>
  tokenize(line).map(({ start, end, kind }) => `${kind}:${line.slice(start, end)}`);

describe('coloration de la commande en cours', () => {
  it('distingue commande, options, textes et variables', () => {
    expect(read('grep -rn "le $NOM" /etc \'a b\' # essai')).toEqual([
      'command:grep',
      'option:-rn',
      'string:"le ',
      'variable:$NOM',
      'string:"',
      "string:'a b'",
      'comment:# essai',
    ]);
  });

  it('reconnaît la commande après un tube, une affectation ou sudo', () => {
    expect(read('LANG=C sudo -E ls | wc -l && cd /tmp; a=1')).toEqual([
      'variable:LANG',
      'command:sudo',
      'option:-E',
      'command:ls',
      'operator:|',
      'command:wc',
      'option:-l',
      'operator:&&',
      'command:cd',
      'operator:;',
      'variable:a',
    ]);
  });

  it('suit les mots-clés et les redirections', () => {
    expect(read('for f in *.log; do cat $f 2>&1 > sortie; done')).toEqual([
      'keyword:for',
      'operator:;',
      'keyword:do',
      'command:cat',
      'variable:$f',
      'operator:2>&1',
      'operator:>',
      'operator:;',
      'keyword:done',
    ]);
  });

  it('accepte une ligne incomplète et ne se perd jamais', () => {
    expect(read('echo "ouvert')).toEqual(['command:echo', 'string:"ouvert']);
    for (const line of ['\\', '"', "'", '$', '${', 'a\\', '> ', '"\\', '|', '((', '<<<']) {
      for (const { start, end } of tokenize(line)) {
        expect(end).toBeGreaterThan(start);
        expect(end).toBeLessThanOrEqual(line.length);
      }
    }
  });
});
