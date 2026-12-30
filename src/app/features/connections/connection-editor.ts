import { Component, DestroyRef, computed, inject, input, output, signal } from '@angular/core';
import { LucideCircleCheck, LucideTriangleAlert } from '@lucide/angular';
import { AppFailure } from '../../core/errors/app-failure';
import type { AuthMethod } from '../../core/ipc/bindings/AuthMethod';
import type { ConnectionDraft } from '../../core/ipc/bindings/ConnectionDraft';
import type { ConnectionOptions } from '../../core/ipc/bindings/ConnectionOptions';
import type { Encoding } from '../../core/ipc/bindings/Encoding';
import type { ProbeOutcome } from '../../core/ipc/bindings/ProbeOutcome';
import type { Protocol } from '../../core/ipc/bindings/Protocol';
import { CoreApi } from '../../core/ipc/core-api';
import { LibraryActions } from '../../core/actions/library-actions';
import { AppStore } from '../../core/state/app.store';
import { VaultStore } from '../../core/state/vault.store';
import { LibraryStore } from '../../core/state/library.store';
import { DEFAULT_PORT, hasScreen, isFtp, overSsh } from '../../core/sessions/protocols';
import { Session } from '../../core/sessions/session';
import { AUTH_METHODS, ICON_CHOICES, type Choice } from '../../shared/look';
import { HostKeyChanged } from '../../shared/session/host-key-changed';
import { SessionPrompt } from '../../shared/session/session-prompt';
import { Button } from '../../shared/ui/button';
import { Segmented } from '../../shared/ui/segmented';
import { ColorPicker } from '../../shared/ui/color-picker';
import { Select } from '../../shared/ui/select';
import { Sheet } from '../../shared/ui/sheet';
import { VaultGate } from '../../shared/vault/vault-gate';
import { SerialFields } from './serial-fields';

const PROBE: Readonly<Record<ProbeOutcome, string>> = {
  reachable: 'Le serveur répond sur ce port. L’identification n’est pas testée.',
  name_not_found: 'Ce nom d’hôte est introuvable. Vérifiez son orthographe ou votre DNS.',
  refused:
    'Le serveur répond, mais refuse ce port. Vérifiez le port, et que le service est démarré.',
  timed_out: 'Aucune réponse dans le délai. Vérifiez l’adresse, le VPN ou le pare-feu.',
  unreachable: 'Le serveur est injoignable depuis ce réseau.',
};

const NEW: ConnectionDraft = {
  name: '',
  folderId: null,
  protocol: 'ssh',
  host: '',
  port: 22,
  username: null,
  authMethod: 'password',
  jumpConnectionId: null,
  loginSecretId: null,
  sudoSecretId: null,
  options: {
    keyPath: null,
    timeoutSeconds: 15,
    encoding: 'utf-8',
    startupCommand: null,
    direct: false,
    legacyAlgorithms: false,
    serial: { baudRate: 9600, dataBits: 8, parity: 'none', stopBits: 1, flowControl: 'none' },
  },
  tags: [],
  description: null,
  color: null,
  icon: null,
};

/** Ces protocoles ne connaissent ni clé ni agent. */
const passwordOnly = (protocol: Protocol) => isFtp(protocol) || hasScreen(protocol);

@Component({
  selector: 'app-connection-editor',
  imports: [
    Button,
    HostKeyChanged,
    LucideCircleCheck,
    LucideTriangleAlert,
    Segmented,
    ColorPicker,
    Select,
    SerialFields,
    SessionPrompt,
    Sheet,
    VaultGate,
  ],
  templateUrl: './connection-editor.html',
})
export class ConnectionEditor {
  private readonly api = inject(CoreApi);
  private readonly app = inject(AppStore);
  private readonly library = inject(LibraryStore);
  private readonly actions = inject(LibraryActions);
  protected readonly vault = inject(VaultStore);

  readonly id = input<string | null>(null);
  readonly folderId = input<string | null>(null);
  readonly closed = output();

