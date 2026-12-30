import { Component, computed, inject, input, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import type { FolderDefaults } from '../../core/ipc/bindings/FolderDefaults';
import type { FolderDraft } from '../../core/ipc/bindings/FolderDraft';
import { CoreApi } from '../../core/ipc/core-api';
import { LibraryStore } from '../../core/state/library.store';
import { ENVIRONMENTS, ICON_CHOICES } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { ColorPicker } from '../../shared/ui/color-picker';
import { Select } from '../../shared/ui/select';
import { Sheet } from '../../shared/ui/sheet';

@Component({
  selector: 'app-folder-editor',
  imports: [Button, ColorPicker, Select, Sheet],
  template: `
    <app-sheet
      [heading]="id() ? 'Modifier le dossier' : 'Nouveau dossier'"
      [primary]="id() ? 'Enregistrer' : 'Créer'"
      [width]="460"
      [busy]="busy()"
      [blocked]="!draft().name.trim()"
      [dirty]="edited() !== null"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      <div class="form-group">
        <div class="form-row">
          <label for="folder-name">Nom</label>
          <input
            #name
            id="folder-name"
            autocomplete="off"
            spellcheck="false"
            maxlength="120"
            [value]="draft().name"
            (input)="patch({ name: name.value })"
          />
        </div>
        <div class="form-row">
          <label for="folder-parent">Dans le dossier</label>
          <app-select
            fieldId="folder-parent"
            none="Aucun"
            [choices]="parents()"
            [value]="draft().parentId"
            (picked)="patch({ parentId: $event })"
          />
        </div>
        <div class="form-row">
          <label for="folder-environment">Environnement</label>
          <app-select
            fieldId="folder-environment"
            none="Celui du dossier parent"
            [choices]="environments"
            [value]="draft().environment"
            (picked)="patch({ environment: $event })"
          />
        </div>
        <div class="form-row">
          <span aria-hidden="true">Couleur</span>
          <app-color-picker
            name="folder-color"
            none="Celle de l’environnement ou du dossier parent"
            aria-label="Couleur"
            [value]="draft().color"
            (picked)="patch({ color: $event })"
          />
        </div>
        <div class="form-row">
          <label for="folder-icon">Icône</label>
          <app-select
            fieldId="folder-icon"
            none="Dossier"
            [choices]="icons"
            [value]="draft().icon"
            (picked)="patch({ icon: $event })"
          />
        </div>
      </div>
      <h2 class="form-title mt-4">Valeurs par défaut des connexions</h2>
      <div class="form-group">
        <div class="form-row">
          <label for="folder-username">Utilisateur</label>
          <input
            #username
            id="folder-username"
            class="font-mono"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            maxlength="255"
            [placeholder]="above()?.username?.value ?? 'Aucun'"
            [value]="draft().defaults.username ?? ''"
            (input)="defaults({ username: username.value || null })"
          />
        </div>
        <div class="form-row">
          <label for="folder-key">Clé privée</label>
          <span class="flex min-w-0 items-center gap-2">
            <input
              #key
              id="folder-key"
              class="font-mono"
              autocomplete="off"
              spellcheck="false"
              [placeholder]="above()?.keyPath?.value ?? 'Celle de ~/.ssh'"
              [value]="draft().defaults.keyPath ?? ''"
              (input)="defaults({ keyPath: key.value || null })"
            />
            <button appButton type="button" (click)="pickKey()">Choisir…</button>
          </span>
        </div>
        <div class="form-row">
          <label for="folder-jump">Bastion</label>
          <app-select
            fieldId="folder-jump"
            [none]="inheritedJump()"
            [choices]="bastions()"
            [value]="draft().defaults.jumpConnectionId"
            (picked)="defaults({ jumpConnectionId: $event })"
          />
        </div>
      </div>
      <p class="form-hint">
        Elles servent aux connexions du dossier et de ses sous-dossiers qui n’ont pas les leurs.
      </p>
    </app-sheet>
  `,
})
export class FolderEditor {
  private readonly api = inject(CoreApi);
  private readonly library = inject(LibraryStore);
  readonly id = input<string | null>(null);
  readonly parentId = input<string | null>(null);
  readonly closed = output();

  protected readonly environments = ENVIRONMENTS;
  protected readonly icons = ICON_CHOICES;
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly edited = signal<FolderDraft | null>(null);

  private readonly original = computed<FolderDraft>(() => {
    const folder = this.library.folderById().get(this.id() ?? '');
    return {
      name: folder?.name ?? '',
      parentId: folder ? folder.parentId : this.parentId(),
      environment: folder?.ownEnvironment ?? null,
      color: folder?.color ?? null,
      icon: folder?.icon ?? null,
      defaults: folder?.defaults ?? { username: null, keyPath: null, jumpConnectionId: null },
    };
  });
  protected readonly draft = computed(() => this.edited() ?? this.original());

  /** Un dossier ne peut pas être rangé dans lui-même. */
  protected readonly parents = computed(() => {
    const id = this.id();
    const own = id ? this.library.subtree(id) : new Set<string>();
    return this.library
      .folders()
      .filter((folder) => !own.has(folder.id))
      .map((folder) => ({
        value: folder.id,
        label: this.library.paths().get(folder.id) ?? folder.name,
      }));
  });

  /** Ce que donnent les dossiers parents. */
  protected readonly above = computed(
    () => this.library.folderById().get(this.draft().parentId ?? '')?.inherited ?? null,
  );
  protected readonly bastions = computed(() =>
    this.library
      .connections()
      .filter(({ protocol }) => protocol === 'ssh')
      .map(({ id, name, host }) => ({ value: id, label: `${name} (${host})` })),
  );
  protected readonly inheritedJump = computed(() => {
    const id = this.above()?.jumpConnectionId?.value;
    const name = id && this.library.serverById().get(id)?.connection.name;
    return name ? `Celui du dossier parent (${name})` : 'Aucun';
  });

  protected defaults(change: Partial<FolderDefaults>): void {
    this.patch({ defaults: { ...this.draft().defaults, ...change } });
  }

  protected async pickKey(): Promise<void> {
    try {
      const keyPath = await this.api.pickKeyFile();
      if (keyPath) this.defaults({ keyPath });
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    }
  }

  protected patch(change: Partial<FolderDraft>): void {
    this.edited.set({ ...this.draft(), ...change });
  }

  protected async save(): Promise<void> {
    this.busy.set(true);
    try {
      await this.library.apply((api) => api.saveFolder(this.id(), this.draft()));
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
