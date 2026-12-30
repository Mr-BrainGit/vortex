import type { LucideIcon } from '@lucide/angular';
import {
  LucideCloud,
  LucideContainer,
  LucideDatabase,
  LucideFolder,
  LucideGlobe,
  LucideLaptop,
  LucideNetwork,
  LucideServer,
  LucideShield,
} from '@lucide/angular';
import { COLOR_NAMES } from '../core/actions/color-menu';
import type { AuthMethod } from '../core/ipc/bindings/AuthMethod';
import type { Color } from '../core/ipc/bindings/Color';
import type { Environment } from '../core/ipc/bindings/Environment';
import type { FolderNode } from '../core/ipc/bindings/FolderNode';
import type { Icon } from '../core/ipc/bindings/Icon';
import type { SessionState } from '../core/ipc/bindings/SessionState';

/** État d'une session passée ou en cours, pour le tableau de bord et l'historique. */
export const SESSION_STATES: Readonly<Record<SessionState, { label: string; dot: string }>> = {
  active: { label: 'Connectée', dot: 'bg-ok' },
  closed: { label: 'Fermée', dot: 'bg-muted' },
  failed: { label: 'Échec', dot: 'bg-danger' },
  interrupted: { label: 'Interrompue', dot: 'bg-warn' },
};

export const AUTH_METHODS: readonly Choice<AuthMethod>[] = [
  { value: 'password', label: 'Mot de passe' },
  { value: 'key', label: 'Clé SSH' },
  { value: 'agent', label: 'Agent SSH' },
];

export interface Choice<T> {
  readonly value: T;
  readonly label: string;
}

/** La couleur signale où l'on est. Elle accompagne toujours un nom, jamais seule. */
const ENVIRONMENT_TEXT: Readonly<Record<Environment, string>> = {
  production: 'text-danger',
  preproduction: 'text-warn',
  development: 'text-dev',
  personal: 'text-personal',
};

const COLOR_TEXT: Readonly<Record<Color, string>> = {
  red: 'text-danger',
  orange: 'text-orange',
  amber: 'text-warn',
  green: 'text-ok',
  teal: 'text-dev',
  blue: 'text-blue',
  violet: 'text-personal',
  pink: 'text-pink',
  grey: 'text-muted',
};

const ICONS: Readonly<Record<Icon, LucideIcon>> = {
  server: LucideServer,
  database: LucideDatabase,
  container: LucideContainer,
  cloud: LucideCloud,
  network: LucideNetwork,
  globe: LucideGlobe,
  shield: LucideShield,
  laptop: LucideLaptop,
};

export const ENVIRONMENTS: readonly Choice<Environment>[] = [
  { value: 'production', label: 'Production' },
  { value: 'preproduction', label: 'Préproduction' },
  { value: 'development', label: 'Développement' },
  { value: 'personal', label: 'Personnel' },
];

export const COLORS: readonly Choice<Color>[] = Object.entries(COLOR_NAMES).map(
  ([value, label]) => ({ value: value as Color, label }),
);

export const colorClass = (color: Color) => COLOR_TEXT[color];

export const ICON_CHOICES: readonly Choice<Icon>[] = [
  { value: 'server', label: 'Serveur' },
  { value: 'database', label: 'Base de données' },
  { value: 'container', label: 'Conteneur' },
  { value: 'cloud', label: 'Cloud' },
  { value: 'network', label: 'Réseau' },
  { value: 'globe', label: 'Web' },
  { value: 'shield', label: 'Sécurité' },
  { value: 'laptop', label: 'Poste de travail' },
];

export const environmentClass = (environment: Environment | null) =>
  environment ? ENVIRONMENT_TEXT[environment] : 'text-muted';

export const folderIcon = (folder: FolderNode) => (folder.icon ? ICONS[folder.icon] : LucideFolder);

export const folderClass = (folder: FolderNode) =>
  folder.tint ? COLOR_TEXT[folder.tint] : environmentClass(folder.environment);

/** Sans choix propre, une connexion prend la couleur de son dossier. */
export const serverClass = (color: Color | null, folder: FolderNode | null) =>
  color ? COLOR_TEXT[color] : folder ? folderClass(folder) : 'text-muted';

export const serverIcon = (icon: Icon | null) => ICONS[icon ?? 'server'];
