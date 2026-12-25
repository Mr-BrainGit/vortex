import { Component, inject } from '@angular/core';
import type { LogLevel } from '../../core/ipc/bindings/LogLevel';
import type { TerminalRenderer } from '../../core/ipc/bindings/TerminalRenderer';
import type { TerminalTheme } from '../../core/ipc/bindings/TerminalTheme';
import type { ThemePreference } from '../../core/ipc/bindings/ThemePreference';
import { AppStore } from '../../core/state/app.store';
import type { Choice } from '../../shared/look';
import { Segmented } from '../../shared/ui/segmented';
import { Select } from '../../shared/ui/select';
import { Page } from '../../shared/ui/page';

type NumberKey = 'terminalFontSize' | 'terminalScrollback';

@Component({
  selector: 'app-settings-page',
  imports: [Page, Segmented, Select],
  templateUrl: './settings.page.html',
})
export class SettingsPage {
  protected readonly store = inject(AppStore);

  protected readonly themes: readonly { value: ThemePreference; label: string }[] = [
    { value: 'system', label: 'Système' },
    { value: 'light', label: 'Clair' },
    { value: 'dark', label: 'Sombre' },
  ];

  protected readonly levels: readonly { value: LogLevel; label: string }[] = [
    { value: 'off', label: 'Désactivé' },
    { value: 'error', label: 'Erreurs seulement' },
    { value: 'info', label: 'Normal' },
    { value: 'debug', label: 'Détaillé' },
  ];

  protected readonly numbers: readonly {
    key: NumberKey;
    label: string;
    min: number;
    max: number;
  }[] = [
    { key: 'terminalFontSize', label: 'Taille du texte', min: 9, max: 28 },
    { key: 'terminalScrollback', label: 'Lignes gardées en mémoire', min: 100, max: 100_000 },
  ];
  protected readonly palettes: readonly Choice<TerminalTheme>[] = [
    { value: 'vortex', label: 'Vortex' },
    { value: 'solarized_dark', label: 'Solarized' },
    { value: 'nord', label: 'Nord' },
    { value: 'dracula', label: 'Dracula' },
  ];
  protected readonly renderers: readonly Choice<TerminalRenderer>[] = [
    { value: 'auto', label: 'Automatique' },
    { value: 'webgl', label: 'Accéléré' },
    { value: 'dom', label: 'Compatible' },
  ];

  protected readonly lockDelays: readonly Choice<number>[] = [
    { value: 1, label: '1 minute' },
    { value: 5, label: '5 minutes' },
    { value: 10, label: '10 minutes' },
    { value: 30, label: '30 minutes' },
    { value: 60, label: '1 heure' },
    { value: 240, label: '4 heures' },
  ];
  protected readonly clipboardDelays: readonly Choice<number>[] = [
    { value: 10, label: '10 secondes' },
    { value: 30, label: '30 secondes' },
    { value: 60, label: '1 minute' },
    { value: 120, label: '2 minutes' },
  ];

  protected setNumber(key: NumberKey, input: HTMLInputElement): void {
    if (input.validity.valid && input.value) {
      void this.store.updateSettings({ [key]: input.valueAsNumber });
    } else {
      input.value = String(this.store.settings()?.[key] ?? '');
    }
  }

  protected setTheme(theme: ThemePreference): void {
    void this.store.updateSettings({ theme });
  }

  protected setLevel(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    const level = this.levels.find((item) => item.value === value);
    if (level) void this.store.updateSettings({ logLevel: level.value });
  }

  protected setRetention(event: Event): void {
    const input = event.target as HTMLInputElement;
    if (input.validity.valid && input.value) {
      void this.store.updateSettings({ logRetentionDays: input.valueAsNumber });
    } else {
      input.value = String(this.store.settings()?.logRetentionDays ?? '');
    }
  }
}
