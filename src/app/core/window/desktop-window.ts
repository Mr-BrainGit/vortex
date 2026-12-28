import { Injectable } from '@angular/core';
import { getCurrentWindow, type Theme } from '@tauri-apps/api/window';

/** Fenêtre native. */
@Injectable({ providedIn: 'root' })
export class DesktopWindow {
  private readonly window = getCurrentWindow();

  async reveal(): Promise<void> {
    await this.window.show();
    await this.window.setFocus();
  }

  /** `null` suit le système. Les matériaux translucides suivent aussi ce choix. */
  setTheme(theme: Theme | null): Promise<void> {
    return this.window.setTheme(theme);
  }

  minimize(): Promise<void> {
    return this.window.minimize();
  }

  toggleMaximize(): Promise<void> {
    return this.window.toggleMaximize();
  }

  setFullscreen(on: boolean): Promise<void> {
    return this.window.setFullscreen(on);
  }

  close(): Promise<void> {
    return this.window.close();
  }

  async watchLayout(
    handler: (state: { maximized: boolean; fullscreen: boolean }) => void,
  ): Promise<void> {
    const read = async () =>
      handler({
        maximized: await this.window.isMaximized(),
        fullscreen: await this.window.isFullscreen(),
      });
    await this.window.onResized(() => void read());
    await read();
  }
}
