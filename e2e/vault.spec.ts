import { expect, test, type Page } from '@playwright/test';
import type { Connection } from '../src/app/core/ipc/bindings/Connection';
import type { PasswordPrompt } from '../src/app/core/ipc/bindings/PasswordPrompt';
import type { Question } from '../src/app/core/ipc/bindings/Question';
import type { SecretEntry } from '../src/app/core/ipc/bindings/SecretEntry';
import { CONNECTED, open, received, say, type FakeCore } from './fake-core';

const DATE = '2026-12-20T10:00:00.000Z';
const secret = (id: string, name: string, change: Partial<SecretEntry> = {}): SecretEntry => ({
  id,
  name,
  category: 'ssh_password',
  username: 'admin',
  publicKey: null,
  createdAt: DATE,
  updatedAt: DATE,
  versions: [
    { id: `${id}-2`, createdAt: DATE },
    { id: `${id}-1`, createdAt: '2026-12-01T10:00:00.000Z' },
  ],
  ...change,
});
const server: Connection = {
  id: '1',
  name: 'alpha',
  folderId: null,
  favorite: false,
  lastSession: null,
  protocol: 'ssh',
  host: 'alpha.example',
  port: 22,
  username: 'admin',
  authMethod: 'password',
  jumpConnectionId: null,
  loginSecretId: 'login',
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
};
const core: FakeCore = {
  platform: 'macos',
  connections: [server],
  vault: { exists: true, unlocked: true },
  secrets: [
    secret('login', 'admin@alpha'),
    secret('key', 'deploy', { category: 'ssh_key', publicKey: 'ssh-ed25519 AAAA deploy' }),
    secret('root', 'compte root', { category: 'account', username: 'root' }),
  ],
};
const PASSWORD: Question = {
  kind: 'password',
  account: 'admin@alpha.example',
  refused: false,
  canSave: true,
  stored: null,
};
const SUDO: PasswordPrompt = {
  id: 7,
  text: '[sudo] password for admin:',
  sudo: true,
  user: 'admin',
};
const offer = (page: Page) => page.getByRole('region', { name: 'Mot de passe du coffre' });
const ask = (page: Page, prompt: PasswordPrompt | null) =>
  say(page, { kind: 'password_prompt', prompt });

async function dial(page: Page): Promise<void> {
  await page.getByRole('row', { name: /^alpha / }).dblclick();
  await expect(page.getByRole('heading', { name: 'alpha', level: 1 })).toBeVisible();
}

async function connect(page: Page): Promise<void> {
  await dial(page);
  await say(page, CONNECTED);
  await say(page, 'alpha$ ');
  await expect(page.locator('.xterm-helper-textarea')).toBeFocused();
}

test('le premier secret passe par la création du coffre', async ({ page }) => {
  await open(page, { platform: 'macos' }, 'secrets');
  const gate = page.getByRole('group', { name: 'Créer votre coffre' });
  const create = gate.getByRole('button', { name: 'Créer le coffre' });
  await expect(gate.getByLabel('Mot de passe maître')).toBeFocused();
  await gate.getByLabel('Mot de passe maître').fill('trop court');
  await expect(create).toBeDisabled();
  await gate.getByLabel('Mot de passe maître').fill('une phrase assez longue');
  await gate.getByLabel('Confirmation').fill('une autre');
  await expect(create).toBeDisabled();
  await gate.getByLabel('Confirmation').fill('une phrase assez longue');
  await page.screenshot({ path: 'test-results/vues/creation.png' });
  await gate.getByLabel('Confirmation').press('Enter');
  await expect(page.getByText('Aucun secret', { exact: true })).toBeVisible();

  await page.getByRole('button', { name: 'Nouveau secret' }).first().click();
  const sheet = page.getByRole('dialog');
  await sheet.getByLabel('Nom').fill('Base client');
  await sheet.getByLabel('Catégorie').selectOption({ label: 'Base de données' });
  await sheet.getByRole('button', { name: 'Générer…' }).click();
  await expect(sheet.getByRole('textbox', { name: 'Mot de passe' })).toHaveValue(
    'x7!generated-secret',
  );
  await page.screenshot({ path: 'test-results/vues/nouveau.png' });
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(page.getByRole('row', { name: /Base client Base de données Aucune/ })).toBeVisible();
});

