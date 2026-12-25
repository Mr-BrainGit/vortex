import type { Connection } from '../ipc/bindings/Connection';
import type { PasswordPrompt } from '../ipc/bindings/PasswordPrompt';
import type { SecretEntry } from '../ipc/bindings/SecretEntry';
import { suggestedSecret } from './password-suggestion';

const secret = (id: string, username: string | null): SecretEntry => ({
  id,
  name: id,
  category: 'ssh_password',
  username,
  publicKey: null,
  createdAt: '',
  updatedAt: '',
  versions: [],
});
const SECRETS = new Map(
  [secret('login', 'deploy'), secret('admin', 'bob')].map((item) => [item.id, item]),
);
const sudo = (user: string | null): PasswordPrompt => ({
  id: 1,
  text: '[sudo]',
  sudo: true,
  user,
});
const other = (text: string): PasswordPrompt => ({ id: 1, text, sudo: false, user: null });

const suggest = (prompt: PasswordPrompt, change: Partial<Connection> = {}) =>
  suggestedSecret(
    prompt,
    { authMethod: 'password', loginSecretId: 'login', sudoSecretId: null, ...change } as Connection,
    'deploy',
    SECRETS,
  )?.id ?? null;

describe('suggestedSecret', () => {
  it('propose à sudo le mot de passe de la connexion', () => {
    expect(suggest(sudo('deploy'))).toBe('login');
    expect(suggest(sudo(null))).toBe('login');
  });

  it('préfère le secret choisi pour sudo', () => {
    expect(suggest(sudo('deploy'), { sudoSecretId: 'admin' })).toBe('admin');
    expect(suggest(other('Password:'), { sudoSecretId: 'admin' })).toBe('admin');
  });

  it('ne propose rien pour un autre compte ou une autre machine', () => {
    expect(suggest(sudo('alice'))).toBeNull();
    expect(suggest(sudo('alice'), { sudoSecretId: 'admin' })).toBeNull();
    expect(suggest(sudo('bob'), { sudoSecretId: 'admin' })).toBe('admin');
    expect(suggest(other("root@db's password:"), { sudoSecretId: 'admin' })).toBeNull();
    expect(suggest(other('Password:'))).toBeNull();
  });

  it('ne propose jamais une clé ni un secret disparu', () => {
    expect(suggest(sudo('deploy'), { authMethod: 'key' })).toBeNull();
    expect(suggest(sudo('deploy'), { loginSecretId: 'supprimé' })).toBeNull();
  });
});
