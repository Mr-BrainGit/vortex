import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { Notices } from '../errors/notices';
import { Sessions } from '../sessions/sessions';
import { DesktopWindow } from './desktop-window';

/** Plein écran : un bureau distant seul sur tout l'écran, ou la fenêtre entière pour le reste. */
@Injectable({ providedIn: 'root' })
export class FullScreen {
  private readonly sessions = inject(Sessions);
  private readonly window = inject(DesktopWindow);
  private readonly notices = inject(Notices);

  private readonly chosen = signal<string | null>(null);
  /** État de la fenêtre, quelle que soit la façon dont il a été demandé. */
  private readonly native = signal(false);
  /** La fenêtre n'était pas en plein écran avant le bureau : elle doit retrouver sa taille. */
  private borrowed = false;

  /** Panneau affiché seul. */
  readonly pane = computed(() => {
    const current = this.sessions.current();
    return current && current.id === this.chosen() ? current.id : null;
  });
  readonly on = computed(() => this.pane() !== null || this.native());

  constructor() {
    // Session fermée ou autre onglet choisi : la fenêtre redevient normale.
    effect(() => {
      if (this.chosen() !== null && this.pane() === null) untracked(() => this.leave());
    });
    this.window
      .watchLayout(({ fullscreen }) => {
        // Le bouton vert de macOS quitte aussi ce mode.
        if (this.native() && !fullscreen) {
          this.borrowed = false;
          this.chosen.set(null);
        }
        this.native.set(fullscreen);
      })
      .catch(this.report);
  }

  toggle(): void {
    const current = this.sessions.current();
    if (this.chosen() !== null) this.leave();
    else if (current?.kind === 'screen') {
      this.chosen.set(current.id);
      this.borrowed = !this.native();
      if (this.borrowed) this.apply(true);
    } else this.apply(!this.native());
  }

  private leave(): void {
    this.chosen.set(null);
    if (this.borrowed) this.apply(false);
    this.borrowed = false;
  }

  private apply(on: boolean): void {
    this.window.setFullscreen(on).catch(this.report);
  }

  private readonly report = (cause: unknown) => this.notices.report(cause);
}
