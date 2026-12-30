const WELCOME = new TextEncoder().encode('RFB 003.008\n');
/** Une seule sécurité proposée : aucune. */
const NO_SECURITY = Uint8Array.of(1, 1);
const ACCEPTED = new Uint8Array(4);

/**
 * Liaison présentée à noVNC à la place d'un WebSocket. Le cœur s'est déjà identifié auprès du serveur :
 * le début de l'échange est donc joué ici, sans mot de passe, et seule la suite atteint le serveur.
 */
export class ScreenChannel {
  binaryType = 'arraybuffer';
  protocol = '';
  readyState = 'open';
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: ArrayBuffer }) => void) | null = null;
  onclose: ((event: { code: number; reason: string }) => void) | null = null;
  onerror: ((event: unknown) => void) | null = null;

  /** Octets de noVNC encore destinés au début joué ici : sa version, puis son choix. */
  private step: 'version' | 'security' | 'open' = 'version';
  private early: Uint8Array[] = [];

  constructor(private readonly forward: (bytes: Uint8Array) => void) {}

  /** À appeler une fois noVNC prêt à écouter. La liaison lui est donnée déjà ouverte. */
  start(): void {
    this.give(WELCOME);
  }

  /** Octets venus du serveur. */
  receive(bytes: Uint8Array): void {
    if (this.step === 'open') this.give(bytes);
    else this.early.push(bytes);
  }

  send(bytes: Uint8Array): void {
    if (this.readyState !== 'open') return;
    if (this.step === 'open') {
      this.forward(bytes);
      return;
    }
    // noVNC ne vide son tampon d'envoi qu'après cet appel : une réponse immédiate ferait perdre la suite.
    queueMicrotask(() => this.reply());
  }

  close(): void {
    if (this.readyState === 'closed') return;
    this.readyState = 'closed';
    queueMicrotask(() => this.onclose?.({ code: 1000, reason: '' }));
  }

  private reply(): void {
    if (this.step === 'version') {
      this.step = 'security';
      this.give(NO_SECURITY);
      return;
    }
    this.step = 'open';
    this.give(ACCEPTED);
    const { early } = this;
    this.early = [];
    early.forEach((part) => this.give(part));
  }

  private give(bytes: Uint8Array): void {
    // noVNC lit tout le tampon : une vue partielle donnerait des octets en trop. Une image arrive dans
    // le sien, qu'il est inutile de copier.
    const whole = bytes.byteLength === bytes.buffer.byteLength;
    this.onmessage?.({ data: (whole ? bytes : bytes.slice()).buffer as ArrayBuffer });
  }
}
