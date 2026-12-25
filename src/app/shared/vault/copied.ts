import { DestroyRef, inject, signal } from '@angular/core';
import { Notices } from '../../core/errors/notices';

/** Compte à rebours affiché après la copie d'un secret. À créer dans un contexte d'injection. */
export class Copied {
  private readonly notices = inject(Notices);
  readonly seconds = signal(0);
  private timer: ReturnType<typeof setInterval> | undefined;

  constructor() {
    inject(DestroyRef).onDestroy(() => clearInterval(this.timer));
  }

  async run(copy: Promise<number>): Promise<void> {
    try {
      const end = Date.now() + (await copy) * 1000;
      const tick = () => {
        const left = Math.max(0, Math.ceil((end - Date.now()) / 1000));
        this.seconds.set(left);
        if (!left) clearInterval(this.timer);
      };
      clearInterval(this.timer);
      tick();
      this.timer = setInterval(tick, 1000);
    } catch (cause) {
      this.notices.report(cause);
    }
  }
}
