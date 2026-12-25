import { Injectable, inject, signal } from '@angular/core';
import { Notices } from '../../core/errors/notices';
import type { Pane } from '../../core/sessions/sessions';
import { Native } from '../../core/window/native';

/** Ce que l'affichage sait faire, le temps d'une connexion. */
export interface RemoteScreen {
  paste(text: string): void;
  ctrlAltDel(): void;
  focus(): void;
}

/** Réglages d'un écran distant, partagés par le panneau et ses boutons. */
export class ScreenView {
  /** Toute l'image dans le panneau, sinon à sa taille réelle. */
  readonly fit = signal(true);
  /** Ni clavier ni souris n'atteignent le serveur. */
  readonly watching = signal(false);
  /** Dernier texte copié sur le serveur. Il ne rejoint le presse-papiers qu'à la demande. */
  readonly copied = signal('');
  readonly remote = signal<RemoteScreen | null>(null);
}

@Injectable({ providedIn: 'root' })
export class ScreenViews {
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly views = new WeakMap<Pane, ScreenView>();

  view(pane: Pane): ScreenView {
    let view = this.views.get(pane);
    if (!view) this.views.set(pane, (view = new ScreenView()));
    return view;
  }

  /** Le presse-papiers local n'est lu que par ce geste. */
  async give(view: ScreenView): Promise<void> {
    try {
      const text = await this.native.paste();
      if (text) view.remote()?.paste(text);
      view.remote()?.focus();
    } catch (cause) {
      this.notices.report(cause);
    }
  }

  async take(view: ScreenView): Promise<void> {
    try {
      await this.native.copy(view.copied());
      this.notices.inform('Texte du serveur copié.');
      view.remote()?.focus();
    } catch (cause) {
      this.notices.report(cause);
    }
  }
}
