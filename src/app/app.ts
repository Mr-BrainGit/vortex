import { Component, afterNextRender, inject } from '@angular/core';
import { Actions } from './core/actions/actions';
import { Appearance } from './core/appearance/appearance';
import { Notices } from './core/errors/notices';
import { CoreApi } from './core/ipc/core-api';
import { AppStore } from './core/state/app.store';
import { DesktopWindow } from './core/window/desktop-window';
import { VaultStore } from './core/state/vault.store';
import { LibraryStore } from './core/state/library.store';
import { Failure } from './shared/ui/failure';
import { Notice } from './shell/notice';
import { Shell } from './shell/shell';

@Component({
  selector: 'app-root',
  imports: [Failure, Notice, Shell],
  host: {
    '(document:keydown)': 'vault.touch(); actions.handleKey($event)',
    '(document:pointerdown)': 'vault.touch()',
    '(document:wheel)': 'vault.touch()',
    '(document:contextmenu)': 'blockBrowserMenu($event)',
  },
  template: `
    @if (store.settings()) {
      <app-shell />
    } @else if (store.failure(); as failure) {
      <main data-tauri-drag-region class="flex h-full flex-col justify-center bg-surface">
        <app-failure [failure]="failure" (retry)="start()" />
      </main>
    }
    <app-notice />
  `,
})
export class App {
  protected readonly store = inject(AppStore);
  protected readonly actions = inject(Actions);
  private readonly api = inject(CoreApi);
  private readonly library = inject(LibraryStore);
  protected readonly vault = inject(VaultStore);
  private readonly notices = inject(Notices);
  private readonly window = inject(DesktopWindow);

  constructor() {
    inject(Appearance);
    void this.loadLibrary();
    this.api.onMenuAction((id) => this.actions.run(id)).catch(this.report);
    this.api.onAccentChanged((accent) => this.store.setAccent(accent)).catch(this.report);
    this.api.onVaultChanged(() => void this.vault.load()).catch(this.report);
    // La fenêtre n'apparaît qu'une fois l'interface prête, sans éclair blanc.
    afterNextRender(() => this.window.reveal().catch(this.report));
  }

  protected async start(): Promise<void> {
    await this.store.load();
    await this.loadLibrary();
  }

  private async loadLibrary(): Promise<void> {
    if (this.store.settings()) await Promise.all([this.library.load(), this.vault.load()]);
  }

  /** Le menu du navigateur trahirait une page web. Il reste dans les champs de saisie. */
  protected blockBrowserMenu(event: Event): void {
    const target = event.target;
    if (!(target instanceof Element && target.closest('input, textarea, .selectable'))) {
      event.preventDefault();
    }
  }

  private readonly report = (cause: unknown) => this.notices.report(cause);
}
