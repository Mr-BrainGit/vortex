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
  await say(page, { kind: 'copied', text: 'été €', shared: false }, -1, 'screen_open');
  await expect(take).toBeEnabled();
  expect(await received(page, 'plugin:clipboard-manager|write_text')).toHaveLength(0);
  await take.click();
  await expect
    .poll(async () => (await received(page, 'plugin:clipboard-manager|write_text')).length)
    .toBe(1);
});

test('RDP : copier et coller marchent sans bouton', async ({ page }) => {
  await open(page, { ...core, platform: 'macos' }, 'connexions');
  await page.getByRole('row', { name: /^poste / }).dblclick();
  await say(page, CONNECTED, -1, 'screen_open');
  const hello = [0, 8, 0, 8, 32, 24, 0, 1, 0, 1, 0, 1, 0, 1, 16, 8, 0, 0, 0, 0, 0, 0, 0, 0];
  await say(page, String.fromCharCode(...hello), -1, 'screen_open');
  const canvas = page.locator('app-screen-pane canvas');
  await expect(canvas).toBeFocused();
  const shares = async () =>
    (await received(page, 'screen_clipboard')).map((call) => call['active']);
  await expect.poll(async () => (await shares()).at(-1)).toBe(true);

  // Une copie faite là-bas arrive d'elle-même.
  await say(page, { kind: 'copied', text: 'été €', shared: true }, -1, 'screen_open');
  const written = () => received(page, 'plugin:clipboard-manager|write_text');
  await expect.poll(async () => (await written()).length).toBe(1);

  // Le serveur n'a rien ouvert : coller l'explique, puis se tait une fois l'échange possible.
  await page.keyboard.press('Meta+v');
  await expect(page.getByText('n’a pas ouvert le partage')).toBeVisible();
  await say(page, { kind: 'clipboard', state: 'refused' }, -1, 'screen_open');
  await page.keyboard.press('Meta+v');
  await expect(page.getByText('refuse le texte copié')).toBeVisible();

  // Le bastion peut aussi ne rien dire.
  await say(page, { kind: 'clipboard', state: 'ready' }, -1, 'screen_open');
  await page.keyboard.press('Meta+v');
  await expect(page.getByText('n’a pas demandé le texte copié')).toBeVisible();

  // Un mot de passe attend un geste.
  await page.evaluate(() => sessionStorage.setItem('offer', 'withheld'));
  await page.getByRole('button', { name: 'Regarder sans agir' }).click();
  await expect.poll(async () => (await shares()).at(-1)).toBe(false);
  const before = (await shares()).length;
  await page.getByRole('button', { name: 'Regarder sans agir' }).click();
  await canvas.focus();
  await expect.poll(async () => (await shares()).slice(before)).toContain(true);
  await page.keyboard.press('Meta+v');
  await expect(page.getByText('n’envoie pas un mot de passe')).toBeVisible();
});

