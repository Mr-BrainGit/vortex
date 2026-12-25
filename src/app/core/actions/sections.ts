import type { LucideIcon } from '@lucide/angular';
import {
  LucideBriefcase,
  LucideClock,
  LucideFile,
  LucideHistory,
  LucideKeyRound,
  LucideLayoutDashboard,
  LucideLock,
  LucideServer,
  LucideSlidersHorizontal,
  LucideStar,
} from '@lucide/angular';

export interface Section {
  /** Identifiant partagé avec la barre de menus native. */
  readonly id: string;
  readonly label: string;
  readonly path: string;
  readonly icon: LucideIcon;
}

export const LIBRARY_SECTIONS: readonly Section[] = [
  { id: 'dashboard', label: 'Tableau de bord', path: '/', icon: LucideLayoutDashboard },
  { id: 'connections', label: 'Toutes les connexions', path: '/connexions', icon: LucideServer },
  { id: 'favorites', label: 'Favoris', path: '/favoris', icon: LucideStar },
  { id: 'recent', label: 'Serveurs récents', path: '/recents', icon: LucideClock },
];

export const TOOL_SECTIONS: readonly Section[] = [
  { id: 'files', label: 'Fichiers', path: '/fichiers', icon: LucideFile },
  { id: 'ssh-keys', label: 'Clés SSH', path: '/cles-ssh', icon: LucideKeyRound },
  { id: 'secrets', label: 'Secrets', path: '/secrets', icon: LucideLock },
  { id: 'toolbox', label: 'Boîte à outils', path: '/outils', icon: LucideBriefcase },
  { id: 'history', label: 'Historique', path: '/historique', icon: LucideHistory },
];

export const SETTINGS_SECTION: Section = {
  id: 'settings',
  label: 'Réglages',
  path: '/reglages',
  icon: LucideSlidersHorizontal,
};

export const ALL_SECTIONS: readonly Section[] = [
  ...LIBRARY_SECTIONS,
  ...TOOL_SECTIONS,
  SETTINGS_SECTION,
];
