import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { KeyRing } from '../src/app/core/ipc/bindings/KeyRing';
import type { Metrics } from '../src/app/core/ipc/bindings/Metrics';
import type { SecretEntry } from '../src/app/core/ipc/bindings/SecretEntry';
import type { TlsReport } from '../src/app/core/ipc/bindings/TlsReport';
import { CONNECTED, open, received, say, type FakeCore } from './fake-core';

const core: FakeCore = { platform: 'macos' };
const DAY = 86_400;
const start = (page: Page, name: string) => page.getByRole('button', { name, exact: true }).click();

test('la boîte à outils retrouve le dernier outil et sa saisie', async ({ page }) => {
  await open(page, core, 'outils');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Test TCP');
  await page.getByLabel('Hôte').fill('exemple.fr');
  await page.getByRole('navigation', { name: 'Outils' }).getByText('Ping').click();
  // Le même hôte sert souvent à plusieurs outils de suite.
  await expect(page.getByLabel('Hôte')).toHaveValue('exemple.fr');
  await page.getByRole('link', { name: 'Historique' }).click();
  await page.getByRole('link', { name: 'Boîte à outils' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Ping');
});

test('la recherche globale mène à un outil', async ({ page }) => {
  await open(page, core);
  await page.keyboard.press('Control+Shift+K');
  await page.getByText('Rechercher', { exact: true }).first().click();
  await page.getByRole('combobox').fill('certif');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/outils\/tls/);
});

test('un test TCP n’envoie rien sans texte et montre la réponse', async ({ page }) => {
  await open(
    page,
    {
      ...core,
      results: {
        tcp_test: {
          attempts: [
            { address: '2001:db8::1', outcome: 'timed_out', milliseconds: 5000 },
            { address: '192.0.2.1', outcome: 'reachable', milliseconds: 12.34 },
          ],
          reply: 'SSH-2.0-OpenSSH_10.0',
        },
      },
    },
    'outils/tcp',
  );
  await page.getByLabel('Hôte').fill('exemple.fr');
  await page.getByLabel('Port', { exact: true }).fill('99999');
  await expect(page.getByRole('button', { name: 'Tester' })).toBeDisabled();
  await page.getByLabel('Port', { exact: true }).fill('22');
  await page.keyboard.press('Enter');
  await expect(page.getByText('SSH-2.0-OpenSSH_10.0')).toBeVisible();
  await expect(page.getByText('192.0.2.1, 12 ms')).toBeVisible();
  expect(await received(page, 'tcp_test')).toMatchObject([
    { host: 'exemple.fr', port: 22, text: null },
  ]);
});

test('un scan demande d’abord une autorisation', async ({ page }) => {
  const report = { address: '192.0.2.1', open: [22, 443], closed: 30, silent: 2 };
  const scan: FakeCore = {
    ...core,
    results: { port_scan: report },
    streams: { port_scan: [{ port: 22, open: true, done: 1, total: 34 }] },
  };
  await open(page, scan, 'outils/ports');
  await page.getByLabel('Hôte').fill('192.0.2.1');
  await start(page, 'Scanner…');
  expect(await received(page, 'port_scan')).toEqual([]);
  await expect(page.getByText('HTTPS')).toBeHidden();

  await open(page, { ...scan, answer: 'Je suis autorisé, scanner' }, 'outils/ports?essai');
  await page.reload();
  await page.getByLabel('Hôte').fill('192.0.2.1');
  await start(page, 'Scanner…');
  await expect(page.getByText('HTTPS')).toBeVisible();
  await expect(page.getByText('2 ouverts, 30 fermés, 2 sans réponse')).toBeVisible();
  expect(await received(page, 'port_scan')).toMatchObject([{ authorized: true }]);
});

test('ping affiche la sortie du programme et s’arrête à la demande', async ({ page }) => {
  await open(
    page,
    {
      ...core,
      results: { route_probe: { address: '192.0.2.1', answered: true } },
      streams: { route_probe: ['PING 192.0.2.1', '64 bytes from 192.0.2.1: time=1.2 ms'] },
    },
    'outils/ping',
  );
  await page.getByLabel('Hôte').fill('192.0.2.1');
  await start(page, 'Envoyer 5 pings');
  await expect(page.getByRole('log')).toContainText('time=1.2 ms');
  await expect(page.getByText('192.0.2.1 répond.')).toBeVisible();
});

test('un certificat refusé dit pourquoi', async ({ page }) => {
  const now = Math.floor(Date.now() / 1000);
  const certificate = {
    subject: 'CN=exemple.fr',
    issuer: 'O=Autorité, CN=R3',
    serial: '01:02',
    notBefore: now - 30 * DAY,
    notAfter: now + 53 * DAY + 60,
    key: 'ECDSA P-256',
    signature: 'ECDSA avec SHA-256',
    names: ['exemple.fr', 'www.exemple.fr'],
    sha256: 'AA:BB',
    authority: false,
  };
  const report: TlsReport = {
    address: '192.0.2.1',
    protocol: 'TLS 1.3',
    cipher: 'TLS13_AES_256_GCM_SHA384',
    problem: null,
    certificates: [certificate],
  };
  await open(page, { ...core, results: { tls_inspect: report } }, 'outils/tls');
  await page.getByLabel('Hôte').fill('exemple.fr');
  await start(page, 'Inspecter');
  await expect(page.getByText('Certificat valide, expire dans 53 jours')).toBeVisible();
  await expect(page.getByText('exemple.fr, www.exemple.fr')).toBeVisible();

  const problem = 'Ce certificat a expiré.';
  await open(page, { ...core, results: { tls_inspect: { ...report, problem } } }, 'outils/tls?b');
  await page.reload();
  await page.getByLabel('Hôte').fill('exemple.fr');
  await start(page, 'Inspecter');
  await expect(page.getByText(problem)).toBeVisible();
  await expect(page.getByText('Certificat valide')).toBeHidden();
});

test('le client HTTP envoie les en-têtes saisis et met le JSON en forme', async ({ page }) => {
  await open(
    page,
    {
      ...core,
      results: {
        http_send: {
          url: 'https://api.exemple.fr/',
          version: 'HTTP/2.0',
          status: 201,
          reason: 'Created',
          headers: [['content-type', 'application/json']],
          body: '{"id":12345678901234567890}',
          size: 27,
          truncated: false,
          milliseconds: 84,
        },
      },
    },
    'outils/http',
  );
  await page.getByLabel('Méthode').selectOption('POST');
  await page.getByLabel('Adresse').fill('https://api.exemple.fr/');
  await page.getByLabel('En-têtes, un par ligne').fill('Authorization');
  await expect(page.getByText('n’est pas un en-tête')).toBeVisible();
  await page.getByLabel('En-têtes, un par ligne').fill('Authorization: Bearer abc');
  await page.getByLabel('Corps').fill('{}');
  await start(page, 'Envoyer');
  await expect(page.getByText('201 Created')).toBeVisible();
  await expect(page.locator('.cm-content')).toContainText('"id": 12345678901234567890');
  await page.getByText('En-têtes', { exact: true }).click();
  await expect(page.locator('.cm-content')).toContainText('content-type: application/json');
  expect(await received(page, 'http_send')).toMatchObject([
    { request: { method: 'POST', headers: [['Authorization', 'Bearer abc']], body: '{}' } },
  ]);
});

test('une erreur reste dans l’outil, avec l’action à mener', async ({ page }) => {
  const error = {
    code: 'network_failed',
    message: 'Ce nom n’existe pas.',
    action: 'Vérifiez l’orthographe.',
    detail: null,
  } as const;
  await open(page, { ...core, failures: { dns_lookup: error } }, 'outils/dns');
  await page.getByLabel('Nom').fill('absent.exemple');
  await start(page, 'Chercher');
  await expect(page.getByRole('alert')).toContainText('Vérifiez l’orthographe.');
});

test('le JSON se vérifie, se met en forme et revient intact', async ({ page }) => {
  await open(page, core, 'outils/json');
  const editor = page.getByRole('textbox', { name: 'JSON' });
  await editor.fill('{"a": [1, 2,]}');
  await expect(page.getByText('Ligne 1, colonne 13')).toBeVisible();
  await editor.fill('{"a": [1, 2]}');
  await start(page, 'Mettre en forme');
  await expect(page.locator('.cm-line')).toHaveCount(6);
  await page.getByRole('navigation', { name: 'Outils' }).getByText('UUID').click();
  await expect(page.getByLabel('UUID', { exact: true })).toHaveText(/^[\da-f-]{36}$/);
  await page.getByRole('navigation', { name: 'Outils' }).getByText('JSON').click();
  await expect(page.locator('.cm-line')).toHaveCount(6);
});

test('un fichier texte s’ouvre, se modifie et s’enregistre à sa place', async ({ page }) => {
  await open(
    page,
    {
      ...core,
      results: {
        document_open: { path: '/Users/moi/a.sh', name: 'a.sh', text: 'echo a', crlf: true },
        document_save: '/Users/moi/a.sh',
      },
    },
    'outils/texte',
  );
  await start(page, 'Ouvrir…');
  await expect(page.getByText('a.sh', { exact: true })).toBeVisible();
  await page.getByRole('textbox', { name: 'Texte' }).fill('echo b');
  await expect(page.getByText('a.sh, modifié')).toBeVisible();
  await start(page, 'Enregistrer');
  await expect(page.getByText('a.sh', { exact: true })).toBeVisible();
  expect(await received(page, 'document_save')).toEqual([
    { path: '/Users/moi/a.sh', name: 'a.sh', text: 'echo b', crlf: true },
  ]);
});

test('un journal se trie par gravité et par texte', async ({ page }) => {
  const text = 'INFO début\nERROR disque plein\n  pile\nWARN lent 12\nWARN lent 15\n';
  await open(
    page,
    { ...core, results: { document_open: { path: '/a', name: 'app.log', text, crlf: false } } },
    'outils/journaux',
  );
  await start(page, 'Ouvrir un journal…');
  await expect(page.getByText('5 lignes sur 5')).toBeVisible();
  await page.getByLabel('Informations').uncheck();
  await page.getByLabel('Avertissements').uncheck();
  await expect(page.locator('.cm-line')).toHaveText(['ERROR disque plein', '  pile']);
  // Le numéro reste celui du journal complet.
  await expect(page.locator('.cm-lineNumbers')).toContainText('2');
  await page.getByLabel('Avertissements').check();
  await page.getByText('Messages les plus fréquents').click();
  await expect(page.getByText('WARN lent …')).toBeVisible();
});

const secret: SecretEntry = {
  id: 's1',
  name: 'Mac de bureau',
  category: 'ssh_key',
  username: null,
  publicKey: 'ssh-ed25519 AAAA',
  createdAt: '2026-12-25T10:00:00.000Z',
  updatedAt: '2026-12-25T10:00:00.000Z',
  versions: [{ id: 'v', createdAt: '2026-12-25T10:00:00.000Z' }],
};
const info = { algorithm: 'Ed25519', bits: 256, fingerprint: 'SHA256:abc', weak: false };
const ring: KeyRing = {
  vault: [{ id: 's1', info }],
  local: [
    {
      file: 'id_ed25519',
      comment: 'moi',
      publicKey: 'ssh-ed25519 AAAA',
      info,
      private: true,
      encrypted: true,
      exposed: false,
    },
    {
      file: 'vieille',
      comment: '',
      publicKey: 'ssh-rsa BBBB',
      info: { algorithm: 'RSA', bits: 1024, fingerprint: 'SHA256:def', weak: true },
      private: true,
      encrypted: false,
      exposed: true,
    },
  ],
  folder: '/Users/moi/.ssh',
};

test('les clés SSH montrent leur état', async ({ page }) => {
  await open(
    page,
    { ...core, secrets: [secret], vault: { exists: true }, results: { ssh_keys_get: ring } },
    'cles-ssh',
  );
  await expect(
    page.getByText('Protégée par une phrase secrète, aussi dans le coffre'),
  ).toBeVisible();
  await expect(page.getByText('Trop faible aujourd’hui')).toBeVisible();
  await expect(page.getByText('D’autres comptes de cet ordinateur')).toBeVisible();
});

test('une clé se crée une fois le coffre ouvert, sans passer par l’interface', async ({ page }) => {
  await open(
    page,
    { ...core, vault: { exists: true }, results: { ssh_keys_get: ring, ssh_key_generate: 's9' } },
    'cles-ssh',
  );
  await page.getByRole('button', { name: 'Nouvelle clé' }).click();
  const sheet = page.getByRole('dialog', { name: 'Nouvelle clé SSH' });
  await expect(sheet.getByRole('button', { name: 'Créer', exact: true })).toBeDisabled();
  await sheet.getByLabel('Mot de passe maître').fill('maître');
  await sheet.getByRole('button', { name: 'Déverrouiller' }).click();
  await sheet.getByLabel('Nom').fill('Portable');
  await sheet.getByLabel('Phrase secrète (facultatif)').fill('ouvre-toi');
  await expect(sheet.getByRole('button', { name: 'Créer', exact: true })).toBeDisabled();
  await sheet.getByLabel('Confirmation').fill('ouvre-toi');
  await sheet.getByRole('button', { name: 'Créer', exact: true }).click();
  await expect(sheet).toBeHidden();
  expect(await received(page, 'ssh_key_generate')).toEqual([
    { name: 'Portable', kind: 'ed25519', passphrase: 'ouvre-toi' },
  ]);
});

const web: Connection = {
  id: '1',
  name: 'web',
  folderId: null,
  favorite: false,
  lastSession: null,
  protocol: 'ssh',
  host: 'web.exemple',
  port: 22,
  username: 'admin',
  authMethod: 'password',
  jumpConnectionId: null,
  loginSecretId: null,
  sudoSecretId: null,
  options: {
    keyPath: null,
    timeoutSeconds: 15,
    encoding: 'utf-8',
    startupCommand: null,
    direct: false,
    legacyAlgorithms: false,
    serial: { baudRate: 9600, dataBits: 8, parity: 'none', stopBits: 1, flowControl: 'none' },
  },
  tags: [],
  description: null,
  color: null,
  icon: null,
};

test('la supervision attend l’accord et ne remplit pas ce qui manque', async ({ page }) => {
  const metrics: Metrics = {
    system: 'Linux 6.12.4',
    first: false,
    cpu: 23.4,
    cores: 4,
    memory: { used: 18 * 1024 ** 3, total: 31 * 1024 ** 3 },
    swap: null,
    load: [0.61, 0.54, 0.49],
    uptime: 212 * DAY,
    disks: null,
    interfaces: [
      { name: 'eth0', up: true, addresses: ['192.0.2.11'], received: 2048, sent: 512 },
      { name: 'tunl0', up: false, addresses: [], received: 0, sent: 0 },
      { name: 'gre0', up: false, addresses: [], received: 0, sent: 0 },
    ],
  };
  const commands = [{ system: 'Linux', commands: ['echo :load; cat /proc/loadavg'] }];
  await open(
    page,
    {
      ...core,
      connections: [web],
      results: { session_measure: metrics, monitor_commands: commands },
    },
    'connexions',
  );
  await page.getByRole('row', { name: /^web / }).dblclick();
  await say(page, CONNECTED);
  await page.getByRole('button', { name: 'Informations' }).click();
  const panel = page.getByRole('dialog', { name: 'Informations sur le serveur' });
  await panel.getByText('Voir les commandes lancées').click();
  await expect(panel.getByText('cat /proc/loadavg')).toBeVisible();
  expect(await received(page, 'session_measure')).toEqual([]);

  await panel.getByRole('button', { name: 'Activer la supervision' }).click();
  await expect(panel.getByText('23 %, 4 cœurs')).toBeVisible();
  await expect(panel.getByText('212 j 0 h')).toBeVisible();
  await expect(panel.getByText('tunl0, gre0')).toBeVisible();
  await expect(panel.getByText('Non disponible')).toHaveCount(1);
  await panel.getByRole('button', { name: 'Arrêter la supervision' }).click();
  await expect(panel.getByRole('button', { name: 'Activer la supervision' })).toBeVisible();
});