  protected readonly protocols: readonly Choice<Protocol>[] = [
    { value: 'ssh', label: 'SSH' },
    { value: 'sftp', label: 'SFTP' },
    { value: 'ftps', label: 'FTPS' },
    { value: 'ftp', label: 'FTP' },
    { value: 'vnc', label: 'VNC' },
    { value: 'rdp', label: 'RDP' },
    { value: 'telnet', label: 'Telnet' },
    { value: 'serial', label: 'Port série' },
  ];
  protected readonly methods: readonly Choice<AuthMethod>[] = [
    ...AUTH_METHODS,
    { value: 'ask', label: 'Choisir à la connexion' },
  ];
  protected readonly encodings: readonly Choice<Encoding>[] = [
    { value: 'utf-8', label: 'UTF-8' },
    { value: 'iso-8859-1', label: 'ISO 8859-1' },
    { value: 'iso-8859-15', label: 'ISO 8859-15' },
    { value: 'windows-1252', label: 'Windows-1252' },
  ];
  protected readonly icons = ICON_CHOICES;

  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly probing = signal(false);
  protected readonly probed = signal<{ ok: boolean; text: string } | null>(null);
  protected readonly edited = signal<ConnectionDraft | null>(null);

  private readonly original = computed<ConnectionDraft>(() => {
    const found = this.library.connections().find((item) => item.id === this.id());
    if (!found) return { ...NEW, folderId: this.folderId() };
    const { id, favorite, lastSession, ...draft } = found;
    void [id, favorite, lastSession];
    return draft;
  });
  protected readonly draft = computed(() => this.edited() ?? this.original());
  protected readonly ssh = computed(() => overSsh(this.draft().protocol));
  protected readonly ftp = computed(() => isFtp(this.draft().protocol));
  /** Vortex s'identifie lui-même. Sinon, l'équipement pose ses questions dans le terminal. */
  protected readonly login = computed(() => this.ssh() || this.ftp() || this.screen());
  protected readonly screen = computed(() => hasScreen(this.draft().protocol));
  protected readonly serial = computed(() => this.draft().protocol === 'serial');
  protected readonly telnetEnabled = computed(() => this.app.settings()?.telnetEnabled ?? false);

  protected readonly folders = computed(() =>
    this.library
      .folders()
      .map(({ id }) => ({ value: id, label: this.library.paths().get(id) ?? '' })),
  );
  protected readonly bastions = computed(() =>
    this.library
      .connections()
      .filter(({ id, protocol }) => id !== this.id() && overSsh(protocol))
      .map(({ id, name, host }) => ({ value: id, label: `${name} (${host})` })),
  );
  /** Valeurs données par le dossier choisi. */
  protected readonly inherited = computed(
    () => this.library.folderById().get(this.draft().folderId ?? '')?.inherited ?? null,
  );
  /** Le bastion d'un dossier ne passe pas par lui-même. */
  private readonly folderJump = computed(() => {
    const id = this.inherited()?.jumpConnectionId?.value;
    return id && id !== this.id() ? (this.library.serverById().get(id)?.connection ?? null) : null;
  });
  protected readonly direct = 'direct';
  protected readonly noJump = computed(() => {
    const jump = this.folderJump();
    return jump ? `Celui du dossier (${jump.name})` : 'Connexion directe';
  });
  protected readonly jumps = computed(() => [
    ...(this.folderJump() ? [{ value: this.direct, label: 'Connexion directe' }] : []),
    ...this.bastions(),
  ]);
  protected readonly throughJump = computed(() => {
    const { jumpConnectionId, options } = this.draft();
    return jumpConnectionId !== null || (this.folderJump() !== null && !options.direct);
  });
  /** Secrets qui conviennent à la méthode choisie. */
  protected readonly loginSecrets = computed(() => {
    const list = this.draft().authMethod === 'key' ? this.vault.keys() : this.vault.passwords();
    return [
      ...list.map(({ id, name }) => ({ value: id, label: name })),
      ...(this.draft().authMethod === 'password'
        ? [{ value: this.typing, label: 'Nouveau mot de passe…' }]
        : []),
    ];
  });
  protected readonly sudoSecrets = computed(() =>
    this.vault.passwords().map(({ id, name }) => ({ value: id, label: name })),
  );
  protected readonly typing = 'typing';
  /** Mot de passe saisi ici, qui rejoindra le coffre à l'enregistrement. `null` : aucun. */
  protected readonly password = signal<string | null>(null);
  protected readonly usesVaultKey = computed(
    () => this.vault.byId().get(this.draft().loginSecretId ?? '')?.category === 'ssh_key',
  );
  protected readonly gate = signal(false);
  protected readonly test = signal<Session | null>(null);

  constructor() {
    inject(DestroyRef).onDestroy(() => this.test()?.close());
  }

