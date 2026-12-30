import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { FolderNode } from '../src/app/core/ipc/bindings/FolderNode';
import type { SessionEvent } from '../src/app/core/ipc/bindings/SessionEvent';
import { CONNECTED, open, received, say, type FakeCore } from './fake-core';

const none = { username: null, keyPath: null, jumpConnectionId: null };
const folder: FolderNode = {
  id: 'p',
  name: 'PROD',
  parentId: null,
  environment: 'production',
  ownEnvironment: 'production',
  color: null,
  tint: null,
  icon: null,
  depth: 0,
  connectionCount: 3,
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
const core: FakeCore = {
  platform: 'linux',
  folders: [folder],
  connections: [server('1', 'alpha'), server('2', 'beta'), server('3', 'gamma')],
};
const row = (page: Page, name: string) => page.getByRole('row', { name: new RegExp(`^${name} `) });
const screen = (page: Page) => page.locator('app-terminal-pane:visible .xterm-rows');
const typed = async (page: Page) =>
  (await received(page, 'session_write')).map((call) => call['data']).join('');

async function connect(page: Page, name: string): Promise<void> {
  await row(page, name).dblclick();
  await expect(page.getByRole('heading', { name, level: 1 })).toBeVisible();
  await say(page, CONNECTED);
  await say(page, `${name}$ `);
  await expect(screen(page).last()).toContainText(`${name}$`);
}

test('se connecter : clé d’hôte, mot de passe, puis terminal', async ({ page }) => {
  await open(page, core, 'connexions');
  await row(page, 'alpha').dblclick();
  await say(page, {
    kind: 'question',
    id: 1,
    question: {
      kind: 'host_key',
      server: 'alpha',
      address: 'alpha.example',
      algorithm: 'ED25519',
      fingerprint: 'SHA256:empreinte',
    },
  });
  await expect(page.getByText('SHA256:empreinte')).toBeVisible();
  // Entrée ne vaut pas accord.
  await expect(page.getByRole('button', { name: 'Annuler' })).toBeFocused();
  await page.getByRole('button', { name: 'Faire confiance et continuer' }).click();
  await say(page, {
    kind: 'question',
    id: 2,
    question: {
      kind: 'password',
      account: 'admin@alpha.example',
      refused: false,
      canSave: true,
      stored: null,
    },
  });
  const field = page.getByLabel('Mot de passe');
  await expect(field).toBeFocused();
  await expect(field).toHaveAttribute('type', 'password');
  await field.fill('secret');
  await field.press('Enter');
  expect(
    (await received(page, 'session_answer')).map(({ question, answer }) => [question, answer]),
  ).toEqual([
    [1, { kind: 'trust' }],
    [2, { kind: 'text', value: 'secret', save: false }],
  ]);
  await say(page, CONNECTED);
  await say(page, 'bonjour \x1b[32mvert\x1b[0m é漢');
  await expect(screen(page)).toContainText('bonjour vert é漢');
  await expect(page.locator('.xterm-helper-textarea')).toBeFocused();
  await page.keyboard.type('ls -l');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Control+c');
  await expect.poll(() => typed(page)).toBe('ls -l\r\x03');
  // L'affichage rend compte de ce qu'il a montré.
  await expect.poll(async () => (await received(page, 'session_acknowledge')).length).toBe(1);
  await expect.poll(async () => (await received(page, 'session_resize')).length).toBeGreaterThan(0);
});

test('une clé d’hôte changée bloque, et ne se remplace qu’après confirmation', async ({ page }) => {
  await open(page, { ...core, answer: 'Remplacer la clé' }, 'connexions');
  await row(page, 'alpha').dblclick();
  await say(page, {
    kind: 'ended',
    outcome: 'failed',
    exitStatus: null,
    error: { code: 'ssh_host_key', message: 'La clé a changé.', action: null, detail: null },
    hostKey: {
      server: 'alpha',
      address: 'alpha.example',
      known: [{ algorithm: 'RSA', fingerprint: 'SHA256:ancienne', acceptedAt: null }],
      algorithm: 'ED25519',
      fingerprint: 'SHA256:nouvelle',
      revoked: false,
    },
  });
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('SHA256:ancienne');
  await expect(alert).toContainText('SHA256:nouvelle');
  expect(await received(page, 'host_key_replace')).toHaveLength(0);
  await alert.getByRole('button', { name: 'Remplacer la clé…' }).click();
  await expect.poll(() => received(page, 'session_open')).toHaveLength(2);
  expect(await received(page, 'host_key_replace')).toMatchObject([
    { fingerprint: 'SHA256:nouvelle' },
  ]);
});

test('diviser, redimensionner, changer de panneau et d’onglet au clavier', async ({ page }) => {
  await open(page, { ...core, answer: 'Fermer' }, 'connexions');
  await connect(page, 'alpha');
  await page.keyboard.press('Control+Shift+D');
  await expect(page.locator('app-terminal-pane')).toHaveCount(2);
  const [first, second] = await received(page, 'session_open');
  expect(second).toMatchObject({ connectionId: '1', share: first['id'] });
  // Le premier terminal n'a pas été recréé.
  await expect(screen(page).first()).toContainText('alpha$');
  await say(page, CONNECTED);
  await expect(page.locator('.xterm-helper-textarea').nth(1)).toBeFocused();
  await page.keyboard.type('b');
  await page.keyboard.press('Control+Shift+ArrowLeft');
  await expect(page.locator('.xterm-helper-textarea').first()).toBeFocused();
  await page.keyboard.type('a');
  await expect
    .poll(async () => (await received(page, 'session_write')).map((c) => [c['id'], c['data']]))
    .toEqual([
      [second['id'], 'b'],
      [first['id'], 'a'],
    ]);
  const divider = page.getByRole('separator', { name: 'Taille des panneaux' });
  const box = (await divider.boundingBox())!;
  await page.mouse.move(box.x + 4, box.y + 200);
  await page.mouse.down();
  await page.mouse.move(box.x + 154, box.y + 200, { steps: 3 });
  await page.mouse.up();
  expect(Number(await divider.getAttribute('aria-valuenow'))).toBeGreaterThan(55);

  await page.getByRole('link', { name: 'Toutes les connexions' }).click();
  await connect(page, 'beta');
  await expect(page.getByRole('tab')).toHaveCount(2);
  await page.keyboard.press('Control+Tab');
  await expect(page.getByRole('heading', { name: 'alpha', level: 1 })).toBeVisible();
  await expect(screen(page).first()).toContainText('alpha$');
  await page.keyboard.press('Control+Shift+W');
  await expect(page.locator('app-terminal-pane:visible')).toHaveCount(1);
  expect(await received(page, 'session_close')).toHaveLength(1);
});

test('refuser de fermer une session connectée la garde ouverte', async ({ page }) => {
  await open(page, core, 'connexions');
  await connect(page, 'alpha');
  await page.keyboard.press('Control+Shift+W');
  await expect.poll(() => received(page, 'plugin:dialog|message')).toHaveLength(1);
  await expect(page.getByRole('tab')).toHaveCount(1);
  expect(await received(page, 'session_close')).toHaveLength(0);
});

test('une coupure se reconnecte seule, une fermeture normale non', async ({ page }) => {
  await open(page, core, 'connexions');
  await connect(page, 'alpha');
  const cut: SessionEvent = {
    kind: 'ended',
    outcome: 'interrupted',
    exitStatus: null,
    error: { code: 'ssh_interrupted', message: 'Coupée.', action: null, detail: null },
    hostKey: null,
  };
  await say(page, cut);
  await expect(page.getByText(/Nouvelle tentative dans \d s/)).toBeVisible();
  await expect.poll(() => received(page, 'session_open')).toHaveLength(2);
  await say(page, CONNECTED);
  // Le contenu d'avant la coupure est toujours là.
  await expect(screen(page)).toContainText('alpha$');
  await say(page, { kind: 'ended', outcome: 'closed', exitStatus: 3, error: null, hostKey: null });
  await expect(page.getByText('Le serveur a rendu le code 3.')).toBeVisible();
  await page.waitForTimeout(2500);
  expect(await received(page, 'session_open')).toHaveLength(2);
  await page.getByRole('button', { name: 'Reconnecter' }).click();
  expect(await received(page, 'session_open')).toHaveLength(3);
});

test('un dossier entier s’ouvre côte à côte, après la liste', async ({ page }) => {
  await open(page, core, 'connexions');
  const list = page.getByRole('grid', { name: 'Connexions' }).getByRole('rowgroup');
  await row(page, 'alpha').click();
  await page.keyboard.press('Control+a');
  await list.press('Enter');
  const sheet = page.getByRole('dialog', { name: 'Se connecter' });
  await expect(sheet.getByRole('checkbox')).toHaveCount(3);
  expect(await received(page, 'session_open')).toHaveLength(0);
  await sheet.getByText('Côte à côte').click();
  await sheet.getByRole('button', { name: 'Se connecter aux 3 serveurs' }).click();
  await expect(page.locator('app-terminal-pane:visible')).toHaveCount(3);
  await expect(page.getByText('0 session connectée sur 3')).toBeVisible();
});

test('l’envoi groupé montre la commande et les serveurs avant d’envoyer', async ({ page }) => {
  await open(page, core, 'connexions');
  await connect(page, 'alpha');
  await page.getByRole('link', { name: 'Toutes les connexions' }).click();
  await connect(page, 'beta');
  await page.keyboard.press('Control+Shift+G');
  const sheet = page.getByRole('dialog');
  await sheet.getByLabel('Commande').fill('uptime');
  await sheet.getByRole('checkbox', { name: 'alpha' }).check();
  await sheet.getByRole('button', { name: 'Vérifier…' }).click();
  await expect(sheet.getByRole('heading')).toHaveText('Envoyer cette commande à 2 serveurs ?');
  await expect(sheet).toContainText('PRODUCTION');
  expect(await received(page, 'sessions_broadcast')).toHaveLength(0);
  await sheet.getByRole('button', { name: 'Envoyer aux 2 serveurs' }).click();
  await expect(page.getByText('Commande envoyée à 2 serveurs.')).toBeVisible();
  const ids = (await received(page, 'session_open')).map((call) => call['id']);
  expect(await received(page, 'sessions_broadcast')).toEqual([{ ids, command: 'uptime' }]);
});

test('un collage de plusieurs lignes demande confirmation', async ({ page }) => {
  await open(page, core, 'connexions');
  await connect(page, 'alpha');
  const paste = (text: string) =>
    page.evaluate((text) => {
      const clipboardData = new DataTransfer();
      clipboardData.setData('text/plain', text);
      document.activeElement!.dispatchEvent(
        new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }),
      );
    }, text);
  await paste('rm -rf /tmp/x\nreboot\n');
  await expect.poll(() => received(page, 'plugin:dialog|message')).toHaveLength(1);
  expect(await typed(page)).toBe('');
  await paste('un\x1b[201~mot');
  await expect.poll(() => typed(page)).toBe('un[201~mot');
  // Le serveur annonce qu'il reconnaît les collages.
  await say(page, '\x1b[?2004h');
  await paste('a\nb');
  await expect.poll(() => typed(page)).toBe('un[201~mot\x1b[200~a\rb\x1b[201~');
});

