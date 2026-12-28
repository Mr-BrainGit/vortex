import { TestBed } from '@angular/core/testing';
import { Notices } from '../errors/notices';
import type { AppBootstrap } from '../ipc/bindings/AppBootstrap';
import { CoreApi } from '../ipc/core-api';
import { AppStore } from './app.store';

const BOOTSTRAP: AppBootstrap = {
  version: '0.1.0',
  platform: 'macos',
  accent: null,
  dataDir: '/data',
  logDir: '/logs',
  settings: {
    theme: 'system',
    sidebarCollapsed: false,
    sidebarWidth: 248,
    logLevel: 'info',
    logRetentionDays: 14,
    terminalFont: '',
    terminalFontSize: 13,
    terminalScrollback: 1000,
    terminalTheme: 'vortex',
    terminalRenderer: 'auto',
    terminalColors: true,
    autoReconnect: true,
    telnetEnabled: false,
    vaultLockMinutes: 10,
    clipboardSeconds: 30,
    shareClipboard: true,
  },
};

describe('AppStore', () => {
  const api = { bootstrap: vi.fn(), updateSettings: vi.fn() };

  beforeEach(() => {
    vi.resetAllMocks();
    TestBed.configureTestingModule({ providers: [{ provide: CoreApi, useValue: api }] });
  });

  it('charge la plateforme et les préférences', async () => {
    api.bootstrap.mockResolvedValue(BOOTSTRAP);
    const store = TestBed.inject(AppStore);
    await store.load();
    expect(store.isMac()).toBe(true);
    expect(store.settings()).toEqual(BOOTSTRAP.settings);
  });

  it('garde l’erreur de démarrage, puis se rétablit', async () => {
    api.bootstrap.mockRejectedValueOnce({
      code: 'storage_unavailable',
      message: 'Base inaccessible',
      action: null,
      detail: null,
    });
    const store = TestBed.inject(AppStore);
    await store.load();
    expect(store.failure()?.code).toBe('storage_unavailable');
    expect(store.settings()).toBeNull();

    api.bootstrap.mockResolvedValue(BOOTSTRAP);
    await store.load();
    expect(store.failure()).toBeNull();
  });

  it('annule seulement la préférence dont l’enregistrement échoue', async () => {
    api.bootstrap.mockResolvedValue(BOOTSTRAP);
    const store = TestBed.inject(AppStore);
    await store.load();

    let fail!: (cause: unknown) => void;
    api.updateSettings.mockReturnValueOnce(new Promise((_, reject) => (fail = reject)));
    api.updateSettings.mockResolvedValueOnce(BOOTSTRAP.settings);
    const theme = store.updateSettings({ theme: 'dark' });
    await store.updateSettings({ sidebarCollapsed: true });
    expect(store.settings()?.theme).toBe('dark');
    fail('disque plein');
    await theme;

    expect(store.settings()).toEqual({ ...BOOTSTRAP.settings, sidebarCollapsed: true });
    expect(TestBed.inject(Notices).current()?.detail).toBe('disque plein');
  });
});
