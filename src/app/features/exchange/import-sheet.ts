import { Component, computed, inject, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { ImportItem } from '../../core/ipc/bindings/ImportItem';
import type { ImportPreview } from '../../core/ipc/bindings/ImportPreview';
import { CoreApi } from '../../core/ipc/core-api';
import { DEFAULT_PORT } from '../../core/sessions/protocols';
import { LibraryStore } from '../../core/state/library.store';
import { Button } from '../../shared/ui/button';
import { Select } from '../../shared/ui/select';
import { Sheet } from '../../shared/ui/sheet';

const plural = (count: number, one: string, many: string) => `${count} ${count > 1 ? many : one}`;

/** Rien n'est enregistré avant la confirmation : la feuille montre d'abord ce qui a été trouvé. */
@Component({
  selector: 'app-import-sheet',
  imports: [Button, Select, Sheet],
  templateUrl: './import-sheet.html',
})
export class ImportSheet {
  private readonly api = inject(CoreApi);
  private readonly library = inject(LibraryStore);
  private readonly notices = inject(Notices);
  readonly closed = output();

  protected readonly preview = signal<ImportPreview | null>(null);
  protected readonly searched = signal(false);
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly folderId = signal<string | null>(null);

  protected readonly selected = computed(
    () => this.preview()?.items.filter((item) => item.selected).length ?? 0,
  );
  protected readonly primary = computed(() =>
    this.selected() ? `Importer ${plural(this.selected(), 'connexion', 'connexions')}` : 'Importer',
  );
  protected readonly folders = computed(() =>
    this.library
      .folders()
      .map(({ id }) => ({ value: id, label: this.library.paths().get(id) ?? '' })),
  );

  constructor() {
    // La configuration SSH de la machine est proposée d'office.
    void this.read(() => this.api.previewSshConfig()).then(() => this.searched.set(true));
  }

  protected chooseFile(): Promise<void> {
    return this.read(() => this.api.previewFile());
  }

  protected toggle(item: ImportItem, selected: boolean): void {
    this.select((other) => (other.key === item.key ? selected : other.selected));
  }

  protected toggleAll(selected: boolean): void {
    this.select(() => selected);
  }

  protected details({ connection }: ImportItem): string {
    const user = connection.username ? `${connection.username}@` : '';
    return `${user}${connection.host}${connection.port === DEFAULT_PORT[connection.protocol] ? '' : `, port ${connection.port}`}`;
  }

  protected bastion(item: ImportItem): string {
    return this.preview()?.items.find((other) => other.key === item.jumpKey)?.connection.name ?? '';
  }

  protected async save(): Promise<void> {
    const preview = this.preview();
    if (!preview) return;
    this.busy.set(true);
    try {
      const count = await this.library.apply((api) => api.applyImport(preview, this.folderId()));
      this.notices.inform(`${plural(count, 'connexion importée', 'connexions importées')}.`);
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }

  private select(choose: (item: ImportItem) => boolean): void {
    this.failure.set(null);
    this.preview.update(
      (preview) =>
        preview && {
          ...preview,
          items: preview.items.map((item) => ({ ...item, selected: choose(item) })),
        },
    );
  }

  /** Un choix annulé garde l'aperçu en place. */
  private async read(source: () => Promise<ImportPreview | null>): Promise<void> {
    this.busy.set(true);
    this.failure.set(null);
    try {
      const preview = await source();
      if (preview) this.preview.set(preview);
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