for (const platform of ['macos', 'windows'] as const) {
  test(`${platform} : un secret reste masqué, se copie et montre ses connexions`, async ({
    page,
  }) => {
    await open(page, { ...core, platform }, 'secrets');
    await expect(page.getByRole('row', { name: /admin@alpha .* 1 connexion/ })).toBeVisible();
    const detail = page.getByRole('complementary', { name: 'Détail du secret' });
    await expect(detail).not.toContainText('s3cret');
    expect(await received(page, 'secret_reveal')).toHaveLength(0);
    await detail.getByRole('button', { name: 'Copier le secret' }).click();
    await expect(detail.getByRole('status')).toContainText(/Copié, effacé dans (30|29) s/);
    expect(await received(page, 'secret_copy')).toMatchObject([{ id: 'login', field: 'value' }]);
    await page.screenshot({ path: `test-results/vues/secrets-${platform}.png` });
    await detail.getByRole('button', { name: 'Afficher le secret' }).click();
    await expect(detail).toContainText('s3cret');
    // Changer de ligne oublie ce qui était affiché.
    await page.getByRole('row', { name: /^deploy / }).click();
    await expect(detail).not.toContainText('s3cret');
    await page.getByRole('row', { name: /^admin@alpha / }).click();
    await expect(detail).not.toContainText('s3cret');

    await page.getByRole('button', { name: 'Verrouiller' }).click();
    await expect(detail).toHaveCount(0);
    const field = page.getByLabel('Mot de passe maître');
    await field.fill('faux');
    await field.press('Enter');
    await expect(page.getByRole('alert')).toContainText('incorrect');
    await expect(field).toHaveValue('');
    await field.fill('maître');
    await field.press('Enter');
    await expect(detail).toBeVisible();
    await page.setViewportSize({ width: 800, height: 560 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
    await page.screenshot({ path: `test-results/vues/secrets-petit-${platform}.png` });
  });
}

test('supprimer un secret utilisé demande confirmation', async ({ page }) => {
  await open(page, core, 'secrets');
  await page.getByRole('button', { name: 'Supprimer…' }).click();
  await expect.poll(() => received(page, 'plugin:dialog|message')).toHaveLength(1);
  expect(JSON.stringify(await received(page, 'plugin:dialog|message'))).toContain('alpha');
  expect(await received(page, 'secret_delete')).toHaveLength(0);
});

test('enregistrer le mot de passe à la connexion crée d’abord le coffre', async ({ page }) => {
  await open(page, { ...core, vault: {}, secrets: [] }, 'connexions');
  await dial(page);
  await say(page, { kind: 'question', id: 1, question: PASSWORD });
  await page.getByRole('textbox', { name: 'Mot de passe' }).fill('secret');
  await page.getByLabel('Enregistrer dans le coffre').check();
  await page.screenshot({ path: 'test-results/vues/question.png' });
  await page.getByRole('button', { name: 'Continuer' }).click();
  // Rien ne part tant que le coffre n'existe pas.
  expect(await received(page, 'session_answer')).toHaveLength(0);
  await page.getByLabel('Mot de passe maître').fill('une phrase assez longue');
  await page.getByLabel('Confirmation').fill('une phrase assez longue');
  await page.screenshot({ path: 'test-results/vues/question-coffre.png' });
  await page.getByRole('button', { name: 'Créer le coffre' }).click();
  await expect
    .poll(() => received(page, 'session_answer'))
    .toMatchObject([{ question: 1, answer: { kind: 'text', value: 'secret', save: true } }]);
  await say(page, { kind: 'remembered', name: 'admin@alpha', error: null });
  await expect(page.getByText('Enregistré dans le coffre : admin@alpha.')).toBeVisible();
});

test('une connexion prend son mot de passe dans le coffre', async ({ page }) => {
  await open(page, core, 'connexions');
  await dial(page);
  await say(page, { kind: 'question', id: 1, question: PASSWORD });
  await page.getByRole('button', { name: 'Prendre dans le coffre…' }).click();
  await page.getByLabel('Secret').selectOption({ label: 'compte root' });
  await page.getByLabel('L’utiliser à chaque connexion').check();
  await page.getByRole('button', { name: 'Continuer' }).click();
  await expect
    .poll(() => received(page, 'session_answer'))
    .toMatchObject([{ answer: { kind: 'stored', secretId: 'root', link: true } }]);
});

test('un coffre verrouillé s’ouvre depuis la connexion qui l’attend', async ({ page }) => {
  await open(page, { ...core, vault: { exists: true } }, 'connexions');
  await dial(page);
  await say(page, {
    kind: 'question',
    id: 1,
    question: { kind: 'unlock', account: 'admin@alpha.example', secret: 'admin@alpha' },
  });
  await page.screenshot({ path: 'test-results/vues/deverrouiller.png' });
  await page.getByLabel('Mot de passe maître').fill('maître');
  await page.keyboard.press('Enter');
  await expect
    .poll(async () => (await received(page, 'session_answer')).map(({ answer }) => answer))
    .toEqual([{ kind: 'unlocked' }]);
});

test('sudo reçoit le mot de passe du coffre sur un geste, jamais seul', async ({ page }) => {
  // Sur Mac, le raccourci passe par la barre de menus.
  await open(page, { ...core, platform: 'linux', terminalRenderer: 'webgl' }, 'connexions');
  await connect(page);
  // Une annonce encore affichée ne doit pas recouvrir la proposition.
  await say(page, { kind: 'remembered', name: 'admin@alpha', error: null });
  await say(page, 'sudo ls\r\n[sudo] password for admin: ');
  await ask(page, SUDO);
  await expect(offer(page)).toContainText('sudo attend le mot de passe de admin sur « alpha »');
  // Le terminal garde le clavier : on peut toujours taper soi-même.
  await expect(page.locator('.xterm-helper-textarea')).toBeFocused();
  await page.waitForTimeout(300);
  await page.screenshot({ path: 'test-results/vues/sudo.png' });
  expect(await received(page, 'session_send_secret')).toHaveLength(0);
  await offer(page).getByRole('button', { name: 'Envoyer « admin@alpha »' }).click();
  await expect
    .poll(() => received(page, 'session_send_secret'))
    .toMatchObject([{ prompt: 7, secretId: 'login', remember: false }]);
  await expect(page.locator('.xterm-helper-textarea')).toBeFocused();
  await ask(page, null);
  await expect(offer(page)).toHaveCount(0);

  // Au clavier, puis en tapant soi-même.
  await ask(page, { ...SUDO, id: 8 });
  await expect(offer(page)).toBeVisible();
  await page.keyboard.press('Control+Shift+P');
  await expect.poll(async () => (await received(page, 'session_send_secret')).length).toBe(2);
  await ask(page, { ...SUDO, id: 9 });
  await expect(offer(page)).toBeVisible();
  await page.keyboard.type('x');
  await expect(offer(page)).toHaveCount(0);
});

test('sudo : choisir un autre secret, coffre verrouillé', async ({ page }) => {
  await open(page, { ...core, vault: { exists: true } }, 'connexions');
  await connect(page);
  // Un autre compte : rien n'est présélectionné.
  await ask(page, { ...SUDO, user: 'root' });
  await expect(offer(page).getByRole('button', { name: /Envoyer «/ })).toHaveCount(0);
  await offer(page).getByRole('button', { name: 'Prendre dans le coffre…' }).click();
  await offer(page).getByLabel('Mot de passe maître').fill('maître');
  await page.keyboard.press('Enter');
  await offer(page).getByLabel('Secret').selectOption({ label: 'compte root' });
  await page.screenshot({ path: 'test-results/vues/sudo-choix.png' });
  await offer(page).getByRole('button', { name: 'Envoyer' }).click();
  await expect
    .poll(() => received(page, 'session_send_secret'))
    .toMatchObject([{ secretId: 'root', remember: true }]);
});

test('l’éditeur enregistre un nouveau mot de passe dans le coffre', async ({ page }) => {
  await open(page, core, 'connexions');
  await page.getByRole('row', { name: /^alpha / }).click();
  await page.keyboard.press('F4');
  const sheet = page.getByRole('dialog');
  await expect(sheet.getByLabel('Coffre')).toHaveValue(/.+/);
  await sheet.getByLabel('Coffre').selectOption({ label: 'Nouveau mot de passe…' });
  await sheet.getByLabel('Mot de passe', { exact: true }).fill('nouveau');
  await sheet.getByLabel('sudo').selectOption({ label: 'compte root' });
  await page.screenshot({ path: 'test-results/vues/editeur.png' });
  await sheet.getByRole('button', { name: 'Enregistrer' }).click();
  await expect(sheet).toHaveCount(0);
  expect(await received(page, 'secret_save')).toMatchObject([
    { id: null, draft: { name: 'admin@alpha', content: { value: 'nouveau' } } },
  ]);
  const [saved] = await received(page, 'connection_save');
  expect(saved['draft']).toMatchObject({ sudoSecretId: 'root' });
  expect((saved['draft'] as Connection).loginSecretId).toMatch(/^s\d+$/);
});
