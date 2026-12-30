import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { FileEntry } from '../src/app/core/ipc/bindings/FileEntry';
import type { FolderNode } from '../src/app/core/ipc/bindings/FolderNode';
import type { TransferState } from '../src/app/core/ipc/bindings/TransferState';
import { CONNECTED, fire, open, received, say, type FakeCore } from './fake-core';

const none = { username: null, keyPath: null, jumpConnectionId: null };
const prod: FolderNode = {
  id: 'p',
  name: 'PROD',
  parentId: null,
  environment: 'production',
  ownEnvironment: 'production',
  color: null,
  tint: null,
  icon: null,
  depth: 0,
  connectionCount: 2,
  defaults: none,
  inherited: none,
};
const server = (id: string, name: string, protocol: Connection['protocol']): Connection => ({
  id,
  name,
  folderId: 'p',
  favorite: false,
  lastSession: null,
  protocol,
  host: `${name}.example`,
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
});
const file = (name: string, size: number, patch: Partial<FileEntry> = {}): FileEntry => ({
  name,
  kind: 'file',
  link: false,
  hidden: name.startsWith('.'),
  size,
  modified: 1766650000,
  mode: 0o644,
  ...patch,
});
const dir = (name: string) => file(name, 4096, { kind: 'folder', mode: 0o755 });
const core = (patch: Partial<FakeCore> = {}): FakeCore => ({
  platform: 'macos',
  folders: [prod],
  connections: [server('1', 'alpha', 'ssh'), server('2', 'beta', 'sftp')],
  remoteFiles: {
    '/home/admin': [file('nginx.conf', 3100), dir('www'), file('.bashrc', 220)],
    '/home/admin/www': [file('index.html', 900)],
  },
  localFiles: {
    '/Users/moi': [file('archive.tar.gz', 48_200_000, { mode: null }), file('.DS_Store', 6000)],
  },
  ...patch,
});

const local = (page: Page) => page.getByRole('grid', { name: 'Fichiers de Cet ordinateur' });
const remote = (page: Page) => page.getByRole('grid', { name: 'Fichiers de alpha' });
const item = (grid: ReturnType<typeof local>, name: string) =>
  grid.getByRole('row').filter({ hasText: name });

/** Terminal connecté, puis ses fichiers. */
async function browse(page: Page, options: Partial<FakeCore> = {}): Promise<void> {
  await open(page, core(options), 'connexions');
  await page.getByRole('row', { name: /^alpha / }).dblclick();
  await say(page, CONNECTED);
  await page.getByRole('button', { name: 'Fichiers du serveur' }).click();
  await expect(page.getByRole('heading', { name: 'alpha, fichiers', level: 1 })).toBeVisible();
  await expect.poll(async () => (await received(page, 'files_open')).length).toBe(1);
  await say(page, CONNECTED, -1, 'files_open');
  await expect(item(remote(page), 'nginx.conf')).toBeVisible();
}

const progress = async (page: Page, patch: Partial<TransferState>) => {
  const count = (await received(page, 'transfer_start')).length;
  expect(count).toBeGreaterThan(0);
  await fire(page, 'transfer-changed', {
    id: 't100',
    status: 'running',
    name: 'archive.tar.gz',
    items: 1,
    filesDone: 0,
    filesTotal: 1,
    bytesDone: 0,
    bytesTotal: 48_200_000,
    skipped: 0,
    failed: 0,
    failures: [],
    error: null,
    ...patch,
  });
};

test('les fichiers s’ouvrent depuis la session connectée, sans nouvelle identification', async ({
  page,
}) => {
  await browse(page);
  const terminal = (await received(page, 'session_open'))[0];
  expect((await received(page, 'files_open'))[0]).toMatchObject({
    connectionId: '1',
    share: terminal['id'],
  });
  await expect(item(remote(page), 'nginx.conf')).toContainText('3,1 ko');
  await expect(item(remote(page), 'nginx.conf')).toContainText('-rw-r--r--');
  // Le dossier vient en tête. Les fichiers cachés du serveur sont montrés, pas ceux du Mac.
  await expect(remote(page).getByRole('row').nth(1)).toContainText('www');
  await expect(item(remote(page), '.bashrc')).toBeVisible();
  await expect(item(local(page), 'archive.tar.gz')).toBeVisible();
  await expect(item(local(page), '.DS_Store')).toHaveCount(0);

  // Demander à nouveau les fichiers montre le même onglet.
  await page.getByRole('tab', { name: 'alpha', exact: true }).click();
  await page.getByRole('button', { name: 'Fichiers du serveur' }).click();
  await expect(page.getByRole('tab')).toHaveCount(2);
  expect(await received(page, 'files_open')).toHaveLength(1);
});

test('parcourir au clavier : ouvrir, remonter, retrouver sa place', async ({ page }) => {
  await browse(page);
  await item(remote(page), 'www').click();
  await page.keyboard.press('Enter');
  await expect(item(remote(page), 'index.html')).toBeVisible();
  await page.keyboard.press('Backspace');
  await expect(item(remote(page), 'www')).toHaveAttribute('aria-selected', 'true');
  await page.keyboard.type('ngi');
  await expect(item(remote(page), 'nginx.conf')).toHaveAttribute('aria-selected', 'true');
});

