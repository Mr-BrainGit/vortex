import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { FolderNode } from '../src/app/core/ipc/bindings/FolderNode';
import { open, received } from './fake-core';

const folder = (id: string, name: string, parentId: string | null = null): FolderNode => ({
  id,
  name,
  parentId,
  environment: null,
  ownEnvironment: null,
  color: null,
  tint: null,
  icon: null,
  depth: parentId ? 1 : 0,
  connectionCount: 1,
  defaults: { username: null, keyPath: null, jumpConnectionId: null },
  inherited: { username: null, keyPath: null, jumpConnectionId: null },
});
const server = (id: string, name: string, folderId: string | null = null): Connection => ({
  id,
  name,
  folderId,
  favorite: false,
  lastSession: null,
  protocol: 'ssh',
  host: `${name}.example`,
  port: 22,
  username: 'admin',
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
});

const folders = [folder('p', 'PROD'), folder('w', 'Web', 'p'), folder('t', 'TEST')];
const connections = [server('1', 'alpha', 'p'), server('2', 'beta', 'w'), server('3', 'gamma')];
const row = (page: Page, name: string) => page.getByRole('row', { name: new RegExp(`^${name} `) });
const list = (page: Page) => page.getByRole('grid', { name: 'Connexions' }).getByRole('rowgroup');

async function drag(
  page: Page,
  from: ReturnType<typeof row>,
  to: ReturnType<typeof row>,
  ratio = 0.5,
) {
  const [a, b] = [(await from.boundingBox())!, (await to.boundingBox())!];
  await page.mouse.move(a.x + 60, a.y + a.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + 60, b.y + b.height * ratio, { steps: 6 });
  await page.mouse.up();
}

test('créer une connexion l’enregistre puis la montre dans la liste', async ({ page }) => {
  await open(page, { platform: 'windows', folders }, 'dossiers/p');
  await expect(page.getByRole('heading', { name: 'PROD' })).toBeVisible();
  await page.keyboard.press('Control+Shift+N');
  const sheet = page.getByRole('dialog', { name: 'Nouvelle connexion' });
  await expect(sheet.getByLabel('Nom')).toBeFocused();
  await expect(sheet.getByRole('button', { name: 'Enregistrer' })).toBeDisabled();
  await sheet.getByLabel('Nom').fill('web-01');
  await sheet.getByLabel('Hôte').fill('192.0.2.7');
  await sheet.getByLabel('Méthode').selectOption({ label: 'Clé SSH' });
  await sheet.getByLabel('Clé privée').fill('~/.ssh/id_ed25519');
  await sheet.getByLabel('Tags').fill('nginx, web');
  await sheet.getByRole('button', { name: 'Tester l’accès' }).click();
  await expect(sheet.getByRole('status')).toContainText('refuse ce port');
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(sheet).toHaveCount(0);
  await expect(row(page, 'web-01')).toHaveAttribute('aria-selected', 'true');
  const [{ draft }] = await received(page, 'connection_save');
  expect(draft).toMatchObject({
    folderId: 'p',
    tags: ['nginx', 'web'],
    port: 22,
    authMethod: 'key',
  });
});

test('une erreur d’enregistrement garde la saisie à l’écran', async ({ page }) => {
  const failure = {
    code: 'invalid_input' as const,
    message: 'L’hôte n’est pas valide.',
    action: null,
    detail: null,
  };
  await open(
    page,
    { platform: 'macos', connections, failures: { connection_save: failure } },
    'connexions',
  );
  await row(page, 'alpha').click();
  await page.keyboard.press('F4');
  const sheet = page.getByRole('dialog', { name: 'Modifier la connexion' });
  await sheet.getByLabel('Hôte').fill('-x');
  await sheet.getByLabel('Hôte').press('Enter');
  await expect(sheet.getByRole('alert')).toContainText('n’est pas valide');
  await expect(sheet.getByLabel('Hôte')).toHaveValue('-x');
  // « Annuler » dans l'alerte du système : la feuille reste ouverte.
  await page.keyboard.press('Escape');
  await expect(sheet).toBeVisible();
});

test('un dossier montre ses sous-dossiers, et le filtre cherche partout', async ({ page }) => {
  await open(page, { platform: 'windows', folders, connections }, 'dossiers/p');
  await expect(page.getByText('2 connexions, 1 sous-dossier')).toBeVisible();
  await expect(row(page, 'gamma')).toHaveCount(0);
  await page.getByLabel('Filtrer la liste').fill('web');
  await expect(list(page).getByRole('row')).toHaveCount(1);
  await page.getByRole('link', { name: /Toutes les connexions/ }).click();
  await expect(page.getByLabel('Filtrer la liste')).toHaveValue('');
  await expect(list(page).getByRole('row')).toHaveCount(3);
});

test('la sélection au clavier s’étend et se supprime après confirmation', async ({ page }) => {
  await open(page, { platform: 'windows', connections, answer: 'Supprimer' }, 'connexions');
  await row(page, 'alpha').click();
  await page.keyboard.press('Shift+ArrowDown');
  await expect(page.getByText('2 connexions sélectionnées sur 3')).toBeVisible();
  await page.keyboard.press('Delete');
  await expect(list(page).getByRole('row')).toHaveCount(1);
  expect(await received(page, 'connections_delete')).toEqual([{ ids: ['1', '2'] }]);
});

test('sans confirmation, rien n’est supprimé', async ({ page }) => {
  await open(page, { platform: 'macos', connections }, 'connexions');
  await row(page, 'alpha').click();
  await page.keyboard.press('Meta+Backspace');
  await expect.poll(async () => (await received(page, 'plugin:dialog|message')).length).toBe(1);
  expect(await received(page, 'connections_delete')).toEqual([]);
});

