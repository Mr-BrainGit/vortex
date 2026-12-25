import {
  Component,
  ElementRef,
  afterRenderEffect,
  computed,
  inject,
  linkedSignal,
  signal,
  viewChild,
} from '@angular/core';
import { LucideDynamicIcon, LucideSearch } from '@lucide/angular';
import { Actions, type Action } from '../core/actions/actions';
import { LibraryActions } from '../core/actions/library-actions';
import { matches, matchesNormalized } from '../core/search/matches';
import { LibraryStore } from '../core/state/library.store';
import { serverIcon } from '../shared/look';

interface Result extends Action {
  readonly detail?: string;
}

const MAX_SERVERS = 50;

/** Recherche globale. Elle couvre les serveurs, les écrans et les actions. */
@Component({
  selector: 'app-command-palette',
  imports: [LucideDynamicIcon, LucideSearch],
  template: `
    <!-- Un dialogue modal reçoit déjà le focus par son champ. -->
    <!-- eslint-disable-next-line @angular-eslint/template/interactive-supports-focus -->
    <dialog
      #dialog
      class="mx-auto mt-[14vh] w-[min(620px,calc(100vw-40px))] overflow-hidden rounded-dialog border-0 bg-popover p-0 text-ink shadow-[0_0_0_1px_var(--edge),0_28px_70px_rgb(0_0_0/0.45)] backdrop:bg-transparent"
      aria-label="Recherche globale"
      (cancel)="cancel($event)"
      (click)="closeOnBackdrop($event)"
      (keydown)="onKey($event)"
    >
      <label class="flex h-13 items-center gap-3 border-b border-line px-4">
        <svg lucideSearch [size]="18" class="shrink-0 text-muted"></svg>
        <span class="sr-only">Rechercher un serveur, un outil ou une action</span>
        <input
          #field
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-results"
          aria-autocomplete="list"
          autocomplete="off"
          spellcheck="false"
          placeholder="Rechercher un serveur, un outil ou une action"
          class="min-w-0 flex-1 border-0 bg-transparent text-base text-ink outline-none placeholder:text-muted"
          [attr.aria-activedescendant]="
            results().length ? 'palette-' + results()[index()].id : null
          "
          [value]="query()"
          (input)="query.set(field.value)"
        />
      </label>
      <div
        id="palette-results"
        role="listbox"
        aria-label="Résultats"
        class="max-h-[50vh] overflow-y-auto p-2"
      >
        @for (action of results(); track action.id; let i = $index) {
          <div
            role="option"
            tabindex="-1"
            class="flex h-9 items-center gap-3 rounded-row px-2.5"
            [id]="'palette-' + action.id"
            [class]="i === index() ? 'bg-accent text-on-accent' : ''"
            [attr.aria-selected]="i === index()"
            (pointermove)="index.set(i)"
            (click)="run(action)"
            (keydown.enter)="run(action)"
          >
            <svg [lucideIcon]="action.icon" [size]="16" class="shrink-0"></svg>
            <span class="truncate">{{ action.label }}</span>
            <span class="flex-1 truncate text-xs">{{ action.detail }}</span>
            <kbd class="font-sans text-xs">{{ action.keys }}</kbd>
          </div>
        }
      </div>
      @if (!results().length) {
        <p class="px-4 pb-5 text-center text-muted" role="status">
          Aucun résultat pour « {{ query() }} »
        </p>
      }
    </dialog>
  `,
})
export class CommandPalette {
  protected readonly actions = inject(Actions);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');

  protected readonly query = signal('');
  private readonly library = inject(LibraryStore);
  private readonly libraryActions = inject(LibraryActions);

  /** Les serveurs d'abord, mais seulement une fois la recherche commencée. */
  protected readonly results = computed<readonly Result[]>(() => {
    const query = this.query().trim();
    const actions = this.actions.list().filter((action) => matches(action.label, query));
    if (!query) return actions;
    const servers = this.library
      .servers()
      .filter((server) => matchesNormalized(server.text, query))
      .slice(0, MAX_SERVERS)
      .map(({ connection, path }) => ({
        id: connection.id,
        label: connection.name,
        detail: [connection.host, path].filter(Boolean).join(', '),
        icon: serverIcon(connection.icon),
        run: () =>
          connection.protocol !== 'sftp'
            ? this.libraryActions.connect([connection.id])
            : this.libraryActions.reveal(connection.id),
      }));
    const tools = this.actions.tools.filter((tool) => matches(tool.label, query));
    return [...servers, ...actions, ...tools];
  });
  protected readonly index = linkedSignal({ source: this.results, computation: () => 0 });

  constructor() {
    afterRenderEffect(() => {
      const dialog = this.dialog().nativeElement;
      if (this.actions.paletteOpen()) {
        if (dialog.open) return;
        this.query.set('');
        dialog.showModal();
      } else if (dialog.open) {
        dialog.close();
      }
    });
  }

  protected onKey(event: KeyboardEvent): void {
    const count = this.results().length;
    if (event.key === 'ArrowDown' && count) this.move((this.index() + 1) % count);
    else if (event.key === 'ArrowUp' && count) this.move((this.index() - 1 + count) % count);
    else if (event.key === 'Escape') this.actions.paletteOpen.set(false);
    else if (event.key === 'Enter' && count) this.run(this.results()[this.index()]);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  protected run(action: Result): void {
    this.actions.paletteOpen.set(false);
    action.run();
  }

  /** `close` arrive en retard et refermerait une palette rouverte aussitôt : seul l'état décide. */
  protected cancel(event: Event): void {
    event.preventDefault();
    this.actions.paletteOpen.set(false);
  }

  protected closeOnBackdrop(event: MouseEvent): void {
    if (event.target === this.dialog().nativeElement) this.actions.paletteOpen.set(false);
  }

  private move(index: number): void {
    this.index.set(index);
    const options = this.dialog().nativeElement.querySelectorAll('[role=option]');
    options[index]?.scrollIntoView({ block: 'nearest' });
  }
}
