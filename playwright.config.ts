import { defineConfig } from '@playwright/test';

/** Interface seule, dans un navigateur. Le cœur Rust est remplacé par e2e/fake-core.ts, réservé aux tests. */
export default defineConfig({
  testDir: 'e2e',
  fullyParallel: true,
  // Sur GitHub, chaque échec est annoté avec le nom du test et sa cause.
  reporter: process.env['CI'] ? [['list'], ['github']] : 'list',
  use: {
    baseURL: 'http://localhost:14200',
    viewport: { width: 1280, height: 820 },
    locale: 'fr-FR',
  },
  // WebGL sans carte graphique, comme l'affichage accéléré du terminal dans l'application.
  projects: [
    {
      name: 'chromium',
      use: { browserName: 'chromium', launchOptions: { args: ['--enable-unsafe-swiftshader'] } },
    },
  ],
  webServer: { command: 'npm start', url: 'http://localhost:14200', reuseExistingServer: false },
});
