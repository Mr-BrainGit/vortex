import { inject } from '@angular/core';
import { Router, Routes } from '@angular/router';
import { Sessions } from './core/sessions/sessions';

const upcoming = (path: string, sectionId: string, text: string) => ({
  path,
  data: { sectionId, text },
  loadComponent: () => import('./features/upcoming/upcoming.page').then((m) => m.UpcomingPage),
});

const connections = (path: string, kind: string) => ({
  path,
  data: { kind },
  loadComponent: () =>
    import('./features/connections/connections.page').then((m) => m.ConnectionsPage),
});

export const routes: Routes = [
  connections('connexions', 'all'),
  connections('dossiers/:folderId', 'folder'),
  connections('favoris', 'favorites'),
  connections('recents', 'recent'),
  {
    path: '',
    pathMatch: 'full',
    loadComponent: () => import('./features/dashboard/dashboard.page').then((m) => m.DashboardPage),
  },
  {
    path: 'reglages',
    loadComponent: () => import('./features/settings/settings.page').then((m) => m.SettingsPage),
  },
  {
    path: 'fichiers',
    loadComponent: () => import('./features/files/files.page').then((m) => m.FilesPage),
  },
  upcoming('cles-ssh', 'ssh-keys', 'Vous pourrez y générer et gérer vos clés SSH.'),
  {
    path: 'secrets',
    loadComponent: () => import('./features/secrets/secrets.page').then((m) => m.SecretsPage),
  },
  upcoming('outils', 'toolbox', 'Vous y trouverez les outils réseau, sécurité et données.'),
  {
    path: 'historique',
    loadComponent: () => import('./features/history/history.page').then((m) => m.HistoryPage),
  },
  {
    path: 'sessions',
    canActivate: [
      () => inject(Sessions).tabs().length > 0 || inject(Router).createUrlTree(['/connexions']),
    ],
    loadComponent: () => import('./features/terminal/sessions.page').then((m) => m.SessionsPage),
  },
  { path: '**', redirectTo: '' },
];