test('envoyer, suivre l’avancement, annuler puis réessayer', async ({ page }) => {
  await browse(page);
  await item(local(page), 'archive.tar.gz').click();
  await page.getByRole('button', { name: 'Envoyer' }).click();
  const share = (await received(page, 'files_open'))[0]['id'];
  await expect
    .poll(() => received(page, 'transfer_start'))
    .toEqual([
      {
        order: {
          source: null,
          paths: ['/Users/moi/archive.tar.gz'],
          target: share,
          folder: '/home/admin',
          conflict: null,
        },
      },
    ]);
  await expect(page.getByText('Cet ordinateur vers alpha')).toBeVisible();
  await progress(page, { bytesDone: 29_900_000 });
  await expect(page.getByText(/29,9.Mo sur 48,2.Mo/)).toBeVisible();
  await expect(page.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '62');
  await page.getByRole('button', { name: 'Annuler' }).click();
  expect(await received(page, 'transfer_cancel')).toEqual([{ id: 't100' }]);
  await progress(page, { status: 'cancelled' });
  await page.getByRole('button', { name: 'Réessayer' }).click();
  expect(await received(page, 'transfer_retry')).toHaveLength(1);
  const before = (await received(page, 'remote_list')).length;
  await progress(page, { status: 'running' });
  await progress(page, { status: 'done', filesDone: 1, bytesDone: 48_200_000 });
  await expect(page.getByText(/Terminé, 48,2.Mo/)).toBeVisible();
  await expect
    .poll(async () => (await received(page, 'remote_list')).length)
    .toBeGreaterThan(before);
});

test('déposer des fichiers du Finder sur la liste, puis sur un dossier', async ({ page }) => {
  await browse(page);
  const drop = async (target: ReturnType<typeof item>) => {
    const box = (await target.boundingBox())!;
    const position = { x: box.x + 40, y: box.y + box.height / 2 };
    await fire(page, 'tauri://drag-over', { position });
    await fire(page, 'tauri://drag-drop', { paths: ['/Users/moi/a', '/Users/moi/b'], position });
  };
  await drop(item(remote(page), 'nginx.conf'));
  await drop(item(remote(page), 'www'));
  // Le panneau de cet ordinateur n'est pas une destination : rien n'est copié.
  await drop(item(local(page), 'archive.tar.gz'));
  await expect
    .poll(async () =>
      (await received(page, 'transfer_start')).map(({ order }) => {
        const { paths, folder } = order as { paths: string[]; folder: string };
        return [paths.length, folder];
      }),
    )
    .toEqual([
      [2, '/home/admin'],
      [2, '/home/admin/www'],
    ]);
});

test('glisser d’un panneau à l’autre copie, dans un dossier du serveur déplace', async ({
  page,
}) => {
  await browse(page);
  const drag = async (from: ReturnType<typeof item>, to: ReturnType<typeof item>) => {
    const [a, b] = [(await from.boundingBox())!, (await to.boundingBox())!];
    await page.mouse.move(a.x + 40, a.y + 10);
    await page.mouse.down();
    await page.mouse.move(b.x + 40, b.y + 10, { steps: 5 });
    await page.mouse.up();
  };
  await drag(item(remote(page), 'nginx.conf'), item(local(page), 'archive.tar.gz'));
  await expect
    .poll(() => received(page, 'transfer_start'))
    .toMatchObject([
      { order: { paths: ['/home/admin/nginx.conf'], target: null, folder: '/Users/moi' } },
    ]);
  await drag(item(remote(page), 'nginx.conf'), item(remote(page), 'www'));
  await expect
    .poll(() => received(page, 'remote_rename'))
    .toMatchObject([{ from: '/home/admin/nginx.conf', to: '/home/admin/www/nginx.conf' }]);
});