  protected setProtocol(protocol: Protocol): void {
    const { protocol: before, port, host, authMethod, options } = this.draft();
    if (protocol === before) return;
    // Le nom d'un port série n'est pas celui d'un serveur.
    const kept = protocol === 'serial' || before === 'serial' ? '' : host;
    this.patch({
      protocol,
      host: kept,
      port: port === DEFAULT_PORT[before] ? DEFAULT_PORT[protocol] : port,
      ...(passwordOnly(protocol) || overSsh(protocol) ? {} : { authMethod: 'ask', username: null }),
      ...((passwordOnly(protocol) && authMethod !== 'password') ||
      (overSsh(protocol) && !overSsh(before) && !passwordOnly(before))
        ? { authMethod: 'password' }
        : {}),
      ...(isFtp(protocol) || isFtp(before)
        ? { jumpConnectionId: null, options: { ...options, direct: isFtp(protocol) } }
        : {}),
    });
  }

  protected setJump(value: string | null): void {
    const direct = value === this.direct;
    this.patch({
      jumpConnectionId: direct ? null : value,
      options: { ...this.draft().options, direct },
    });
  }

  /** Vraie connexion avec la saisie en cours, arrêtée dès que le serveur accepte l'utilisateur. */
  protected testLogin(): void {
    this.stopTest();
    this.probed.set(null);
    const draft = this.draft();
    const session = new Session({
      api: this.api,
      start: (id, _size, receive) => this.api.testSession(id, this.id(), draft, receive),
    });
    this.test.set(session);
    void session.connect();
  }

  protected stopTest(): void {
    this.test()?.close();
    this.test.set(null);
  }

  protected replaceKey(session: Session, fingerprint: string): void {
    session
      .replaceHostKey(fingerprint)
      .catch((cause: unknown) => this.failure.set(AppFailure.from(cause)));
  }

  protected readonly blocked = computed(() => {
    const { name, host, port, options } = this.draft();
    if (!name.trim() || !host.trim()) return true;
    return this.serial() ? !options.serial.baudRate : !port || !options.timeoutSeconds;
  });

  protected patch(change: Partial<ConnectionDraft>): void {
    // Un mot de passe ne sert pas de clé, ni l'inverse.
    if (change.authMethod) {
      change = { ...change, loginSecretId: null };
      this.password.set(null);
    }
    this.edited.set({ ...this.draft(), ...change });
    this.probed.set(null);
    this.stopTest();
    this.failure.set(null);
  }

  protected setLogin(value: string | null): void {
    this.password.set(value === this.typing ? '' : null);
    this.patch({ loginSecretId: value === this.typing ? null : value });
  }

  protected option(change: Partial<ConnectionOptions>): void {
    this.patch({ options: { ...this.draft().options, ...change } });
  }

  /** 0 signale une valeur invalide et bloque l'enregistrement. */
  protected number(field: HTMLInputElement): number {
    return field.validity.valid && field.value ? field.valueAsNumber : 0;
  }

  protected tags(text: string): string[] {
    return text
      .split(',')
      .map((tag) => tag.trim())
      .filter(Boolean);
  }

  protected async pickKey(): Promise<void> {
    try {
      const keyPath = await this.api.pickKeyFile();
      if (keyPath) this.option({ keyPath });
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    }
  }

  protected async probe(): Promise<void> {
    const { host, port, options } = this.draft();
    this.stopTest();
    this.probing.set(true);
    this.probed.set(null);
    try {
      const outcome = await this.api.probe(host, port, options.timeoutSeconds);
      // Le formulaire a pu changer pendant l'attente : ce résultat ne le concerne plus.
      if (this.draft().host === host && this.draft().port === port) {
        this.probed.set({ ok: outcome === 'reachable', text: PROBE[outcome] });
      }
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.probing.set(false);
    }
  }

  protected async save(): Promise<void> {
    const password = this.password();
    if (password && !this.vault.unlocked()) {
      this.gate.set(true);
      return;
    }
    this.gate.set(false);
    this.busy.set(true);
    try {
      if (password) {
        const { username, name } = this.draft();
        const user = username ?? this.inherited()?.username?.value ?? null;
        const loginSecretId = await this.vault.apply((api) =>
          api.saveSecret(null, {
            name: (user ? `${user}@${name}` : name).trim().slice(0, 120),
            category: 'ssh_password',
            username: user,
            content: { value: password, passphrase: null, notes: null },
          }),
        );
        // Si la suite échoue, un nouvel essai reprend ce secret.
        this.password.set(null);
        this.edited.set({ ...this.draft(), loginSecretId });
      }
      const id = await this.library.apply((api) => api.saveConnection(this.id(), this.draft()));
      this.closed.emit();
      if (!this.id()) this.actions.reveal(id);
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
