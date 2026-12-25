import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import { CONNECTED, open, received, say, type FakeCore } from './fake-core';

const device = (id: string, name: string, change: Partial<Connection>): Connection => ({
  id,
  name,
  folderId: null,
  favorite: false,
  lastSession: null,
  protocol: 'telnet',
  host: '192.0.2.7',
  port: 23,
  username: null,
  authMethod: 'ask',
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
  ...change,
});
const core: FakeCore = {
  platform: 'linux',
  connections: [
    device('1', 'ancien', {}),
    device('2', 'console', { protocol: 'serial', host: '/dev/ttyUSB0', port: 0 }),
  ],
  results: { serial_ports: [{ name: '/dev/ttyUSB0', product: 'FT232R' }] },
};
const row = (page: Page, name: string) => page.getByRole('row', { name: new RegExp(`^${name} `) });

test('Telnet : un avertissement avant d’enregistrer', async ({ page }) => {
  await open(page, core, 'connexions');
  await page.getByRole('button', { name: 'Nouvelle connexion' }).first().click();
  const sheet = page.getByRole('dialog');
  await sheet.getByText('Telnet', { exact: true }).click();
  await expect(sheet.getByRole('note')).toContainText('en clair');
  await expect(sheet.getByRole('note')).toContainText('désactivé');
  await expect(sheet.getByLabel('Port', { exact: true })).toHaveValue('23');
  await expect(sheet.getByLabel('Méthode')).toHaveCount(0);
  await expect(sheet.getByRole('button', { name: 'Tester l’identification' })).toHaveCount(0);
  await sheet.getByText('SSH', { exact: true }).click();
  await expect(sheet.getByLabel('Port', { exact: true })).toHaveValue('22');
  await expect(sheet.getByLabel('Méthode')).toBeVisible();
});

test('Telnet : une mention pendant toute la session', async ({ page }) => {
  await open(page, core, 'connexions');
  await row(page, 'ancien').dblclick();
  await say(page, {
    ...CONNECTED,
    info: {
      address: '192.0.2.7',
      username: '',
      algorithm: null,
      fingerprint: null,
      encrypted: false,
      via: [],
    },
  } as typeof CONNECTED);
  await expect(page.locator('app-pane-frame').getByText('Non chiffré')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Fichiers du serveur' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Informations' }).click();
  await expect(page.getByRole('dialog')).toContainText('Aucun');
  await expect(page.getByText('Supervision')).toHaveCount(0);
});

test('Telnet s’autorise dans les réglages', async ({ page }) => {
  await open(page, core, 'reglages');
  const allow = page.getByLabel('Autoriser Telnet');
  await expect(allow).not.toBeChecked();
  await allow.check();
  expect((await received(page, 'settings_update')).at(-1)?.['patch']).toEqual({
    telnetEnabled: true,
  });
});

test('port série : choix du port, format et signal Break', async ({ page }) => {
  await open(page, core, 'connexions');
  await page.getByRole('button', { name: 'Nouvelle connexion' }).first().click();
  const sheet = page.getByRole('dialog');
  await sheet.getByText('Port série', { exact: true }).click();
  await sheet.getByLabel('Nom', { exact: true }).fill('commutateur');
  await expect(sheet.getByLabel('Hôte')).toHaveCount(0);
  await sheet.getByLabel('Port', { exact: true }).selectOption({ label: 'FT232R (/dev/ttyUSB0)' });
  await sheet.getByLabel('Vitesse, en bauds').fill('115200');
  await sheet.getByLabel('Format').selectOption({ label: '7E1, 7 bits, parité paire' });
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(sheet).toHaveCount(0);
  const [{ draft }] = (await received(page, 'connection_save')) as { draft: Connection }[];
  expect(draft).toMatchObject({ protocol: 'serial', host: '/dev/ttyUSB0', port: 0 });
  expect(draft.options.serial).toEqual({
    baudRate: 115200,
    dataBits: 7,
    parity: 'even',
    stopBits: 1,
    flowControl: 'none',
  });

  await row(page, 'console').dblclick();
  await say(page, CONNECTED);
  await say(page, 'Switch> ');
  await page.keyboard.press('Control+Shift+K');
  await page.getByRole('combobox').fill('Break');
  await expect(page.getByRole('option')).toHaveCount(1);
  await page.keyboard.press('Enter');
  await expect.poll(async () => (await received(page, 'session_break')).length).toBe(1);
});
