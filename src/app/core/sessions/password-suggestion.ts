import type { Connection } from '../ipc/bindings/Connection';
import type { PasswordPrompt } from '../ipc/bindings/PasswordPrompt';
import type { SecretEntry } from '../ipc/bindings/SecretEntry';

const PLAIN = /^(password|mot de passe)\s*[:：]$/i;

/**
 * Secret à proposer pour cette question, ou `null` si rien ne s'impose. Au moindre doute sur le
 * compte ou sur la machine visée, l'utilisateur choisit lui-même.
 */
export function suggestedSecret(
  prompt: PasswordPrompt,
  connection: Connection,
  username: string,
  secrets: ReadonlyMap<string, SecretEntry>,
): SecretEntry | null {
  // « root@autre-serveur's password: » concerne une autre machine.
  if (!prompt.sudo && !PLAIN.test(prompt.text)) return null;
  const same = prompt.user === null || prompt.user === username;
  const chosen = secrets.get(connection.sudoSecretId ?? '');
  if (chosen && (same || chosen.username === prompt.user)) return chosen;
  if (!prompt.sudo || !same || connection.authMethod !== 'password') return null;
  return secrets.get(connection.loginSecretId ?? '') ?? null;
}
