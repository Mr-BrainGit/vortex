import { ErrorHandler, Injectable, inject, signal } from '@angular/core';
import { AppFailure } from './app-failure';

export interface Notice {
  readonly tone: 'error' | 'info';
  readonly message: string;
  readonly action: string | null;
  readonly detail: string | null;
}

const INFO_DURATION = 7000;

/** Messages qui n'ont pas leur place dans l'écran. Une erreur reste affichée jusqu'à sa fermeture. */
@Injectable({ providedIn: 'root' })
export class Notices {
  private readonly state = signal<Notice | null>(null);
  readonly current = this.state.asReadonly();

  report(cause: unknown): void {
    const { message, action, detail } = AppFailure.from(cause);
    this.state.set({ tone: 'error', message, action, detail });
  }

  inform(message: string, action: string | null = null): void {
    const notice: Notice = { tone: 'info', message, action, detail: null };
    this.state.set(notice);
    setTimeout(
      () => this.state.update((current) => (current === notice ? null : current)),
      INFO_DURATION,
    );
  }

  dismiss(): void {
    this.state.set(null);
  }
}

@Injectable()
export class NoticeErrorHandler implements ErrorHandler {
  private readonly notices = inject(Notices);

  handleError(error: unknown): void {
    console.error(error);
    this.notices.report(error);
  }
}
