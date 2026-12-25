import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { SessionEvent } from '../src/app/core/ipc/bindings/SessionEvent';
import { CONNECTED, open, received, say, type FakeCore } from './fake-core';

const server = (id: string, name: string, change: Partial<Connection>): Connection => ({
  id,
  name,
  folderId: null,
  favorite: false,
  lastSession: null,
  protocol: 'ftps',
  host: 'nas.test',
  port: 21,
  username: 'vortex',
  authMethod: 'password',
  jumpConnectionId: null,
  loginSecretId: null,
  sudoSecretId: null,
  options: {
    keyPath: null,
    timeoutSeconds: 15,
    encoding: 'utf-8',
    startupCommand: null,
    direct: true,
    legacyAlgorithms: false,
    serial: { baudRate: 9600, dataBits: 8, parity: 'none', stopBits: 1, flowControl: 'none' },
  },
  tags: [],
  description: null,
  color: null,
  icon: null,
  ...change,
});
const core: FakeCore = {
  platform: 'linux',
  connections: [
    server('1', 'nas', {}),
    server('2', 'ancien', { protocol: 'ftp' }),
    server('3', 'routeur', { protocol: 'telnet', port: 23 }),
  ],
  results: {
    remote_list: {
      path: '/',
      separator: '/',
      crumbs: [{ name: '/', path: '/' }],
      entries: [
        {
          name: 'photos',
          kind: 'folder',
          link: false,
          hidden: false,
          size: 0,
          modified: null,
          mode: null,
        },
      ],
    },
  },
};
const row = (page: Page, name: string) => page.getByRole('row', { name: new RegExp(`^${name} `) });
const question = (changed: boolean): SessionEvent => ({
  kind: 'question',
  id: changed ? 8 : 7,
  question: {
    kind: 'certificate',
    server: 'nas',
    address: 'nas.test:21',
    problem: 'Il n’est signé par aucune autorité connue.',
    changed,
    certificate: {
      subject: 'CN=nas',
      issuer: 'CN=nas',
      serial: '01',
      notBefore: 1_760_000_000,
      notAfter: 1_800_000_000,
      key: 'RSA 2048 bits',
      signature: 'SHA-256',
      names: ['nas'],
      sha256: 'AB:CD:EF',
      authority: false,
    },
  },
});

test('FTP : avertissement, sans méthode ni bastion ni commande', async ({ page }) => {
  await open(page, core, 'connexions');
  await page.getByRole('button', { name: 'Nouvelle connexion' }).first().click();
  const sheet = page.getByRole('dialog');
  await sheet.getByText('FTP', { exact: true }).click();
  await expect(sheet.getByRole('note')).toContainText('en clair');
  await expect(sheet.getByLabel('Port', { exact: true })).toHaveValue('21');
  for (const label of ['Méthode', 'Bastion', 'Commande', 'sudo']) {
    await expect(sheet.getByLabel(label, { exact: true })).toHaveCount(0);
  }
  await expect(sheet.getByRole('button', { name: 'Tester l’identification' })).toBeVisible();
  await sheet.getByText('FTPS', { exact: true }).click();
  await expect(sheet.getByRole('note')).toHaveCount(0);
  await sheet.getByLabel('Nom', { exact: true }).fill('sauvegarde');
  await sheet.getByLabel('Hôte').fill('nas.test');
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(sheet).toHaveCount(0);
  const [{ draft }] = (await received(page, 'connection_save')) as { draft: Connection }[];
  expect(draft).toMatchObject({ protocol: 'ftps', port: 21, authMethod: 'password' });
});

test('FTPS : un certificat inconnu n’est accepté que par un clic', async ({ page }) => {
  await open(page, core, 'connexions');
  await row(page, 'nas').dblclick();
  await say(page, question(false), -1, 'files_open');
  await expect(page.getByRole('heading', { name: 'Faire confiance à « nas » ?' })).toBeVisible();
  await expect(page.getByText('AB:CD:EF')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Annuler' })).toBeFocused();
  await say(page, question(true), -1, 'files_open');
  await expect(page.getByRole('alert')).toContainText('a changé');
  await page.getByRole('button', { name: 'Faire confiance et continuer' }).click();
  await expect
    .poll(async () => (await received(page, 'session_answer')).at(-1))
    .toMatchObject({ answer: { kind: 'trust' } });
  await say(page, CONNECTED, -1, 'files_open');
  await expect(page.getByText('photos')).toBeVisible();
  await expect(page.getByText('Non chiffré')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Ouvrir un terminal' })).toHaveCount(0);
});

test('FTP : la mention reste affichée, et Telnet n’a pas de fichiers', async ({ page }) => {
  await open(page, core, 'fichiers');
  await expect(page.getByRole('button', { name: 'routeur' })).toHaveCount(0);
  await page.getByRole('button', { name: 'ancien' }).click();
  await say(page, CONNECTED, -1, 'files_open');
  await expect(page.locator('app-pane-frame').getByText('Non chiffré')).toBeVisible();
});
