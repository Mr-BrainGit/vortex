import { expect, test } from '@playwright/test';
import { contrast } from '../src/app/core/appearance/color';
import type { SavedConnection } from '../src/app/core/ipc/bindings/SavedConnection';
import { open } from './fake-core';

const server: SavedConnection = {
  id: '1',
  name: 'Serveur de test',
  host: '192.0.2.10',
  folder: 'Essais',
  environment: 'production',
};

test.describe('Repli de la barre latérale', () => {
  test('Mac : elle disparaît, le bouton reste et le choix est mémorisé', async ({ page }) => {
    await open(page, { platform: 'macos' });
    await page.getByRole('button', { name: 'Masquer la barre latérale' }).click();
    await expect(page.getByRole('navigation')).toHaveCount(0);
    await page.reload();
    await expect(page.getByRole('navigation')).toHaveCount(0);
    await page.getByRole('button', { name: 'Afficher la barre latérale' }).click();
    await expect(page.getByRole('navigation')).toBeVisible();
  });

  test('Windows : il reste une bande d’icônes de 48 px', async ({ page }) => {
    await open(page, { platform: 'windows' });
    await expect(page.getByRole('heading', { name: 'Tableau de bord' })).toBeVisible();
    await page.keyboard.press('Control+Shift+B');
    await expect(page.getByRole('complementary')).toHaveCSS('width', '48px');
    await page.getByRole('link', { name: 'Clés SSH' }).click();
    await expect(page.getByRole('heading', { name: 'Clés SSH' })).toBeVisible();
  });

  test('elle se replie seule sous 960 px, sans changer le choix mémorisé', async ({ page }) => {
    await open(page, { platform: 'windows' });
    const aside = page.getByRole('complementary');
    await expect(aside).toHaveCSS('width', '248px');
    await page.setViewportSize({ width: 900, height: 700 });
    await expect(aside).toHaveCSS('width', '48px');
    await page.setViewportSize({ width: 1280, height: 820 });
    await expect(aside).toHaveCSS('width', '248px');
  });

  test('sa largeur se règle à la souris, entre 200 et 360 px', async ({ page }) => {
    await open(page, { platform: 'windows' });
    const handle = page.getByRole('separator');
    const box = (await handle.boundingBox())!;
    await page.mouse.move(box.x + 4, 300);
    await page.mouse.down();
    await page.mouse.move(box.x + 64, 300);
    await expect(handle).toHaveAttribute('aria-valuenow', '308');
    await page.mouse.move(1000, 300);
    await page.mouse.up();
    await expect(handle).toHaveAttribute('aria-valuenow', '360');
    await page.reload();
    await expect(page.getByRole('separator')).toHaveAttribute('aria-valuenow', '360');
  });
});

test('la recherche s’utilise entièrement au clavier', async ({ page }) => {
  await open(page, { platform: 'linux' });
  await expect(page.getByRole('heading', { name: 'Tableau de bord' })).toBeVisible();
  await page.keyboard.press('Control+Shift+K');
  const field = page.getByRole('combobox', { name: 'Rechercher' });
  await expect(field).toBeFocused();
  await field.fill('reglages');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Réglages' })).toBeVisible();
  await expect(page.getByRole('dialog')).toBeHidden();

  await page.keyboard.press('Control+Shift+K');
  await field.fill('zzz');
  await expect(page.getByText('Aucun résultat')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toBeHidden();
  await page.keyboard.press('Control+Shift+K');
  await expect(field).toHaveValue('');
});

test('le thème change tout de suite et reste après rechargement', async ({ page }) => {
  await open(page, { platform: 'macos' }, 'reglages');
  await page.getByText('Sombre', { exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.reload();
  await expect(page.getByRole('radio', { name: 'Sombre' })).toBeChecked();
});

test('une durée de conservation invalide est refusée', async ({ page }) => {
  await open(page, { platform: 'linux' }, 'reglages');
  const field = page.getByLabel('Conservation, en jours');
  await field.fill('500');
  await field.blur();
  await expect(field).toHaveValue('14');
});

test('le tableau de bord vide ne contient aucune donnée inventée', async ({ page }) => {
  await open(page, { platform: 'macos' });
  await expect(page.getByText('Aucun serveur enregistré')).toBeVisible();
  await expect(page.getByRole('table')).toHaveCount(0);
});

test('le tableau de bord affiche les données du cœur', async ({ page }) => {
  await open(page, {
    platform: 'windows',
    dashboard: {
      serverCount: 1,
      activeSessionCount: 0,
      favoriteCount: 1,
      recent: [{ connection: server, startedAt: new Date().toISOString(), state: 'failed' }],
      favorites: [server],
    },
  });
  await expect(
    page.getByRole('row', { name: /Serveur de test Essais Échec à l’instant/ }),
  ).toBeVisible();
  await expect(page.getByRole('region', { name: 'Favoris' })).toContainText('192.0.2.10');
});

test('l’arborescence se parcourt au clavier', async ({ page }) => {
  const folder = {
    environment: null,
    ownEnvironment: null,
    color: null,
    tint: null,
    icon: null,
    connectionCount: 0,
    defaults: { username: null, keyPath: null, jumpConnectionId: null },
    inherited: { username: null, keyPath: null, jumpConnectionId: null },
  };
  await open(page, {
    platform: 'macos',
    folders: [
      { ...folder, id: 'a', parentId: null, name: 'Parent', depth: 0 },
      { ...folder, id: 'b', parentId: 'a', name: 'Enfant', depth: 1 },
    ],
  });
  await page.getByRole('treeitem', { name: 'Parent' }).focus();
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('treeitem', { name: 'Enfant' })).toBeFocused();
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');
  await expect(page.getByRole('treeitem', { name: 'Enfant' })).toHaveCount(0);
});

test('une base inaccessible affiche la cause et l’action', async ({ page }) => {
  await open(page, {
    platform: 'macos',
    bootstrapError: {
      code: 'storage_too_recent',
      message: 'La base vient d’une version plus récente.',
      action: 'Mettez Vortex à jour.',
      detail: null,
    },
  });
  await expect(page.getByRole('alert')).toContainText('Mettez Vortex à jour.');
  await expect(page.getByRole('navigation')).toHaveCount(0);
});

for (const platform of ['macos', 'windows', 'linux'] as const) {
  for (const theme of ['light', 'dark'] as const) {
    test(`${platform} ${theme} : textes lisibles et aucun débordement`, async ({ page }) => {
      await open(page, { platform, theme, accent: '#ffc600' }, 'reglages');
      await expect(page.getByRole('heading', { name: 'Réglages' })).toBeVisible();
      const [ink, muted, surface, group] = await page.evaluate(() => {
        const style = getComputedStyle(document.documentElement);
        return ['--ink', '--muted', '--surface', '--group'].map((n) =>
          style.getPropertyValue(n).trim(),
        );
      });
      for (const text of [ink, muted]) {
        expect(contrast(text, surface)).toBeGreaterThanOrEqual(4.5);
        expect(contrast(text, group)).toBeGreaterThanOrEqual(4.5);
      }
      await page.setViewportSize({ width: 800, height: 560 });
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      expect(overflow).toBeLessThanOrEqual(0);
    });
  }
}