test('rechercher dans le terminal et l’exporter', async ({ page }) => {
  await open(page, core, 'connexions');
  await connect(page, 'alpha');
  await say(page, 'erreur un\r\nok\r\nerreur deux\r\n');
  await page.keyboard.press('Control+Shift+F');
  const field = page.getByRole('textbox', { name: 'Rechercher dans le terminal' });
  await expect(field).toBeFocused();
  await field.fill('erreur');
  await expect(page.getByRole('search')).toContainText('sur 2');
  await field.press('Escape');
  await expect(page.locator('.xterm-helper-textarea')).toBeFocused();
  await page.keyboard.press('Control+Shift+K');
  await page.getByRole('combobox', { name: 'Rechercher' }).fill('exporter la sortie');
  await page.keyboard.press('Enter');
  await expect.poll(() => received(page, 'terminal_export')).toHaveLength(1);
  const [{ text }] = await received(page, 'terminal_export');
  expect(text).toBe('alpha$ erreur un\nok\nerreur deux\n');
});

test('un espace de travail revient sans se connecter avant l’accord', async ({ page }) => {
  await open(
    page,
    {
      ...core,
      workspaces: [
        {
          id: 'w',
          name: 'Cluster',
          tabs: [
            {
              name: 'Paire',
              color: null,
              layout: {
                kind: 'split',
                direction: 'row',
                ratio: 0.5,
                first: { kind: 'pane', connectionId: '1' },
                second: { kind: 'pane', connectionId: '2' },
              },
            },
          ],
        },
      ],
    },
    'connexions',
  );
  await page.keyboard.press('Control+Shift+K');
  await page.getByRole('combobox', { name: 'Rechercher' }).fill('espaces');
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Ouvrir Cluster' }).click();
  await expect(page.getByRole('heading', { name: 'Paire' })).toBeVisible();
  await expect(page.getByText('Cette session n’est pas connectée.')).toHaveCount(2);
  expect(await received(page, 'session_open')).toHaveLength(0);
  await page.getByRole('button', { name: 'Se connecter' }).first().click();
  expect(await received(page, 'session_open')).toMatchObject([{ connectionId: '1' }]);
});

