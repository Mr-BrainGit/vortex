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
  /** Dernier texte copié sur le serveur. En VNC, il ne rejoint le presse-papiers qu'à la demande. */
  readonly copied = signal('');
  /** Le bureau n'a pas la taille du panneau : le serveur a gardé celle de l'ouverture. */
  readonly misfit = signal(false);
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

  /** Envoie ce qui est copié ici, même un mot de passe : c'est un geste voulu. */
  async give(view: ScreenView): Promise<void> {
    try {
      const text = await this.native.paste();
      if (text) view.remote()?.paste(text);
      view.remote()?.focus();
    } catch (cause) {
      this.notices.report(cause);
    }
  }

  /** Certains serveurs, dont des bastions, ne choisissent la taille du bureau qu'à l'ouverture. */
  async refit(pane: Pane): Promise<void> {
    try {
      const agreed = await this.native.confirm(
        'Se reconnecter pour ajuster la taille ?',
        'Ce serveur garde la taille choisie à l’ouverture. Vortex va couper la connexion, puis la rouvrir à la taille actuelle. Un bastion peut vous demander de vous identifier de nouveau.',
        'Se reconnecter',
      );
      if (!agreed) return;
      pane.session.close();
      await pane.session.connect();
    } catch (cause) {
      this.notices.report(cause);
    }
  }

  /** Texte copié sur un bureau RDP qui a le clavier. */
  async receive(text: string): Promise<void> {
    try {
      await this.native.copy(text);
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
