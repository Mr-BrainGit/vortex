import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import type { SecretCategory } from '../../core/ipc/bindings/SecretCategory';
import { CoreApi } from '../../core/ipc/core-api';
import { VaultStore } from '../../core/state/vault.store';
import { Button } from '../../shared/ui/button';
import { Select } from '../../shared/ui/select';
import { Sheet } from '../../shared/ui/sheet';
import { CATEGORIES } from '../../shared/vault/categories';
import { Generator } from '../../shared/vault/generator';

interface Draft {
  readonly name: string;
  readonly category: SecretCategory;
  readonly username: string;
  readonly value: string;
  readonly passphrase: string;
  readonly notes: string;
}

const EMPTY: Draft = {
  name: '',
  category: 'ssh_password',
  username: '',
  value: '',
  passphrase: '',
  notes: '',
};

@Component({
  selector: 'app-secret-editor',
  imports: [Button, Generator, Select, Sheet],
  template: `
    <app-sheet
      [heading]="id() ? 'Modifier le secret' : 'Nouveau secret'"
      [width]="560"
      [busy]="busy()"
      [blocked]="!ready() || !draft().name.trim() || !draft().value"
      [dirty]="dirty()"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      <div class="form-group">
        <div class="form-row">
          <label for="secret-name">Nom</label>
          <input
            #name
            id="secret-name"
            autocomplete="off"
            spellcheck="false"
            maxlength="120"
            [value]="draft().name"
            (input)="patch({ name: name.value })"
          />
        </div>
        <div class="form-row">
          <label for="secret-category">Catégorie</label>
          @if (id()) {
            <span class="text-muted">{{ label() }}</span>
          } @else {
            <app-select
              fieldId="secret-category"
              [choices]="categories"
              [value]="draft().category"
              (picked)="patch({ category: $event ?? 'other' })"
            />
          }
        </div>
        <div class="form-row">
          <label for="secret-username">Utilisateur</label>
          <input
            #username
            id="secret-username"
            class="font-mono"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            maxlength="255"
            placeholder="Facultatif"
            [value]="draft().username"
            (input)="patch({ username: username.value })"
          />
        </div>
        @if (draft().category === 'ssh_key') {
          <div class="form-row items-start!">
            <label for="secret-value" class="pt-2">Clé privée</label>
            <textarea
              #key
              id="secret-value"
              rows="6"
              class="flex-[0_1_360px]! font-mono text-xs!"
              autocapitalize="off"
              spellcheck="false"
              placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
              [value]="draft().value"
              (input)="patch({ value: key.value })"
            ></textarea>
          </div>
          <div class="form-row">
            <label for="secret-passphrase">Phrase secrète</label>
            <input
              #passphrase
              id="secret-passphrase"
              type="password"
              class="font-mono"
              autocomplete="off"
              placeholder="Si la clé est protégée"
              [value]="draft().passphrase"
              (input)="patch({ passphrase: passphrase.value })"
            />
          </div>
        } @else {
          <div class="form-row">
            <label for="secret-value">{{ valueLabel() }}</label>
            <span class="flex min-w-0 items-center gap-2">
              <input
                #value
                id="secret-value"
                class="font-mono"
                autocomplete="off"
                autocapitalize="off"
                spellcheck="false"
                [type]="shown() ? 'text' : 'password'"
                [value]="draft().value"
                (input)="patch({ value: value.value })"
              />
              <button appButton type="button" (click)="shown.set(!shown())">
                {{ shown() ? 'Masquer' : 'Afficher' }}
              </button>
            </span>
          </div>
        }
        <div class="form-row">
          <label for="secret-notes">Notes</label>
          <textarea
            #notes
            id="secret-notes"
            rows="2"
            maxlength="4000"
            [value]="draft().notes"
            (input)="patch({ notes: notes.value })"
          ></textarea>
        </div>
      </div>
      <p class="form-hint">
        Le contenu et les notes sont chiffrés. Le nom et l’utilisateur restent lisibles coffre
        verrouillé, comme ceux de vos connexions.
      </p>
      @if (generating()) {
        <div class="mt-4"><app-generator (generated)="use($event)" /></div>
      }
      @if (draft().category !== 'ssh_key' && !generating()) {
        <button sheetStart appButton type="button" (click)="generating.set(true)">Générer…</button>
      }
    </app-sheet>
  `,
})
export class SecretEditor {
  private readonly api = inject(CoreApi);
  private readonly vault = inject(VaultStore);

  readonly id = input<string | null>(null);
  readonly closed = output();

  protected readonly categories = CATEGORIES;
  protected readonly draft = signal(EMPTY);
  protected readonly dirty = signal(false);
  protected readonly ready = signal(false);
  protected readonly shown = signal(false);
  protected readonly generating = signal(false);
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly label = computed(
    () => CATEGORIES.find(({ value }) => value === this.draft().category)?.label,
  );
  protected readonly valueLabel = computed(
    () =>
      ({ token: 'Token', passphrase: 'Phrase secrète', other: 'Secret' })[
        this.draft().category as string
      ] ?? 'Mot de passe',
  );

  constructor() {
    effect(() => {
      const id = this.id();
      untracked(() => void this.load(id));
    });
    // Verrouillé pendant l'absence de l'utilisateur : le contenu déchiffré ne reste pas à l'écran.
    effect(() => {
      if (!this.vault.unlocked()) this.closed.emit();
    });
  }

  protected patch(change: Partial<Draft>): void {
    this.draft.update((draft) => ({ ...draft, ...change }));
    this.dirty.set(true);
    this.failure.set(null);
  }

  protected use(value: string): void {
    this.shown.set(true);
    this.patch({ value });
  }

  protected async save(): Promise<void> {
    const { name, category, username, value, passphrase, notes } = this.draft();
    const isKey = category === 'ssh_key';
    this.busy.set(true);
    try {
      await this.vault.apply((api) =>
        api.saveSecret(this.id(), {
          name,
          category,
          username: username || null,
          content: {
            // Un collage perd souvent le dernier retour à la ligne d'une clé.
            value: isKey ? `${value.trim()}\n` : value,
            passphrase: (isKey && passphrase) || null,
            notes: notes || null,
          },
        }),
      );
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }

  private async load(id: string | null): Promise<void> {
    const entry = id && this.vault.byId().get(id);
    if (entry) {
      try {
        const { value, passphrase, notes } = await this.api.revealSecret(entry.id);
        this.draft.set({
          name: entry.name,
          category: entry.category,
          username: entry.username ?? '',
          value,
          passphrase: passphrase ?? '',
          notes: notes ?? '',
        });
      } catch (cause) {
        this.failure.set(AppFailure.from(cause));
        return;
      }
    }
    this.ready.set(true);
  }
}
