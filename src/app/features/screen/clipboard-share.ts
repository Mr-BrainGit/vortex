import type RFB from '@novnc/novnc';
import { Notices } from '../../core/errors/notices';
import type { ClipboardOffer } from '../../core/ipc/bindings/ClipboardOffer';
import type { CoreApi } from '../../core/ipc/core-api';
import type { Session } from '../../core/sessions/session';

/** Raccourcis de Mac que Windows attend avec Ctrl. */
const MAC_SHORTCUTS = 'acvxz';
const WINDOWS_KEY = 0xffeb;
const CONTROL_LEFT = 0xffe3;
/** Un serveur demande le texte dès qu'on le colle. */
const TAKE_DELAY = 3000;

function isCommand({ code }: KeyboardEvent): boolean {
  return code === 'MetaLeft' || code === 'MetaRight';
}

function swallow(event: KeyboardEvent): void {
  event.preventDefault();
  event.stopPropagation();
}

/** Copier et coller avec un bureau RDP, sans autre geste, tant qu'il a le clavier. */
export class ClipboardShare {
  private active = false;
  private offer: ClipboardOffer = 'nothing';
  private doubted = false;
  private takeTimer: ReturnType<typeof setTimeout> | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** Les demandes se suivent une par une : la dernière décide. */
  private queue: Promise<void> = Promise.resolve();
  /** ⌘ enfoncée : gardée ici tant qu'on ne sait pas à quoi elle sert, puis envoyée ou non. */
  private command: 'waiting' | 'sent' | 'used' | null = null;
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
    window.addEventListener('blur', () => this.dropCommand(), { signal });
    for (const event of ['focus', 'blur']) window.addEventListener(event, check, { signal });
    target.addEventListener('keydown', (event) => this.key(event), { capture: true, signal });
    if (isMac) {
      target.addEventListener('keyup', (event) => this.release(event), { capture: true, signal });
    }
    this.check();
  }

  /** Le clavier a pu arriver ou partir. Chaque arrivée relit le presse-papiers. */
  check(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      const active = this.holdsKeyboard();
      if (active || this.active) void this.tell(active);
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

  private tell(active: boolean): Promise<void> {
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
    return this.queue;
  }

  private key(event: KeyboardEvent): void {
    if (this.rfb.viewOnly) return;
    if (this.isMac && isCommand(event)) {
      swallow(event);
      this.command ??= 'waiting';
      return;
    }
    const { ctrlKey, metaKey, altKey, shiftKey } = event;
    const key = event.key.toLowerCase();
    const alone = !altKey && !shiftKey && ctrlKey !== metaKey;
    if (alone && key === 'v' && !event.repeat) this.explain();
    if (!this.isMac || !metaKey) return;
    if (!alone || !MAC_SHORTCUTS.includes(key)) {
      if (this.command !== 'sent') this.rfb.sendKey(WINDOWS_KEY, 'MetaLeft', true);
      this.command = 'sent';
      return;
    }
    swallow(event);
    this.dropCommand();
    this.command = 'used';
    // Un gestionnaire de presse-papiers a pu changer le texte sans prendre le clavier.
    if (key === 'v') void this.tell(true).then(() => this.press(key, event.code));
    else this.press(key, event.code);
  }

  /** Windows attend Ctrl là où Mac utilise ⌘. */
  private press(key: string, code: string): void {
    this.rfb.sendKey(CONTROL_LEFT, 'ControlLeft', true);
    this.rfb.sendKey(key.charCodeAt(0), code, true);
    this.rfb.sendKey(key.charCodeAt(0), code, false);
    this.rfb.sendKey(CONTROL_LEFT, 'ControlLeft', false);
  }

  private release(event: KeyboardEvent): void {
    if (!isCommand(event)) return;
    swallow(event);
    // Pressée seule, ⌘ ouvre le menu Démarrer.
    if (this.command === 'waiting') {
      this.rfb.sendKey(WINDOWS_KEY, 'MetaLeft', true);
      this.command = 'sent';
    }
    this.dropCommand();
  }

  /** Quitter la fenêtre par ⌘Tab n'ouvre rien sur le serveur. */
  private dropCommand(): void {
    if (this.command === 'sent') this.rfb.sendKey(WINDOWS_KEY, 'MetaLeft', false);
    this.command = null;
  }

  /** Coller sans effet doit se comprendre. */
  private explain(): void {
    if (this.offer === 'nothing' && !this.doubted) {
      this.doubted = true;
      this.notices.inform(
        'Vortex n’a pas trouvé de texte copié sur votre ordinateur.',
        'Seul le texte se colle sur le bureau distant, pas les images ni les fichiers.',
      );
    } else if (this.offer === 'withheld') {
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