test('l’éditeur teste l’identification sans ouvrir de terminal', async ({ page }) => {
  await open(page, core, 'connexions');
  await row(page, 'alpha').click();
  await page.keyboard.press('F4');
  await page.getByRole('button', { name: 'Tester l’identification' }).click();
  const [{ id }] = await received(page, 'session_test');
  const emit = (message: SessionEvent) =>
    page.evaluate(
      ([id, message]) =>
        (window as unknown as { emit: (id: unknown, message: unknown) => void }).emit(id, message),
      [id, message] as const,
    );
  await emit({
    kind: 'question',
    id: 1,
    question: {
      kind: 'password',
      account: 'admin@alpha',
      refused: false,
      canSave: true,
      stored: null,
    },
  });
  await page.getByRole('textbox', { name: 'Mot de passe' }).fill('x');
  await page.getByRole('button', { name: 'Continuer' }).click();
  await emit(CONNECTED);
  await emit({ kind: 'ended', outcome: 'closed', exitStatus: null, error: null, hostKey: null });
  await expect(page.getByText('Identification réussie en tant que « admin »')).toBeVisible();
  await expect(page.getByRole('tab')).toHaveCount(0);
});

for (const platform of ['macos', 'windows'] as const) {
  test(`${platform} : les onglets restent accessibles depuis les autres écrans`, async ({
    page,
  }) => {
    await open(page, { ...core, platform, answer: 'Fermer' }, 'connexions');
    await connect(page, 'alpha');
    await page.getByRole('link', { name: 'Tableau de bord' }).click();
    await expect(page.getByRole('heading', { name: 'Tableau de bord' })).toBeVisible();
    await page.getByRole('tab', { name: 'alpha' }).click();
    await expect(screen(page)).toContainText('alpha$');
    await page.getByRole('tab', { name: 'alpha' }).dblclick();
    await page.getByLabel('Nom de l’onglet').fill('Principal');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('heading', { name: 'Principal' })).toBeVisible();
    await page.getByRole('button', { name: 'Fermer l’onglet Principal' }).click({ force: true });
    await expect(page.getByRole('heading', { name: 'Toutes les connexions' })).toBeVisible();
    await expect(page.getByRole('tab')).toHaveCount(0);
  });
}

