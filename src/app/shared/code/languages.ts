import { StreamLanguage, type StreamParser } from '@codemirror/language';
import { tags } from '@lezer/highlight';

type Load = () => Promise<StreamParser<unknown>>;
// Chaque langage n'est chargé que pour un fichier qui en a besoin.
const shell: Load = () => import('@codemirror/legacy-modes/mode/shell').then((m) => m.shell);
const yaml: Load = () => import('@codemirror/legacy-modes/mode/yaml').then((m) => m.yaml);
const ini: Load = () =>
  import('@codemirror/legacy-modes/mode/properties').then((m) => m.properties);
const nginx: Load = () => import('@codemirror/legacy-modes/mode/nginx').then((m) => m.nginx);
const script = () => import('@codemirror/legacy-modes/mode/javascript');
const markup = () => import('@codemirror/legacy-modes/mode/xml');

const NAMES: readonly (readonly [RegExp, Load])[] = [
  [/(^|\/)(\.?(ba|z|k)?sh(rc|_profile|_aliases|env)|\.?profile|crontab)$|\.(ba|z|k)?sh$/i, shell],
  [/\.ya?ml$/i, yaml],
  [/nginx[^/]*\.conf$|\/nginx\//i, nginx],
  [
    /(^|\/)(docker|container)file[^/]*$/i,
    () => import('@codemirror/legacy-modes/mode/dockerfile').then((m) => m.dockerFile),
  ],
  [/\.json$/i, () => script().then((m) => m.json)],
  [/\.[cm]?jsx?$/i, () => script().then((m) => m.javascript)],
  [/\.[cm]?tsx?$/i, () => script().then((m) => m.typescript)],
  [/\.py$/i, () => import('@codemirror/legacy-modes/mode/python').then((m) => m.python)],
  [/\.toml$/i, () => import('@codemirror/legacy-modes/mode/toml').then((m) => m.toml)],
  [/\.html?$/i, () => markup().then((m) => m.html)],
  [/\.(xml|svg|plist)$/i, () => markup().then((m) => m.xml)],
  [/\.css$/i, () => import('@codemirror/legacy-modes/mode/css').then((m) => m.css)],
  [/\.sql$/i, () => import('@codemirror/legacy-modes/mode/sql').then((m) => m.standardSQL)],
  [/\.rb$/i, () => import('@codemirror/legacy-modes/mode/ruby').then((m) => m.ruby)],
  [/\.go$/i, () => import('@codemirror/legacy-modes/mode/go').then((m) => m.go)],
  [/\.rs$/i, () => import('@codemirror/legacy-modes/mode/rust').then((m) => m.rust)],
  [/\.lua$/i, () => import('@codemirror/legacy-modes/mode/lua').then((m) => m.lua)],
  [/\.p[lm]$/i, () => import('@codemirror/legacy-modes/mode/perl').then((m) => m.perl)],
  [/\.(diff|patch)$/i, () => import('@codemirror/legacy-modes/mode/diff').then((m) => m.diff)],
  [
    /\.(ini|conf|cfg|cnf|properties|service|socket|timer|env)$|(^|\/)(\.env[^/]*|sshd?_config|fstab|hosts)$/i,
    ini,
  ],
];

/** Langage déduit du chemin, ou du début du texte, comme `#!/bin/bash`. */
export function languageLoader(path: string, text: string): Load | null {
  const firstLine = text.split('\n', 1)[0];
  // Une configuration de nginx peut porter n'importe quel nom en « .conf ».
  if (/\.conf$/i.test(path) && /^\s*(server|http|events|upstream\s+\S+)\s*\{/m.test(text))
    return nginx;
  const known = NAMES.find(([pattern]) => pattern.test(path));
  if (known) return known[1];
  if (/^#!.*\b(ba|z|k|da)?sh\b/.test(firstLine)) return shell;
  if (/^#!.*\bpython/.test(firstLine)) return NAMES.find(([p]) => p.test('x.py'))?.[1] ?? null;
  return null;
}

export async function language(path: string, text: string) {
  const load = languageLoader(path, text.slice(0, 10_000));
  if (!load) return [];
  const mode = await load();
  // Nom que CodeMirror ne traduit pas de lui-même, donné aux clés de JSON.
  const tokenTable = { property: tags.propertyName, ...mode.tokenTable };
  return StreamLanguage.define({ ...mode, tokenTable });
}