test('glisser une connexion la range, glisser un dossier le déplace', async ({ page }) => {
  await open(page, { platform: 'macos', folders, connections }, 'connexions');
  const item = (name: string) => page.getByRole('treeitem', { name });
  await drag(page, row(page, 'gamma'), item('TEST'));
  await expect
    .poll(() => received(page, 'connections_move'))
    .toEqual([{ ids: ['3'], folderId: 't' }]);
  await drag(page, item('TEST'), item('PROD'), 0.1);
  await expect
    .poll(() => received(page, 'folder_move'))
    .toEqual([{ id: 't', parentId: null, beforeId: 'p' }]);
  // Un dossier ne se dépose pas dans l'un des siens.
  await item('PROD').press('ArrowRight');
  await drag(page, item('PROD'), item('Web'));
  expect(await received(page, 'folder_move')).toHaveLength(1);
  await expect(page.getByRole('heading', { name: 'Toutes les connexions' })).toBeVisible();
});

test('la palette trouve un serveur et s’y connecte', async ({ page }) => {
  await open(page, { platform: 'linux', folders, connections });
  await expect(page.getByRole('link', { name: /Toutes les connexions/ })).toContainText('3');
  await page.keyboard.press('Control+Shift+K');
  await page.getByRole('combobox', { name: 'Rechercher' }).fill('beta');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('tab', { name: 'beta' })).toBeVisible();
  expect(await received(page, 'session_open')).toMatchObject([{ connectionId: '2' }]);
});

test('l’import montre les doublons et n’importe que la sélection', async ({ page }) => {
  const item = (key: string, duplicate: boolean) => ({
    key,
    duplicate,
    selected: !duplicate,
    favorite: false,
    folderPath: [],
    jumpKey: null,
    warnings: [],
    connection: (({ id, favorite, lastSession, ...draft }) => (
      void [id, favorite, lastSession],
      draft
    ))(server(key, key)),
  });
  await open(
    page,
    {
      platform: 'windows',
      sshConfig: {
        source: 'Configuration SSH',
        folders: [],
        items: [item('neuf', false), item('connu', true)],
        skipped: [{ name: 'Blocs Match', reason: 'Ignorés.' }],
      },
    },
    'connexions',
  );
  await page.getByRole('button', { name: 'Importer…' }).click();
  const sheet = page.getByRole('dialog', { name: 'Importer des connexions' });
  await expect(sheet).toContainText('Déjà enregistrée');
  await expect(sheet).toContainText('Éléments ignorés : 1');
  await sheet.getByRole('button', { name: 'Importer 1 connexion' }).click();
  await expect(page.getByText('1 connexion importée.')).toBeVisible();
});

test('1 000 connexions restent fluides', async ({ page }) => {
  const many = Array.from({ length: 1000 }, (_, i) => server(String(i), `srv-${i}`));
  await open(page, { platform: 'windows', connections: many }, 'connexions');
  await expect(row(page, 'srv-0')).toBeVisible();
  // Seules les lignes proches de l'écran existent.
  expect(await list(page).getByRole('row').count()).toBeLessThan(100);
  await row(page, 'srv-0').click();
  await page.keyboard.press('End');
  await expect(row(page, 'srv-999')).toBeInViewport();
  const duration = await page
    .getByLabel('Filtrer la liste')
    .evaluate(async (field: HTMLInputElement) => {
      const start = performance.now();
      field.value = '77';
      field.dispatchEvent(new Event('input'));
      await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
      return performance.now() - start;
    });
  expect(duration).toBeLessThan(200);
  await expect(page.getByText('19 résultats sur 1000')).toBeVisible();
});

for (const platform of ['macos', 'windows'] as const) {
  test(`${platform} : la liste et la feuille tiennent dans la plus petite fenêtre`, async ({
    page,
  }) => {
    await open(page, { platform, folders, connections }, 'connexions');
    await page.setViewportSize({ width: 800, height: 560 });
    await row(page, 'alpha').click();
    await page.keyboard.press('F4');
    const sheet = page.getByRole('dialog');
    await expect(sheet.getByRole('button', { name: 'Enregistrer' })).toBeInViewport();
    const overflow = await sheet.evaluate((dialog) =>
      [document.documentElement, ...dialog.querySelectorAll('form > div')].map(
        (box) => box.scrollWidth - box.clientWidth,
      ),
    );
    expect(Math.max(...overflow)).toBeLessThanOrEqual(0);
  });
}

test('une connexion reprend les réglages de son dossier, ou les refuse', async ({ page }) => {
  const inherited = {
    username: { value: 'deploy', folderId: 'p' },
    keyPath: null,
    jumpConnectionId: { value: '3', folderId: 'p' },
  };
  await open(
    page,
    { platform: 'linux', folders: [{ ...folders[0], inherited }], connections },
    'dossiers/p',
  );
  await expect(page.getByRole('heading', { name: folders[0].name, level: 1 })).toBeVisible();
  await page.keyboard.press('Control+Shift+N');
  const sheet = page.getByRole('dialog', { name: 'Nouvelle connexion' });
  await expect(sheet.getByLabel('Utilisateur')).toHaveAttribute('placeholder', 'deploy');
  const jump = sheet.getByLabel('Bastion');
  await expect(jump.locator('option:checked')).toHaveText('Celui du dossier (gamma)');
  await jump.selectOption({ label: 'Connexion directe' });
  await sheet.getByLabel('Nom').fill('web');
  await sheet.getByLabel('Hôte').fill('192.0.2.7');
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(sheet).toHaveCount(0);
  const [{ draft }] = await received(page, 'connection_save');
  expect(draft).toMatchObject({
    username: null,
    jumpConnectionId: null,
    loginSecretId: null,
    sudoSecretId: null,
    options: { direct: true },
  });
});