test('le prototype commun est gelé, et le terminal se charge quand même', async ({ page }) => {
  await open(page, core, 'connexions');
  const polluted = await page.evaluate(() => {
    const target = Object.prototype as unknown as Record<string, unknown>;
    for (const name of ['injecte', 'toString']) {
      try {
        target[name] = 1;
      } catch {
        // Attendu en mode strict.
      }
    }
    return ['injecte' in {}, typeof {}.toString];
  });
  expect(polluted).toEqual([false, 'function']);
  await connect(page, 'alpha');
});

test('avant la connexion, l’attente est visible et le terminal ne prend pas le clavier', async ({
  page,
}) => {
  await open(page, core, 'connexions');
  await row(page, 'alpha').dblclick();
  await say(page, { kind: 'step', server: 'alpha', step: 'authenticating' });
  const pane = page.locator('app-terminal-pane');
  await expect(pane.locator('[data-keep-focus]')).toContainText('Identification…');
  await expect(page.locator('.xterm-helper-textarea')).not.toBeFocused();
  await say(page, {
    kind: 'question',
    id: 1,
    question: {
      kind: 'password',
      account: 'admin@alpha.example',
      refused: false,
      canSave: true,
      stored: null,
    },
  });
  const field = page.getByLabel('Mot de passe');
  await expect(field).toBeFocused();
  // Un clic à côté, par exemple au retour d'une autre application.
  const box = (await pane.boundingBox())!;
  await page.mouse.click(box.x + 40, box.y + box.height - 40);
  await expect(field).toBeFocused();
  await field.fill('secret');
  await field.press('Enter');
  await expect(pane.locator('[data-keep-focus]')).toContainText('Identification…');
  await pane.getByRole('button', { name: 'Annuler' }).click();
  await expect(page.getByRole('tab')).toHaveCount(0);
  expect(await received(page, 'session_close')).toHaveLength(1);
});

