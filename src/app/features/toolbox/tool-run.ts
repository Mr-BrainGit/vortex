import { DestroyRef, inject, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { CoreApi } from '../../core/ipc/core-api';
import { ToolMemory } from './tool-memory';

/** Un outil en marche dans le cœur Rust. Quitter l'écran l'arrête. À créer dans un contexte d'injection. */
export class ToolRun<T> {
  private readonly api = inject(CoreApi);
  readonly busy = signal(false);
  readonly failure = signal<AppFailure | null>(null);
  readonly result;
  private id = '';

  constructor(key: string) {
    this.result = inject(ToolMemory).signal<T | null>(`${key}.result`, null);
    inject(DestroyRef).onDestroy(() => this.stop());
  }

  async start(work: (run: string) => Promise<T | null>): Promise<void> {
    if (this.busy()) return;
    const id = crypto.randomUUID();
    this.id = id;
    this.busy.set(true);
    this.failure.set(null);
    this.result.set(null);
    try {
      const result = await work(id);
      if (this.id === id) this.result.set(result);
    } catch (cause) {
      if (this.id === id) this.failure.set(AppFailure.from(cause));
    } finally {
      if (this.id === id) this.busy.set(false);
    }
  }

  stop(): void {
    if (!this.busy()) return;
    this.api.stopTool(this.id).catch(() => undefined);
    this.id = '';
    this.busy.set(false);
  }
}
