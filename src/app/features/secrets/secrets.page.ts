import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, effect, inject, linkedSignal, signal } from '@angular/core';
import {
  LucideCopy,
  LucideDynamicIcon,
  LucideEllipsis,
  LucideEye,
  LucideEyeOff,
  LucideLock,
  LucidePlus,
  LucideRefreshCw,
  LucideTimer,
} from '@lucide/angular';
import { LibraryActions } from '../../core/actions/library-actions';
import { Notices } from '../../core/errors/notices';
import type { SecretCategory } from '../../core/ipc/bindings/SecretCategory';
import type { SecretContent } from '../../core/ipc/bindings/SecretContent';
import type { SecretEntry } from '../../core/ipc/bindings/SecretEntry';
import type { SecretField } from '../../core/ipc/bindings/SecretField';
import { CoreApi } from '../../core/ipc/core-api';
import { AppStore } from '../../core/state/app.store';
import { Editors } from '../../core/state/editors';
import { LibraryStore } from '../../core/state/library.store';
import { VaultStore } from '../../core/state/vault.store';
import { Native } from '../../core/window/native';
import type { Choice } from '../../shared/look';
import { relativeTime } from '../../shared/relative-time';
import { Button } from '../../shared/ui/button';
import { EmptyState } from '../../shared/ui/empty-state';
import { Page } from '../../shared/ui/page';
import { Segmented } from '../../shared/ui/segmented';
import { categoryIcon, categoryLabel } from '../../shared/vault/categories';
import { Copied } from '../../shared/vault/copied';
import { VaultGate } from '../../shared/vault/vault-gate';

type Filter = 'all' | 'keys' | 'passwords' | 'tokens' | 'databases';

const FILTERS: Readonly<Record<Filter, readonly SecretCategory[]>> = {
  all: [],
  keys: ['ssh_key', 'passphrase'],
  passwords: ['ssh_password', 'account', 'rdp', 'docker'],
  tokens: ['token'],
  databases: ['database'],
};
const DATE = new Intl.DateTimeFormat('fr', { dateStyle: 'medium', timeStyle: 'short' });

@Component({
  selector: 'app-secrets-page',
  imports: [
    Button,
    EmptyState,
    LucideCopy,
    LucideDynamicIcon,
    LucideEllipsis,
    LucideEye,
    LucideEyeOff,
    LucideLock,
    LucidePlus,
    LucideRefreshCw,
    LucideTimer,
    NgTemplateOutlet,
    Page,
    Segmented,
    VaultGate,
  ],
  templateUrl: './secrets.page.html',
  styleUrl: './secrets.page.css',
})
export class SecretsPage {
  private readonly api = inject(CoreApi);
  private readonly app = inject(AppStore);
  private readonly library = inject(LibraryStore);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  protected readonly actions = inject(LibraryActions);
  protected readonly editors = inject(Editors);
  protected readonly vault = inject(VaultStore);

  protected readonly icon = categoryIcon;
  protected readonly category = categoryLabel;
  protected readonly time = relativeTime;
  protected readonly emptyIcon = LucideLock;
  protected readonly date = (iso: string) => DATE.format(new Date(iso));

  protected readonly filters: readonly Choice<Filter>[] = [
    { value: 'all', label: 'Tous' },
    { value: 'keys', label: 'Clés SSH' },
    { value: 'passwords', label: 'Mots de passe' },
    { value: 'tokens', label: 'Tokens' },
    { value: 'databases', label: 'Bases de données' },
  ];
  protected readonly filter = signal<Filter>('all');
  protected readonly focused = signal(false);
  protected readonly copied = new Copied();

  protected readonly subtitle = computed(() => {
    const status = this.vault.status();
    if (!status?.exists) return 'Mots de passe et clés, chiffrés sur cet ordinateur';
    if (!status.unlocked) return 'Verrouillé';
    return `Déverrouillé, verrouillage après ${this.app.settings()?.vaultLockMinutes} min d’inactivité`;
  });
  protected readonly rows = computed(() => {
    const wanted = FILTERS[this.filter()];
    return this.vault
      .secrets()
      .filter(({ category }) => !wanted.length || wanted.includes(category));
  });
  protected readonly selectedId = signal<string | null>(null);
  protected readonly selected = computed(
    () => this.rows().find(({ id }) => id === this.selectedId()) ?? this.rows()[0] ?? null,
  );
  /** Contenu demandé par l'utilisateur. Oublié dès que la sélection ou l'état du coffre change. */
  protected readonly revealed = linkedSignal<unknown, SecretContent | null>({
    source: () => [this.selected(), this.vault.unlocked()],
    computation: () => null,
  });
  /** Connexions qui citent chaque secret, à l'identification ou pour sudo. */
  private readonly uses = computed(() => {
    const uses = new Map<string, { id: string; name: string; host: string }[]>();
    for (const connection of this.library.connections()) {
      for (const id of new Set([connection.loginSecretId, connection.sudoSecretId])) {
        if (id) uses.set(id, [...(uses.get(id) ?? []), connection]);
      }
    }
    return uses;
  });
  protected readonly status = computed(() => {
    const count = this.rows().length;
    return `${count} secret${count > 1 ? 's' : ''}`;
  });

