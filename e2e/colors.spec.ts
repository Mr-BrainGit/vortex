import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { FolderNode } from '../src/app/core/ipc/bindings/FolderNode';
import { contrast } from '../src/app/core/appearance/color';
import { open, type FakeCore } from './fake-core';

const none = { username: null, keyPath: null, jumpConnectionId: null };
const folder: FolderNode = {
  id: 'p',
  name: 'PROD',
  parentId: null,
  environment: null,
  ownEnvironment: null,
  color: null,
  tint: null,
  icon: null,
  depth: 0,
  connectionCount: 2,
  defaults: none,
  inherited: none,
};
const server = (id: string, name: string): Connection => ({
  id,
  name,
  folderId: 'p',
  favorite: false,
  lastSession: null,
  protocol: 'ssh',
  host: `${name}.example`,
  port: 22,
  username: 'admin',
  authMethod: 'agent',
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
const core = (more: Partial<FakeCore> = {}): FakeCore => ({
  platform: 'macos',
  folders: [folder],
  connections: [server('1', 'alpha'), server('2', 'beta')],
  ...more,
});
interface Fake {
  choose: (text: string) => void;
  checked: () => string[];
}
const choose = (page: Page, text: string) =>
  page.evaluate((text) => (window as unknown as Fake).choose(text), text);
const checked = (page: Page) => page.evaluate(() => (window as unknown as Fake).checked());
const row = (page: Page, name: string) => page.getByRole('row', { name: new RegExp(`^${name} `) });
const tab = (page: Page, name: string) => page.locator('.tab', { hasText: name });

test('un clic droit colore un dossier, et ses connexions prennent sa couleur', async ({ page }) => {
  await open(page, core(), 'connexions');
  const item = page.getByRole('treeitem', { name: 'PROD' });
  await item.click({ button: 'right' });
  await expect.poll(() => checked(page)).toEqual(['Par défaut']);
  await choose(page, 'Orange');
  await expect(item.locator('svg.text-orange')).toBeVisible();
  await page.getByRole('link', { name: 'Toutes les connexions' }).click();
  await expect(row(page, 'alpha').locator('.text-orange').first()).toBeVisible();
  await item.click({ button: 'right' });
  await expect.poll(() => checked(page)).toEqual(['Orange']);
});

test('plusieurs connexions reçoivent une couleur ensemble', async ({ page }) => {
  await open(page, core(), 'connexions');
  await row(page, 'alpha').click();
  await row(page, 'beta').click({ modifiers: ['Shift'] });
  await row(page, 'beta').click({ button: 'right' });
  await choose(page, 'Bleu');
  for (const name of ['alpha', 'beta'])
    await expect(row(page, name).locator('.text-blue').first()).toBeVisible();
});

test('un onglet prend la couleur de son serveur, ou la sienne', async ({ page }) => {
  const connections = [{ ...server('1', 'alpha'), color: 'green' as const }, server('2', 'beta')];
  await open(page, core({ connections }), 'connexions');
  for (const name of ['alpha', 'beta']) {
    await page.getByRole('link', { name: 'Toutes les connexions' }).click();
    await row(page, name).dblclick();
  }
  await expect(tab(page, 'alpha').locator('.tint')).toHaveClass(/colored text-ok/);
  await expect(tab(page, 'beta').locator('.tint')).toHaveClass(/text-accent-ink/);
  await tab(page, 'alpha').click({ button: 'right' });
  await expect.poll(() => checked(page)).toEqual(['Celle du serveur']);
  await choose(page, 'Rose');
  await expect(tab(page, 'alpha').locator('.tint')).toHaveClass(/colored text-pink/);
  // La connexion garde la sienne.
  await page.getByRole('link', { name: 'Toutes les connexions' }).click();
  await expect(row(page, 'alpha').locator('.text-ok').first()).toBeVisible();
});

test('l’éditeur de dossier propose les couleurs en pastilles', async ({ page }) => {
  await open(page, core(), 'connexions');
  await page.getByRole('treeitem', { name: 'PROD' }).focus();
  await page.keyboard.press('F2');
  const colors = page.getByRole('radiogroup', { name: 'Couleur' });
  await expect(colors.getByRole('radio')).toHaveCount(10);
  await colors.getByRole('radio', { name: 'Violet' }).check({ force: true });
  await page.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(
    page.getByRole('treeitem', { name: 'PROD' }).locator('svg.text-personal'),
  ).toBeVisible();
});

for (const platform of ['macos', 'windows', 'linux'] as const) {
  for (const theme of ['light', 'dark'] as const) {
    test(`${platform} ${theme} : l’onglet affiché se distingue et reste lisible`, async ({
      page,
    }) => {
      const colors = ['red', 'orange', 'amber', 'green', 'teal', 'blue', 'violet', 'pink'] as const;
      const connections = colors.map((color, i) => ({ ...server(`${i}`, color), color }));
      await open(page, core({ platform, theme, connections }), 'connexions');
      for (const name of colors) {
        await page.getByRole('link', { name: 'Toutes les connexions' }).click();
        await row(page, name).dblclick();
        await expect(page.locator('.tab.shown', { hasText: name })).toBeVisible();
      }
      await page.setViewportSize({ width: 1500, height: 820 });
      // Couleurs réellement affichées, teinte comprise.
      const seen = await page.evaluate(() => {
        const context = document.createElement('canvas').getContext('2d', {
          willReadFrequently: true,
        })!;
        const mix = (...layers: string[]) => {
          for (const layer of layers) {
            context.fillStyle = layer;
            context.fillRect(0, 0, 1, 1);
          }
          const [r, g, b] = context.getImageData(0, 0, 1, 1).data;
          return `#${[r, g, b].map((v) => v.toString(16).padStart(2, '0')).join('')}`;
        };
        const root = getComputedStyle(document.documentElement);
        const mac = document.documentElement.dataset['platform'] === 'macos';
        const bar = root.getPropertyValue(mac ? '--control' : '--chrome').trim();
        return [...document.querySelectorAll<HTMLElement>('.tab')].map((item) => {
          const tint = getComputedStyle(item.querySelector('.tint')!);
          const own = getComputedStyle(item);
          const back = mix(bar, own.backgroundColor, tint.backgroundColor);
          return { back, text: mix(back, own.color), mark: mix(back, tint.color) };
        });
      });
      expect(seen).toHaveLength(colors.length);
      for (const { back, text, mark } of seen) {
        expect(contrast(text, back)).toBeGreaterThanOrEqual(4.5);
        expect(contrast(mark, back)).toBeGreaterThanOrEqual(3);
      }
    });
  }
}
