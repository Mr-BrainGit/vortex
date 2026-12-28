import type RFB from '@novnc/novnc';
import { Notices } from '../../core/errors/notices';
import type { ClipboardOffer } from '../../core/ipc/bindings/ClipboardOffer';
import type { CoreApi } from '../../core/ipc/core-api';
import type { Session } from '../../core/sessions/session';

/** Raccourcis de Mac que Windows attend avec Ctrl. */
const MAC_SHORTCUTS = 'acvxz';
const ALT_LEFT = 0xffe9;
const CONTROL_LEFT = 0xffe3;
/** Un serveur demande le texte dès qu'on le colle. */
const TAKE_DELAY = 3000;

/** Copier et coller avec un bureau RDP, sans autre geste, tant qu'il a le clavier. */
export class ClipboardShare {
  private active = false;
  private offer: ClipboardOffer = 'nothing';
  private doubted = false;
  private takeTimer: ReturnType<typeof setTimeout> | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** Les demandes se suivent une par une : la dernière décide. */
  private queue: Promise<void> = Promise.resolve();
  private readonly stop = new AbortController();

  constructor(
    private readonly target: HTMLElement,
    private readonly rfb: RFB,
    private readonly session: Session,
    private readonly api: CoreApi,
    private readonly notices: Notices,
    private readonly isMac: boolean,
  ) {
    const { signal } = this.stop;
    const check = () => this.check();
    for (const event of ['focusin', 'focusout']) target.addEventListener(event, check, { signal });
    for (const event of ['focus', 'blur']) window.addEventListener(event, check, { signal });
    target.addEventListener('keydown', (event) => this.key(event), { capture: true, signal });
    this.check();
  }

  /** Le clavier a pu arriver ou partir. Chaque arrivée relit le presse-papiers. */
  check(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      const active = this.holdsKeyboard();
      if (active || this.active) this.tell(active);
    });
  }

  /** L'utilisateur a envoyé son texte lui-même. */
  sent(): void {
    this.offer = 'text';
  }

  close(): void {
    clearTimeout(this.takeTimer);
    clearTimeout(this.timer);
    this.stop.abort();
  }

  private holdsKeyboard(): boolean {
    return (
      document.hasFocus() && !this.rfb.viewOnly && this.target.contains(document.activeElement)
    );
  }

  private tell(active: boolean): void {
    this.active = active;
    const { handle } = this.session;
    this.queue = this.queue.then(async () => {
      try {
        const offer = await this.api.shareClipboard(handle, active);
        if (active) this.offer = offer;
      } catch {
        // La session vient de se fermer : son panneau le dit déjà.
      }
    });
  }

  private key(event: KeyboardEvent): void {
    const { ctrlKey, metaKey, altKey, shiftKey } = event;
    const key = event.key.toLowerCase();
    if (altKey || shiftKey || this.rfb.viewOnly || ctrlKey === metaKey) return;
    if (key === 'v' && !event.repeat) this.explain();
    if (!this.isMac || !metaKey || !MAC_SHORTCUTS.includes(key)) return;
    event.preventDefault();
    event.stopPropagation();
    // noVNC a déjà envoyé ⌘ : Windows la prendrait pour sa propre touche.
    this.rfb.sendKey(CONTROL_LEFT, 'ControlLeft', true);
    this.rfb.sendKey(ALT_LEFT, 'MetaLeft', false);
    this.rfb.sendKey(ALT_LEFT, 'MetaRight', false);
    this.rfb.sendKey(key.charCodeAt(0), event.code, true);
    this.rfb.sendKey(key.charCodeAt(0), event.code, false);
    this.rfb.sendKey(CONTROL_LEFT, 'ControlLeft', false);
  }

  /** Coller sans effet doit se comprendre. */
  private explain(): void {
    if (this.offer === 'withheld') {
      this.notices.inform(
        'Vortex n’envoie pas un mot de passe copié sans votre accord.',
        'Pour le coller là-bas, cliquez d’abord sur « Envoyer le presse-papiers ».',
      );
    } else if (this.offer === 'text' && this.session.clipboard() === 'refused') {
      this.notices.inform(
        'Ce serveur refuse le texte copié sur votre ordinateur.',
        'Un bastion, comme WALLIX, peut l’interdire. Demandez ce droit à son administrateur.',
      );
    } else if (this.offer === 'text' && this.session.clipboard() === null) {
      this.notices.inform(
        'Ce serveur n’a pas ouvert le partage du presse-papiers.',
        'Il ne s’ouvre parfois qu’après l’identification. Sinon, le serveur ou un bastion l’interdit.',
      );
    } else if (this.offer === 'text' && !this.session.clipboardTaken && !this.doubted) {
      clearTimeout(this.takeTimer);
      this.takeTimer = setTimeout(() => this.doubt(), TAKE_DELAY);
    }
  }

  /** Un bastion peut bloquer ce sens sans rien dire. Une fois suffit : le collage visait peut-être ailleurs. */
  private doubt(): void {
    if (this.session.clipboardTaken || this.session.clipboard() !== 'ready') return;
    this.doubted = true;
    this.notices.inform(
      'Le serveur n’a pas demandé le texte copié sur votre ordinateur.',
      'Si rien ne se colle dans un champ de texte, un bastion, comme WALLIX, l’interdit sans doute.',
    );
  }
}