test('un nom déjà pris demande un choix avant toute copie', async ({ page }) => {
  await browse(page, { conflicts: [{ name: 'archive.tar.gz', folder: false }] });
  await item(local(page), 'archive.tar.gz').click();
  await page.keyboard.press('F5');
  await expect(page.getByRole('dialog')).toContainText('« archive.tar.gz » existe déjà');
  await expect(page.getByRole('radio', { name: /Garder les deux/ })).toBeChecked();
  await page.getByRole('radio', { name: /Remplacer/ }).check();
  await page.getByRole('button', { name: 'Continuer' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  const orders = (await received(page, 'transfer_start')).map(({ order }) => order);
  expect(orders).toMatchObject([{ conflict: null }, { conflict: 'replace' }]);
});

test('créer, renommer, changer les droits, supprimer après accord', async ({ page }) => {
  await browse(page, { answer: 'Supprimer' });
  await page.getByRole('button', { name: 'Nouveau dossier sur le serveur' }).click();
  await page.getByRole('dialog').getByLabel('Nom').fill('a/b');
  await expect(page.getByRole('alert')).toContainText('barre oblique');
  await page.getByRole('dialog').getByLabel('Nom').fill('sauvegardes');
  await page.getByRole('button', { name: 'Créer' }).click();
  await expect(item(remote(page), 'sauvegardes')).toHaveAttribute('aria-selected', 'true');

  await item(remote(page), 'nginx.conf').click();
  await page.keyboard.press('F2');
  await page.getByRole('dialog').getByLabel('Nom').fill('nginx.old');
  await page.getByRole('button', { name: 'Renommer' }).click();
  await expect(item(remote(page), 'nginx.old')).toHaveAttribute('aria-selected', 'true');

  await remote(page).locator('.viewport').press('Meta+i');
  await page.getByLabel('Groupe, Écrire').check();
  await expect(page.getByLabel('En octal')).toHaveValue('664');
  await page.getByLabel('En octal').fill('79');
  await expect(page.getByRole('button', { name: 'Appliquer' })).toBeDisabled();
  await page.getByLabel('En octal').fill('600');
  await page.getByRole('button', { name: 'Appliquer' }).click();
  await expect(item(remote(page), 'nginx.old')).toContainText('-rw-------');

  await page.getByRole('button', { name: 'Supprimer du serveur' }).click();
  await expect(item(remote(page), 'nginx.old')).toHaveCount(0);
  const [alert] = await received(page, 'plugin:dialog|message');
  expect(JSON.stringify(alert)).toContain('définitive');
});

test('modifier un fichier, sans écraser la version de quelqu’un d’autre', async ({ page }) => {
  await browse(page);
  await item(remote(page), 'nginx.conf').dblclick();
  const editor = page.getByRole('textbox', { name: 'Contenu de nginx.conf' });
  await expect(editor).toBeFocused();
  await expect(editor).toContainText('listen 80;');
  await expect(page.getByRole('button', { name: 'Enregistrer' })).toBeDisabled();
  await page.keyboard.type('# note');
  await page.keyboard.press('ControlOrMeta+s');
  await expect.poll(async () => (await received(page, 'remote_write_text')).length).toBe(1);
  expect((await received(page, 'remote_write_text'))[0]).toMatchObject({
    text: '# noteserver {\n  listen 80;\n}\n',
    expected: { size: 25, modified: 1 },
  });
  await expect(page.getByRole('button', { name: 'Enregistrer' })).toBeDisabled();

  await page.evaluate(() => sessionStorage.setItem('changed', '1'));
  await page.keyboard.type('!');
  await page.getByRole('button', { name: 'Enregistrer' }).click();
  // « Annuler » : la saisie reste, rien n'est remplacé.
  await expect
    .poll(async () => (await received(page, 'plugin:dialog|message')).length)
    .toBeGreaterThan(0);
  expect(await received(page, 'remote_write_text')).toHaveLength(2);
  await expect(editor).toContainText('# note!');
});

test('une connexion SFTP ouvre directement ses fichiers, et l’écran Fichiers aussi', async ({
  page,
}) => {
  await open(page, core({ platform: 'windows' }), 'fichiers');
  await page.getByRole('button', { name: /beta/ }).click();
  await expect(page.getByRole('heading', { name: 'beta, fichiers', level: 1 })).toBeVisible();
  expect(await received(page, 'session_open')).toHaveLength(0);
  expect(await received(page, 'files_open')).toMatchObject([{ connectionId: '2', share: null }]);
});

test('fermer pendant un transfert demande confirmation', async ({ page }) => {
  await browse(page, { answer: 'Annuler' });
  await item(local(page), 'archive.tar.gz').click();
  await page.getByRole('button', { name: 'Envoyer' }).click();
  await expect(page.getByText('Cet ordinateur vers alpha')).toBeVisible();
  await page.getByRole('button', { name: 'Fermer l’onglet alpha, fichiers' }).click();
  await expect(page.getByRole('heading', { name: 'alpha, fichiers', level: 1 })).toBeVisible();
  const [alert] = await received(page, 'plugin:dialog|message');
  expect(JSON.stringify(alert)).toContain('Interrompre le transfert en cours');
  // Une fois arrivé, l'onglet se ferme sans question.
  await progress(page, { status: 'done' });
  await page.getByRole('button', { name: 'Fermer l’onglet alpha, fichiers' }).click();
  await expect(page.getByRole('heading', { name: 'alpha', level: 1 })).toBeVisible();
  expect(await received(page, 'plugin:dialog|message')).toHaveLength(1);
});

for (const platform of ['macos', 'windows'] as const) {
  test(`${platform} : les deux panneaux tiennent dans la plus petite fenêtre`, async ({ page }) => {
    await page.setViewportSize({ width: 800, height: 560 });
    await browse(page, { platform });
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    expect(overflow).toBeLessThanOrEqual(0);
    await expect(item(remote(page), 'nginx.conf')).toContainText('3,1');
    await page.getByRole('button', { name: 'Deux panneaux' }).click();
    await expect(local(page)).toHaveCount(0);
  });
}
