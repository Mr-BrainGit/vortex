import { computed, signal } from '@angular/core';
import { AppFailure } from '../errors/app-failure';
import type { Answer } from '../ipc/bindings/Answer';
import type { ClipboardState } from '../ipc/bindings/ClipboardState';
import type { Connected } from '../ipc/bindings/Connected';
import type { PasswordPrompt } from '../ipc/bindings/PasswordPrompt';
import type { Question } from '../ipc/bindings/Question';
import type { SessionEvent } from '../ipc/bindings/SessionEvent';
import type { TerminalSize } from '../ipc/bindings/TerminalSize';
import type { CoreApi, SessionMessage } from '../ipc/core-api';

export type Ended = Extract<SessionEvent, { kind: 'ended' }>;
export type Remembered = Extract<SessionEvent, { kind: 'remembered' }>;
type StepEvent = Extract<SessionEvent, { kind: 'step' }>;

/** Ce que le contenu d'un panneau sait faire. Présent tant que le panneau est affiché. */
export interface TerminalView {
  write(bytes: Uint8Array | string, done?: () => void): void;
  focus(): void;
  find(): void;
  clear(): void;
  text(): string;
}

export interface SessionOptions {
  readonly api: CoreApi;
  /** Lance la connexion dans le cœur Rust, sous l'identifiant donné. */
  readonly start: (
    id: string,
    size: TerminalSize,
    receive: (message: SessionMessage) => void,
  ) => Promise<void>;
  readonly autoReconnect?: () => boolean;
  /** Appelé quand la session s'ouvre ou se termine. */
  readonly changed?: () => void;
  /** Appelé après l'enregistrement d'une réponse dans le coffre. */
  readonly remembered?: (result: Remembered) => void;
}

/** Attente avant chaque nouvelle tentative, en secondes. */
const RETRY_DELAYS = [2, 5, 10, 20, 30, 30, 60, 60, 60, 60];
/** Une session plus courte ne remet pas ces délais à zéro : le serveur est sans doute instable. */
const STABLE_AFTER = 30_000;
const MAX_WRITE = 256 * 1024;
/** Une coupure peut laisser le terminal en plein écran, sans curseur ou en mode souris. */
const LEAVE_MODES =
  '\x1b[?1049l\x1b[?1l\x1b>\x1b[?25h\x1b[?2004l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[0m\r\n';

/** Une session, de la première tentative à sa fermeture. Elle survit aux reconnexions. */
export class Session {
  /** `idle` : prête, mais rien n'est encore envoyé au serveur. */
  readonly status = signal<'idle' | 'connecting' | 'connected' | 'ended'>('idle');
  readonly step = signal<StepEvent | null>(null);
  readonly question = signal<{ id: number; question: Question } | null>(null);
  readonly info = signal<Connected | null>(null);
  readonly connectedAt = signal(0);
  readonly end = signal<Ended | null>(null);
  readonly retry = signal<{ attempt: number; seconds: number } | null>(null);
  /** Un programme distant attend un mot de passe, comme `sudo`. */
  readonly passwordPrompt = signal<PasswordPrompt | null>(null);
  /** Dernier texte copié sur un écran distant, quand le cœur le reçoit lui-même. */
  readonly copied = signal<{ text: string; shared: boolean } | null>(null);
  /** Ce que le serveur permet du presse-papiers. Vide tant qu'il n'a rien dit. */
  readonly clipboard = signal<ClipboardState | null>(null);
  /** Le serveur a déjà demandé un texte copié ici. */
  clipboardTaken = false;
  /** Envoie le secret proposé. Présent tant que la proposition est affichée. */
  sendPassword: (() => void) | null = null;
  readonly needsAttention = computed(
    () => this.question() !== null || (this.status() === 'ended' && !this.retry()),
  );

  /** Identifiant de la connexion en cours. Il change à chaque tentative. */
  handle = '';
  private view: TerminalView | null = null;
  private waiting: Uint8Array[] = [];
  private size: TerminalSize = { columns: 80, rows: 24 };
  private attempts = 0;
  private timer: ReturnType<typeof setInterval> | undefined;
  private typed = '';
  private sending = false;
  private commands: Uint8Array[] = [];
  private commanding = false;

  constructor(private readonly options: SessionOptions) {}

  async connect(): Promise<void> {
    this.stopRetrying();
    const again = this.handle !== '';
    const handle = crypto.randomUUID();
    this.handle = handle;
    this.typed = '';
    this.waiting = [];
    this.commands = [];
    this.step.set(null);
    this.question.set(null);
    this.passwordPrompt.set(null);
    this.copied.set(null);
    this.clipboard.set(null);
    this.clipboardTaken = false;
    this.end.set(null);
    this.status.set('connecting');
    if (again) this.view?.write(LEAVE_MODES);
    const { size } = this;
    try {
      await this.options.start(handle, size, (message) => {
        // Une tentative abandonnée peut encore parler.
        if (this.handle === handle) this.receive(message);
      });
      if (this.size !== size) await this.options.api.resizeSession(handle, this.size);
    } catch (cause) {
      if (this.handle !== handle) return;
      const { code, message, action, detail } = AppFailure.from(cause);
      this.finish({
        kind: 'ended',
        outcome: 'failed',
        exitStatus: null,
        error: { code, message, action, detail },
        hostKey: null,
      });
    }
  }

  answer(answer: Answer): void {
    const question = this.question();
    if (!question) return;
    this.question.set(null);
    this.quietly(this.options.api.answerSession(this.handle, question.id, answer));
  }

  /** Les envois se suivent un par un : l'ordre des frappes est garanti. */
  write(text: string): void {
    if (this.status() !== 'connected') return;
    // Une saisie commencée à la main remplace la proposition. Le terminal répond aussi de lui-même,
    // par des séquences d'échappement.
    if (!text.startsWith('\x1b')) this.passwordPrompt.set(null);
    this.typed += text;
    if (!this.sending) void this.flush();
  }

