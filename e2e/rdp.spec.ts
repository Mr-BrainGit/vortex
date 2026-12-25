import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import { CONNECTED, open, received, say, type FakeCore } from './fake-core';

const core: FakeCore = {
  platform: 'linux',
  connections: [
    {
      id: '1',
      name: 'poste',
      folderId: null,
      favorite: false,
      lastSession: null,
      protocol: 'rdp',
      host: 'poste.test',
      port: 3389,
      username: 'BUREAU\\alice',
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

async function connect(page: Page): Promise<void> {
  await open(page, core, 'connexions');
  await page.getByRole('row', { name: /^poste / }).dblclick();
}

test('RDP : le serveur apprend la taille du panneau', async ({ page }) => {
  await connect(page);
  const target = page.getByRole('application', { name: 'Écran de poste' });
  const sizes = () =>
    received(page, 'session_resize') as Promise<{ size: { columns: number; rows: number } }[]>;
  const box = (await target.boundingBox())!;
  await expect
    .poll(async () => (await sizes()).at(-1)?.size)
    // La bordure du haut n'est pas de l'écran.
    .toEqual({ columns: Math.round(box.width), rows: Math.round(box.height) - 1 });
  await page.setViewportSize({ width: 1000, height: 700 });
  await expect
    .poll(async () => (await sizes()).at(-1)?.size.columns)
    .toBeLessThan(Math.round(box.width));
});

test('RDP : le texte copié passe par le cœur, dans les deux sens', async ({ page }) => {
  await connect(page);
  if (CONNECTED.kind !== 'connected') return;
  const info = { ...CONNECTED.info, algorithm: null, fingerprint: null, encrypted: true };
  await say(page, { ...CONNECTED, info }, -1, 'screen_open');
  await expect(page.getByText('Non chiffré')).toHaveCount(0);
  const take = page.getByRole('button', { name: 'Récupérer le texte copié' });
  await expect(take).toBeDisabled();
  // L'écran s'annonce : 8 × 8 points, sans nom.
  const hello = [0, 8, 0, 8, 32, 24, 0, 1, 0, 1, 0, 1, 0, 1, 16, 8, 0, 0, 0, 0, 0, 0, 0, 0];
  await say(page, String.fromCharCode(...hello), -1, 'screen_open');
  await say(page, { kind: 'copied', text: 'été €' }, -1, 'screen_open');
  await expect(take).toBeEnabled();
  expect(await received(page, 'plugin:clipboard-manager|write_text')).toHaveLength(0);
  await take.click();
  await expect
    .poll(async () => (await received(page, 'plugin:clipboard-manager|write_text')).length)
    .toBe(1);
});

test('RDP : le formulaire ne demande que ce qui sert', async ({ page }) => {
  await open(page, core, 'connexions');
  await page.getByRole('button', { name: 'Nouvelle connexion' }).first().click();
  const sheet = page.getByRole('dialog');
  await sheet.getByText('RDP', { exact: true }).click();
  await expect(sheet.getByRole('note')).toHaveCount(0);
  await expect(sheet.getByLabel('Port', { exact: true })).toHaveValue('3389');
  for (const label of ['Méthode', 'Commande', 'sudo', 'Encodage']) {
    await expect(sheet.getByLabel(label, { exact: true })).toHaveCount(0);
  }
  await sheet.getByLabel('Nom', { exact: true }).fill('serveur');
  await sheet.getByLabel('Hôte').fill('serveur.test');
  await sheet.getByLabel('Utilisateur').fill('BUREAU\\Jean Petit');
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(sheet).toHaveCount(0);
  const [{ draft }] = (await received(page, 'connection_save')) as { draft: Connection }[];
  expect(draft).toMatchObject({ protocol: 'rdp', port: 3389, authMethod: 'password' });
});
