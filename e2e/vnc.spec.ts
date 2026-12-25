import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import { CONNECTED, open, received, say, type FakeCore } from './fake-core';

const core: FakeCore = {
  platform: 'linux',
  connections: [
    {
      id: '1',
      name: 'bureau',
      folderId: null,
      favorite: false,
      lastSession: null,
      protocol: 'vnc',
      host: 'bureau.test',
      port: 5900,
      username: null,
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
    },
  ],
};

/** Octets du serveur, tous inférieurs à 128 : ils passent par un texte. */
const bytes = (page: Page, ...values: number[]) =>
  say(page, String.fromCharCode(...values), -1, 'screen_open');
const sent = (page: Page) =>
  page.evaluate(() =>
    (window as unknown as { calls: { name: string; args: Uint8Array }[] }).calls
      .filter(({ name }) => name === 'screen_send')
      .flatMap(({ args }) => [...args]),
  );

async function show(page: Page, encrypted = false): Promise<void> {
  await open(page, core, 'connexions');
  await page.getByRole('row', { name: /^bureau / }).dblclick();
  if (CONNECTED.kind !== 'connected') return;
  const info = { ...CONNECTED.info, algorithm: null, fingerprint: null, encrypted };
  await say(page, { ...CONNECTED, info }, -1, 'screen_open');
  // Demande d'écran partagé.
  await expect.poll(() => sent(page)).toEqual([1]);
  // Écran de 8 × 8 points, nommé « ab », puis un rectangle uni.
  await bytes(
    page,
    0,
    8,
    0,
    8,
    32,
    24,
    0,
    1,
    0,
    1,
    0,
    1,
    0,
    1,
    16,
    8,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
    2,
    97,
    98,
  );
  await expect.poll(async () => (await sent(page)).length).toBeGreaterThan(20);
  const pixels = Array.from({ length: 64 }, () => [10, 100, 20, 0]).flat();
  await bytes(page, 0, 0, 0, 1, 0, 0, 0, 0, 0, 8, 0, 8, 0, 0, 0, 0, ...pixels);
}

test('VNC : l’image s’affiche et le clavier atteint le serveur', async ({ page }) => {
  await show(page);
  const canvas = page.locator('app-screen-pane canvas');
  await expect
    .poll(() =>
      canvas.evaluate((canvas: HTMLCanvasElement) => [
        ...canvas.getContext('2d')!.getImageData(4, 4, 1, 1).data,
      ]),
    )
    .toEqual([10, 100, 20, 255]);
  await expect(page.locator('app-pane-frame').getByText('Non chiffré')).toBeVisible();
  await expect(canvas).toBeFocused();
  await page.keyboard.press('a');
  await expect.poll(async () => (await sent(page)).join()).toContain('4,1,0,0,0,0,0,97');

  // Sans agir, plus rien ne part.
  await page.getByRole('button', { name: 'Regarder sans agir' }).click();
  const before = (await sent(page)).length;
  await canvas.click();
  await page.keyboard.press('b');
  expect((await sent(page)).length).toBe(before);
  await expect(page.getByRole('button', { name: 'Envoyer Ctrl+Alt+Suppr' })).toBeDisabled();
});

test('VNC : le texte copié sur le serveur attend un geste', async ({ page }) => {
  await show(page, true);
  await expect(page.getByText('Non chiffré')).toHaveCount(0);
  const take = page.getByRole('button', { name: 'Récupérer le texte copié' });
  await expect(take).toBeDisabled();
  await bytes(page, 3, 0, 0, 0, 0, 0, 0, 3, 97, 98, 99);
  await expect(take).toBeEnabled();
  expect(await received(page, 'plugin:clipboard-manager|write_text')).toHaveLength(0);
  await take.click();
  await expect
    .poll(async () => (await received(page, 'plugin:clipboard-manager|write_text')).length)
    .toBe(1);
});

test('VNC : une image illisible ferme la liaison avec une explication', async ({ page }) => {
  await show(page);
  await bytes(page, 99, 0, 0, 0);
  await expect(page.getByText('n’a pas pu être affichée')).toBeVisible();
  await expect.poll(async () => (await received(page, 'session_close')).length).toBe(1);
});

test('VNC : avertissement sans bastion, champs utiles seulement', async ({ page }) => {
  await open(page, core, 'connexions');
  await page.getByRole('button', { name: 'Nouvelle connexion' }).first().click();
  const sheet = page.getByRole('dialog');
  await sheet.getByText('VNC', { exact: true }).click();
  await expect(sheet.getByRole('note')).toContainText('bastion');
  await expect(sheet.getByLabel('Port', { exact: true })).toHaveValue('5900');
  for (const label of ['Méthode', 'Commande', 'sudo', 'Encodage']) {
    await expect(sheet.getByLabel(label, { exact: true })).toHaveCount(0);
  }
  await sheet.getByLabel('Nom', { exact: true }).fill('poste');
  await sheet.getByLabel('Hôte').fill('poste.test');
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(sheet).toHaveCount(0);
  const [{ draft }] = (await received(page, 'connection_save')) as { draft: Connection }[];
  expect(draft).toMatchObject({ protocol: 'vnc', port: 5900, authMethod: 'password' });
});