  /** Commande d'un écran distant. Celles qui attendent partent ensemble, dans l'ordre. */
  send(bytes: Uint8Array): void {
    if (this.status() !== 'connected') return;
    this.commands.push(bytes.slice());
    if (!this.commanding) void this.command();
  }

  resize(size: TerminalSize): void {
    this.size = size;
    if (this.status() === 'connecting' || this.status() === 'connected') {
      this.quietly(this.options.api.resizeSession(this.handle, size));
    }
  }

  /** Signal Break, compris par les équipements réseau pendant leur démarrage. */
  interrupt(): void {
    if (this.status() === 'connected') this.quietly(this.options.api.breakSession(this.handle));
  }

  attach(view: TerminalView): void {
    this.view = view;
    const { waiting } = this;
    this.waiting = [];
    waiting.forEach((bytes) => this.show(bytes));
  }

  detach(): void {
    this.view = null;
  }

  focus(): void {
    this.view?.focus();
  }

  find(): void {
    this.view?.find();
  }

  clear(): void {
    this.view?.clear();
  }

  text(): string {
    return this.view?.text() ?? '';
  }

  stopRetrying(): void {
    clearInterval(this.timer);
    this.retry.set(null);
  }

  /** Coupe la connexion, ou abandonne la tentative en cours. */
  close(): void {
    this.stopRetrying();
    const { handle } = this;
    this.handle = '';
    this.question.set(null);
    this.passwordPrompt.set(null);
    this.status.set('idle');
    if (handle) this.quietly(this.options.api.closeSession(handle));
  }

  async replaceHostKey(fingerprint: string): Promise<void> {
    await this.options.api.replaceHostKey(this.handle, fingerprint);
    await this.connect();
  }

  private receive(message: SessionMessage): void {
    if (message instanceof ArrayBuffer) {
      this.show(new Uint8Array(message));
      return;
    }
    switch (message.kind) {
      case 'step':
        this.step.set(message);
        break;
      case 'question':
        this.question.set({ id: message.id, question: message.question });
        break;
      case 'connected':
        this.info.set(message.info);
        this.connectedAt.set(Date.now());
        this.status.set('connected');
        this.options.changed?.();
        break;
      case 'password_prompt':
        this.passwordPrompt.set(message.prompt);
        break;
      case 'copied':
        this.copied.set(message);
        break;
      case 'clipboard':
        if (message.state === 'taken') this.clipboardTaken = true;
        else this.clipboard.set(message.state);
        break;
      case 'remembered':
        this.options.remembered?.(message);
        break;
      case 'ended':
        this.finish(message);
    }
  }

  private show(bytes: Uint8Array): void {
    if (!this.view) {
      this.waiting.push(bytes);
      return;
    }
    const { handle } = this;
    this.view.write(bytes, () => {
      if (handle) this.quietly(this.options.api.acknowledge(handle, bytes.length));
    });
  }

  private finish(end: Ended): void {
    const wasConnected = this.status() === 'connected';
    if (wasConnected && Date.now() - this.connectedAt() > STABLE_AFTER) this.attempts = 0;
    this.question.set(null);
    this.passwordPrompt.set(null);
    this.end.set(end);
    this.status.set('ended');
    this.options.changed?.();
    const retryable =
      end.outcome === 'interrupted' ||
      (this.attempts > 0 && end.outcome === 'failed' && end.error?.code === 'ssh_unreachable');
    if (retryable && this.options.autoReconnect?.()) this.scheduleRetry();
    else this.attempts = 0;
  }

  private scheduleRetry(): void {
    const seconds = RETRY_DELAYS[this.attempts];
    if (seconds === undefined) {
      this.attempts = 0;
      return;
    }
    const attempt = ++this.attempts;
    this.retry.set({ attempt, seconds });
    this.timer = setInterval(() => {
      const left = (this.retry()?.seconds ?? 1) - 1;
      if (left > 0) this.retry.set({ attempt, seconds: left });
      else void this.connect();
    }, 1000);
  }

  private async command(): Promise<void> {
    this.commanding = true;
    while (this.commands.length) {
      const parts: Uint8Array[] = [];
      for (let size = 0; this.commands.length && size < MAX_WRITE;) {
        const [part] = this.commands;
        const rest = part.subarray(MAX_WRITE - size);
        if (rest.length) this.commands[0] = rest;
        else this.commands.shift();
        parts.push(part.subarray(0, MAX_WRITE - size));
        size += part.length;
      }
      const all = new Uint8Array(parts.reduce((size, part) => size + part.length, 0));
      parts.reduce((at, part) => (all.set(part, at), at + part.length), 0);
      await this.options.api.sendScreen(this.handle, all).catch(() => (this.commands = []));
    }
    this.commanding = false;
  }

  private async flush(): Promise<void> {
    this.sending = true;
    const { handle } = this;
    while (this.typed && this.handle === handle) {
      let length = Math.min(this.typed.length, MAX_WRITE);
      // Ne pas couper un caractère codé sur deux unités.
      if (/[\uD800-\uDBFF]/.test(this.typed[length - 1]) && length > 1) length--;
      const part = this.typed.slice(0, length);
      this.typed = this.typed.slice(length);
      // La fin de la session arrive par ses événements : une frappe perdue à ce moment n'en dit pas plus.
      await this.options.api.writeSession(handle, part).catch(() => (this.typed = ''));
    }
    this.sending = false;
    if (this.typed) void this.flush();
  }

  /** Commande sans conséquence si la session vient de se fermer. */
  private quietly(call: Promise<void>): void {
    call.catch(() => undefined);
  }
}
