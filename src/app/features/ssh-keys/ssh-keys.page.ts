import { Component, computed, effect, inject, signal, untracked } from '@angular/core';
import {
  LucideCopy,
  LucideDownload,
  LucideEllipsis,
  LucideKeyRound,
  LucidePlus,
} from '@lucide/angular';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { KeyInfo } from '../../core/ipc/bindings/KeyInfo';
import type { KeyRing } from '../../core/ipc/bindings/KeyRing';
import type { LocalKey } from '../../core/ipc/bindings/LocalKey';
import type { SecretEntry } from '../../core/ipc/bindings/SecretEntry';
import { CoreApi } from '../../core/ipc/core-api';
import { Editors } from '../../core/state/editors';
import { LibraryStore } from '../../core/state/library.store';
import { VaultStore } from '../../core/state/vault.store';
import { Native, type MenuEntry } from '../../core/window/native';
import { Button } from '../../shared/ui/button';
import { EmptyState } from '../../shared/ui/empty-state';
import { Failure } from '../../shared/ui/failure';
import { Page } from '../../shared/ui/page';
import { KeyRow } from './key-row';

/** Clés SSH du coffre et de ce poste. Aucune clé privée n'arrive jusqu'ici. */
@Component({
  selector: 'app-ssh-keys-page',
  imports: [
    Button,
    EmptyState,
    Failure,
    KeyRow,
    LucideCopy,
    LucideDownload,
    LucideEllipsis,
    LucidePlus,
    Page,
  ],
  templateUrl: './ssh-keys.page.html',
})
export class SshKeysPage {
  private readonly api = inject(CoreApi);
  private readonly library = inject(LibraryStore);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly vault = inject(VaultStore);
  protected readonly editors = inject(Editors);
  protected readonly icon = LucideKeyRound;

  protected readonly ring = signal<KeyRing | null>(null);
  protected readonly failure = signal<AppFailure | null>(null);

  /** Nombre de connexions qui se servent de chaque secret. */
  private readonly uses = computed(() => {
    const uses = new Map<string, number>();
    for (const { loginSecretId: id } of this.library.connections())
      if (id) uses.set(id, (uses.get(id) ?? 0) + 1);
    return uses;
  });
  protected readonly kept = computed(() => {
    const infos = new Map(this.ring()?.vault.map(({ id, info }) => [id, info]));
    return this.vault
      .secrets()
      .filter(({ category }) => category === 'ssh_key')
      .map((entry) => ({ entry, info: infos.get(entry.id) ?? null }));
  });
  /** Une clé copiée dans le coffre reste aussi dans son dossier : autant le dire. */
  private readonly keptPrints = computed(
    () => new Set(this.kept().flatMap(({ info }) => info?.fingerprint ?? [])),
  );

  constructor() {
    // Une clé créée, importée ou supprimée change la liste des secrets.
    effect(() => {
      this.vault.secrets();
      untracked(() => void this.load());
    });
  }

  protected async load(): Promise<void> {
    try {
      this.ring.set(await this.api.sshKeys());
      this.failure.set(null);
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    }
  }

  protected keptNotes(entry: SecretEntry, info: KeyInfo | null): string[] {
    const uses = this.uses().get(entry.id) ?? 0;
    return [
      uses ? `Utilisée par ${uses} connexion${uses > 1 ? 's' : ''}` : 'Pas encore utilisée',
      ...(info ? [] : ['clé publique inconnue : phrase secrète manquante']),
    ];
  }

  protected localNotes(key: LocalKey): string[] {
    return [
      !key.private
        ? 'Clé publique seule'
        : key.encrypted
          ? 'Protégée par une phrase secrète'
          : 'Sans phrase secrète',
      ...(key.info && this.keptPrints().has(key.info.fingerprint) ? ['aussi dans le coffre'] : []),
    ];
  }

  protected copy(key: string | null): void {
    if (!key) return;
    this.native.copy(key).then(
      () => this.notices.inform('Clé publique copiée.', 'Elle n’a rien de secret.'),
      (cause: unknown) => this.notices.report(cause),
    );
  }

  protected keptMenu(event: MouseEvent, { id, name, publicKey }: SecretEntry): void {
    this.menu(event, [
      { label: 'Copier la clé publique', disabled: !publicKey, run: () => this.copy(publicKey) },
      ...this.install(name, publicKey),
      'separator',
      { label: 'Exporter…', run: () => this.editors.open({ kind: 'ssh-key-export', id, name }) },
      { label: 'Modifier…', run: () => this.editors.open({ kind: 'secret', id }) },
      { label: 'Supprimer…', run: () => void this.remove(id, name) },
    ]);
  }

  protected localMenu(event: MouseEvent, key: LocalKey): void {
    const { file, encrypted, publicKey } = key;
    this.menu(event, [
      { label: 'Copier la clé publique', disabled: !publicKey, run: () => this.copy(publicKey) },
      ...this.install(key.comment || file, publicKey),
      'separator',
      {
        label: 'Copier dans le coffre…',
        disabled: !key.private,
        run: () => this.editors.open({ kind: 'ssh-key-import', file, encrypted }),
      },
    ]);
  }

  private install(name: string, publicKey: string | null): MenuEntry[] {
    return [
      {
        label: 'Installer sur un serveur…',
        disabled: !publicKey,
        run: () => publicKey && this.editors.open({ kind: 'ssh-key-install', name, publicKey }),
      },
    ];
  }

  private menu(event: MouseEvent, entries: readonly MenuEntry[]): void {
    this.native.contextMenu(event, entries).catch((cause: unknown) => this.notices.report(cause));
  }

  private async remove(id: string, name: string): Promise<void> {
    const uses = this.uses().get(id) ?? 0;
    const agreed = await this.native.confirm(
      `Supprimer la clé « ${name} » ?`,
      `${uses ? `${uses} connexion${uses > 1 ? 's s’en servent et ne pourront' : ' s’en sert et ne pourra'} plus s’identifier avec elle. ` : ''}La clé privée sera effacée définitivement du coffre. Les serveurs qui l’acceptent ne sont pas modifiés.`,
      'Supprimer',
    );
    if (!agreed) return;
    try {
      await this.vault.apply((api) => api.deleteSecret(id));
      await this.library.load();
    } catch (cause) {
      this.notices.report(cause);
    }
  }
}
