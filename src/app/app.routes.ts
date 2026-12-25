import { inject } from '@angular/core';
import { Router, Routes } from '@angular/router';
import { Sessions } from './core/sessions/sessions';

const toolbox = (path: string) => ({
  path,
  loadComponent: () => import('./features/toolbox/toolbox.page').then((m) => m.ToolboxPage),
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
  {
    path: 'cles-ssh',
    loadComponent: () => import('./features/ssh-keys/ssh-keys.page').then((m) => m.SshKeysPage),
  },
  {
    path: 'secrets',
    loadComponent: () => import('./features/secrets/secrets.page').then((m) => m.SecretsPage),
  },
  toolbox('outils'),
  toolbox('outils/:tool'),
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
