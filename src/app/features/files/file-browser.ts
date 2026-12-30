import { computed, signal, type WritableSignal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import type { Machine } from '../../core/files/transfers';
import type { FileEntry } from '../../core/ipc/bindings/FileEntry';
import type { FolderListing } from '../../core/ipc/bindings/FolderListing';
import type { CoreApi } from '../../core/ipc/core-api';
import { Selection } from '../../shared/selection';
import { sortEntries, type Sort, type SortKey } from './format';

/** Dossiers gardés pour s'afficher sans attendre. */
const KEPT = 50;

/** Une liste de fichiers : ceux d'un serveur, ou de cet ordinateur. */
export class FileBrowser {
  readonly id = crypto.randomUUID();
  readonly machine: WritableSignal<Machine>;
  readonly listing = signal<FolderListing | null>(null);
  readonly failure = signal<AppFailure | null>(null);
  readonly loading = signal(false);
  /** Les fichiers cachés comptent sur un serveur, rarement sur un poste. */
  readonly showHidden: WritableSignal<boolean>;
  readonly sort = signal<Sort>({ key: 'name', descending: false });
  readonly rows = computed(() => {
    const entries = this.listing()?.entries ?? [];
    return sortEntries(
      this.showHidden() ? entries : entries.filter((entry) => !entry.hidden),
      this.sort(),
    );
  });
  readonly hiddenCount = computed(() => (this.listing()?.entries.length ?? 0) - this.rows().length);
  readonly selection = new Selection(computed(() => this.rows().map(({ name }) => name)));
  readonly selected = computed(() =>
    this.rows().filter(({ name }) => this.selection.ids().has(name)),
  );
  private request = 0;
  /** Dossiers déjà lus, du plus ancien au plus récent. */
  private readonly visited = new Map<string, FolderListing>();

  constructor(
    private readonly api: CoreApi,
    /** Erreur sans effet sur ce qui est affiché. */
    private readonly report: (cause: unknown) => void,
    machine: Machine,
  ) {
    this.machine = signal(machine);
    this.showHidden = signal(machine !== null);
  }

  /** Change de machine, et repart de son dossier de départ. */
  use(machine: Machine): void {
    this.request++;
    this.machine.set(machine);
    this.showHidden.set(machine !== null);
    this.listing.set(null);
    this.visited.clear();
    this.selection.clear();
    void this.open(null);
  }

  /** Sans chemin, le dossier de départ. `select` : élément à montrer ensuite. */
  async open(path: string | null, select: string | null = null): Promise<void> {
    const request = ++this.request;
    const previous = this.listing();
    const known = path === null || path === previous?.path ? undefined : this.visited.get(path);
    this.loading.set(true);
    this.failure.set(null);
    // Un serveur lointain met du temps à répondre : le contenu déjà vu s'affiche, puis se met à jour.
    if (known) this.show(known, select);
    try {
      const listing = await this.read(path);
      if (request !== this.request) return;
      this.keep(listing);
      this.show(listing, known ? null : select);
    } catch (cause) {
      if (request !== this.request) return;
      if (known) {
        this.visited.delete(known.path);
        if (previous) this.show(previous, null);
      }
      // Un dossier interdit ne fait pas perdre celui où l'on est.
      if (this.listing()) this.report(cause);
      else this.failure.set(AppFailure.from(cause));
    } finally {
      if (request === this.request) this.loading.set(false);
    }
  }

  refresh(select: string | null = null): Promise<void> {
    return this.open(this.listing()?.path ?? null, select);
  }

  up(): void {
    const crumbs = this.listing()?.crumbs ?? [];
    const above = crumbs.at(-2);
    if (above) void this.open(above.path, crumbs.at(-1)?.name);
  }

  path(name: string): string {
    const listing = this.listing();
    if (!listing) return name;
    const { path, separator } = listing;
    return path.endsWith(separator) ? path + name : path + separator + name;
  }

  paths(entries: readonly FileEntry[]): string[] {
    return entries.map(({ name }) => this.path(name));
  }

  sortBy(key: SortKey): void {
    this.sort.update((sort) => ({ key, descending: sort.key === key && !sort.descending }));
  }

  private show(listing: FolderListing, select: string | null): void {
    const same = listing.path === this.listing()?.path;
    this.listing.set(listing);
    if (select && this.rows().some(({ name }) => name === select)) this.selection.only(select);
    else if (!same) this.selection.clear();
  }

  private keep(listing: FolderListing): void {
    this.visited.delete(listing.path);
    this.visited.set(listing.path, listing);
    const [oldest] = this.visited.keys();
    if (this.visited.size > KEPT) this.visited.delete(oldest);
  }

  private async read(path: string | null): Promise<FolderListing> {
    const machine = this.machine();
    if (machine) return this.api.listRemote(machine.session.handle, path);
    return this.api.listLocal(path ?? (await this.api.localPlaces())[0].path);
  }
}