test('avec l’affichage accéléré, la question reste au-dessus du terminal et répond à la souris', async ({
  page,
}) => {
  await open(page, { ...core, terminalRenderer: 'webgl' }, 'connexions');
  await row(page, 'alpha').dblclick();
  // Le calque des liens n'existe qu'avec WebGL : sans lui, ce test ne prouverait rien.
  await expect(page.locator('.xterm-link-layer')).toBeAttached();
  await say(page, {
    kind: 'question',
    id: 1,
    question: {
      kind: 'password',
      account: 'admin@alpha.example',
      refused: false,
      canSave: true,
      stored: null,
    },
  });
  const field = page.getByLabel('Mot de passe');
  await field.click();
  await expect(field).toBeFocused();
  await field.fill('secret');
  await page.getByRole('button', { name: 'Continuer' }).click();
  expect(await received(page, 'session_answer')).toHaveLength(1);
  // Le bandeau de fin est lui aussi posé sur le terminal.
  await say(page, { kind: 'ended', outcome: 'closed', exitStatus: 0, error: null, hostKey: null });
  await page.getByRole('button', { name: 'Reconnecter' }).click();
  await expect.poll(async () => (await received(page, 'session_open')).length).toBe(2);
});

test('le terminal reste sombre et colore la commande en cours', async ({ page }) => {
  await open(page, { ...core, theme: 'light' }, 'connexions');
  await row(page, 'alpha').dblclick();
  await say(page, CONNECTED);
  const screen = page.locator('app-terminal-screen');
  await expect(screen).toHaveCSS('background-color', 'rgb(22, 24, 29)');
  await expect(page.locator('html')).not.toHaveAttribute('data-theme', 'dark');

  // Chaque case est dessinée à part : la couleur se lit lettre par lettre.
  const color = (text: string) =>
    screen.locator('.xterm-rows').evaluate((rows, text) => {
      for (const line of rows.children) {
        const at = line.textContent.indexOf(text);
        if (at < 0) continue;
        const colors = [...line.children].flatMap((cell) =>
          Array<string>(cell.textContent.length).fill(getComputedStyle(cell).color),
        );
        return [...new Set(colors.slice(at, at + text.length))].join(' ');
      }
      return 'absent';
    }, text);
  const green = 'rgb(138, 234, 166)';
  await say(page, 'web$ \x1b]133;B\x07ls -la "a b"');
  await expect.poll(() => color('ls')).toBe(green);
  await expect.poll(() => color('-la')).toBe('rgb(95, 208, 224)');
  await expect.poll(() => color('"a b"')).toBe('rgb(245, 192, 74)');
  // La sortie du serveur n'est pas une commande.
  await screen.click();
  await page.keyboard.press('Enter');
  await say(page, '\r\ntotal 0\r\nweb$ \x1b]133;B\x07');
  await say(page, 'pwd');
  await expect.poll(() => color('pwd')).toBe(green);
  await expect.poll(() => color('ls')).toBe(green);
  expect(await color('total 0')).toBe('rgb(227, 229, 234)');
});
