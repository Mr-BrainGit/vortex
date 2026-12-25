import type { LucideIcon } from '@lucide/angular';
import {
  LucideContainer,
  LucideDatabase,
  LucideKeyRound,
  LucideLock,
  LucideMonitor,
  LucideTicket,
} from '@lucide/angular';
import type { SecretCategory } from '../../core/ipc/bindings/SecretCategory';
import type { Choice } from '../look';

export const CATEGORIES: readonly Choice<SecretCategory>[] = [
  { value: 'ssh_password', label: 'Mot de passe SSH' },
  { value: 'account', label: 'Identifiant Linux' },
  { value: 'ssh_key', label: 'Clé SSH' },
  { value: 'passphrase', label: 'Phrase secrète' },
  { value: 'token', label: 'Token API' },
  { value: 'database', label: 'Base de données' },
  { value: 'docker', label: 'Docker' },
  { value: 'rdp', label: 'Identifiant RDP' },
  { value: 'other', label: 'Autre' },
];

const ICONS: Partial<Record<SecretCategory, LucideIcon>> = {
  ssh_key: LucideKeyRound,
  passphrase: LucideKeyRound,
  token: LucideTicket,
  database: LucideDatabase,
  docker: LucideContainer,
  rdp: LucideMonitor,
};

export const categoryLabel = (category: SecretCategory) =>
  CATEGORIES.find(({ value }) => value === category)?.label ?? '';

export const categoryIcon = (category: SecretCategory) => ICONS[category] ?? LucideLock;