  constructor() {
    // Une valeur affichée puis oubliée ne reste pas à l'écran.
    effect((cleanup) => {
      if (!this.revealed()) return;
      const timer = setTimeout(() => this.revealed.set(null), 30_000);
      cleanup(() => clearTimeout(timer));
    });
  }

  protected usedBy = (entry: SecretEntry) => this.uses().get(entry.id) ?? [];

  protected usage(entry: SecretEntry): string {
    const count = this.usedBy(entry).length;
    return count ? `${count} connexion${count > 1 ? 's' : ''}` : 'Aucune';
  }

  protected onKey(event: KeyboardEvent): void {
    const rows = this.rows();
    const entry = this.selected();
    const index = rows.findIndex(({ id }) => id === entry?.id);
    const move = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: rows.length - 1 }[
      event.key
    ];
    if (move !== undefined) {
      const next = rows[Math.min(rows.length - 1, Math.max(0, move))];
      this.selectedId.set(next?.id ?? null);
      requestAnimationFrame(() =>
        document.getElementById(`secret-${next?.id}`)?.scrollIntoView({ block: 'nearest' }),
      );
    } else if (event.key === 'Enter' && entry) this.edit(entry);
    else if ((event.key === 'Delete' || event.key === 'Backspace') && entry)
      void this.remove(entry);
    else return;
    event.preventDefault();
  }

  protected edit(entry: SecretEntry): void {
    this.editors.open({ kind: 'secret', id: entry.id });
  }

  protected async toggle(entry: SecretEntry): Promise<void> {
    if (this.revealed()) {
      this.revealed.set(null);
      return;
    }
    try {
      const content = await this.api.revealSecret(entry.id);
      // La sélection a pu changer pendant la lecture.
      if (this.selected()?.id === entry.id && this.vault.unlocked()) this.revealed.set(content);
    } catch (cause) {
      this.notices.report(cause);
    }
  }

  protected copy(entry: SecretEntry, field: SecretField = 'value', version?: string): void {
    void this.copied.run(this.api.copySecret(entry.id, field, version));
  }

  /** Ni la clé publique ni l'utilisateur ne sont confidentiels : ils restent dans le presse-papiers. */
  protected copyPlain(text: string): void {
    this.native.copy(text).catch((cause: unknown) => this.notices.report(cause));
  }

  protected async remove(entry: SecretEntry): Promise<void> {
    const used = this.usedBy(entry);
    const agreed = await this.native.confirm(
      `Supprimer « ${entry.name} » ?`,
      used.length
        ? `Ces connexions redemanderont leur mot de passe : ${used.map(({ name }) => name).join(', ')}. Le secret et son historique seront effacés définitivement.`
        : 'Le secret et son historique seront effacés définitivement.',
      'Supprimer',
    );
    if (!agreed) return;
    try {
      await this.vault.apply((api) => api.deleteSecret(entry.id));
      await this.library.load();
    } catch (cause) {
      this.notices.report(cause);
    }
  }

  protected lock(): void {
    this.vault
      .apply((api) => api.lockVault())
      .catch((cause: unknown) => this.notices.report(cause));
  }

  protected rowMenu(event: MouseEvent, entry: SecretEntry): void {
    event.stopPropagation();
    this.selectedId.set(entry.id);
    this.native
      .contextMenu(event, [
        { label: 'Copier', run: () => this.copy(entry) },
        { label: 'Modifier…', run: () => this.edit(entry) },
        'separator',
        { label: 'Supprimer…', run: () => void this.remove(entry) },
      ])
      .catch((cause: unknown) => this.notices.report(cause));
  }

  protected vaultMenu(event: MouseEvent): void {
    const open = (task: 'password' | 'recovery' | 'export' | 'import') => () =>
      this.editors.open({ kind: 'vault', task });
    this.native
      .contextMenu(event, [
        { label: 'Importer un coffre…', run: open('import') },
        {
          label: 'Exporter le coffre…',
          disabled: !this.vault.secrets().length,
          run: open('export'),
        },
        'separator',
        { label: 'Changer le mot de passe maître…', run: open('password') },
        {
          label: this.vault.status()?.recovery
            ? 'Remplacer la clé de secours…'
            : 'Créer une clé de secours…',
          run: open('recovery'),
        },
      ])
      .catch((cause: unknown) => this.notices.report(cause));
  }
}