test('RDP : ⌘ devient Ctrl pour coller, et n’ouvre rien en changeant d’application', async ({
  page,
}) => {
  await open(page, { ...core, platform: 'macos' }, 'connexions');
  await page.getByRole('row', { name: /^poste / }).dblclick();
  await say(page, CONNECTED, -1, 'screen_open');
  const hello = [0, 8, 0, 8, 32, 24, 0, 1, 0, 1, 0, 1, 0, 1, 16, 8, 0, 0, 0, 0, 0, 0, 0, 0];
  await say(page, String.fromCharCode(...hello), -1, 'screen_open');
  await expect(page.locator('app-screen-pane canvas')).toBeFocused();
  /** Touches reçues par le serveur : symbole, puis appui ou non. */
  const keys = () =>
    page.evaluate(() =>
      (globalThis as unknown as { calls: { name: string; args: unknown }[] }).calls
        .filter(({ name }) => name === 'screen_send')
        // Plusieurs messages de touche, de huit octets, peuvent partir ensemble.
        .flatMap(({ args }) => {
          const all = [...(args as Uint8Array)];
          return Array.from({ length: all.length / 8 }, (_, at) => all.slice(at * 8, at * 8 + 8));
        })
        .filter(([kind]) => kind === 4)
        .map((bytes) => `${((bytes[6] << 8) | bytes[7]).toString(16)}${bytes[1] ? '+' : '-'}`)
        .join(' '),
    );
  await page.keyboard.press('Meta+v');
  await expect.poll(keys).toBe('ffe3+ 76+ 76- ffe3-');
  // Le texte est relu juste avant les touches.
  const names = await page.evaluate(() =>
    (globalThis as unknown as { calls: { name: string }[] }).calls.map(({ name }) => name),
  );
  expect(names.lastIndexOf('screen_clipboard')).toBeLessThan(names.lastIndexOf('screen_send'));

  // ⌘Tab : la fenêtre perd le clavier avant que ⌘ remonte.
  await page.keyboard.down('Meta');
  await page.evaluate(() => window.dispatchEvent(new Event('blur')));
  await page.keyboard.up('Meta');
  await page.keyboard.press('Meta');
  await expect.poll(keys).toBe('ffe3+ 76+ 76- ffe3- ffeb+ ffeb-');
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

test('RDP : le bureau occupe seul tout l’écran, et la sortie reste à portée', async ({ page }) => {
  await connect(page);
  await say(page, CONNECTED, -1, 'screen_open');
  // Un bureau de 8 × 8 points, que ce serveur n'agrandit pas.
  const hello = [0, 8, 0, 8, 32, 24, 0, 1, 0, 1, 0, 1, 0, 1, 16, 8, 0, 0, 0, 0, 0, 0, 0, 0];
  await say(page, String.fromCharCode(...hello), -1, 'screen_open');
  const target = page.getByRole('application', { name: 'Écran de poste' });
  const window = () => received(page, 'plugin:window|set_fullscreen');
  const bar = page.getByRole('toolbar', { name: 'Plein écran' });

  await page.getByRole('button', { name: 'Plein écran', exact: true }).click();
  const { width, height } = page.viewportSize()!;
  await expect.poll(() => target.boundingBox()).toEqual({ x: 0, y: 0, width, height });
  await expect
    .poll(async () => (await received(page, 'session_resize')).at(-1)?.['size'])
    .toEqual({ columns: width, rows: height });
  expect(await window()).toMatchObject([{ value: true }]);
  await expect(bar).toContainText('poste');
  // Elle s'efface, puis revient par le bord du haut.
  await expect(bar).toHaveCount(0, { timeout: 8000 });
  await page.mouse.move(300, 300);
  await page.mouse.move(300, 1);
  await expect(bar).toBeVisible();
  await page.screenshot({ path: process.env['PHOTO'] ?? 'test-results/plein-ecran.png' });
  await page.mouse.move(300, 400);
  await expect(bar).toHaveCount(0);

  // Le clavier appartient au serveur, sauf pour sortir.
  await target.locator('canvas').focus();
  await page.keyboard.press('Escape');
  expect(await window()).toHaveLength(1);
  await page.keyboard.press('Control+Shift+Enter');
  await expect.poll(window).toMatchObject([{ value: true }, { value: false }]);
  await expect.poll(async () => (await target.boundingBox())!.width).toBeLessThan(width);
  await page.keyboard.press('Control+Shift+Enter');
  await expect(bar).toBeVisible();

  // Le bouton vert de macOS en fait sortir aussi.
  const native = (value: boolean) =>
    page.evaluate(async (value) => {
      const { __TAURI_INTERNALS__: core, fire } = globalThis as unknown as {
        __TAURI_INTERNALS__: { invoke: (name: string, args: object) => Promise<unknown> };
        fire: (event: string, payload: unknown) => void;
      };
      await core.invoke('plugin:window|set_fullscreen', { value });
      fire('tauri://resize', { width: 1, height: 1 });
    }, value);
  await native(true);
  await expect(bar).toBeVisible();
  await native(false);
  await expect(bar).toHaveCount(0);
  await page.getByRole('button', { name: 'Plein écran', exact: true }).click();

  // Le serveur a gardé sa taille : Vortex propose de se reconnecter.
  await bar.getByRole('button', { name: 'Ajuster la taille du bureau' }).click();
  expect(await received(page, 'plugin:dialog|message')).toHaveLength(1);
  await bar.getByRole('button', { name: 'Quitter le plein écran' }).click();
  await expect(bar).toHaveCount(0);
});
