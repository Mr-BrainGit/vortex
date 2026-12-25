import { Component, ElementRef, effect, inject, signal, viewChild } from '@angular/core';
import { LucideCircleAlert, LucidePlus, LucideX } from '@lucide/angular';
import { Actions } from '../core/actions/actions';
import { Notices } from '../core/errors/notices';
import { Sessions, type Tab } from '../core/sessions/sessions';
import { AppStore } from '../core/state/app.store';
import { Native } from '../core/window/native';
import { serverClass } from '../shared/look';

/** Onglets des sessions : dans la barre de titre sous Windows et Linux, sous l'en-tête sur Mac. */
@Component({
  selector: 'app-session-tabs',
  imports: [LucideCircleAlert, LucidePlus, LucideX],
  host: { class: 'flex min-w-0 items-stretch' },
  template: `
    <!-- Le focus appartient à l’onglet actif, d’où les flèches changent d’onglet. -->
    <!-- eslint-disable-next-line @angular-eslint/template/interactive-supports-focus -->
    <div
      role="tablist"
      aria-label="Sessions"
      class="flex min-w-0 flex-1 mac:gap-0.5"
      data-tauri-drag-region
      (keydown)="onKey($event)"
    >
      @for (tab of sessions.tabs(); track tab.id) {
        @let shown = sessions.visible() && tab.id === sessions.active()?.id;
        <div
          class="group relative flex min-w-9 items-center text-xs not-mac:max-w-56 not-mac:flex-[0_1_auto] not-mac:rounded-t-panel mac:flex-1 mac:rounded-control"
          [class]="
            shown ? 'not-mac:bg-surface mac:bg-selected mac:font-semibold' : 'hover:bg-hover'
          "
        >
          @if (renaming() === tab.id) {
            <input
              #name
              aria-label="Nom de l’onglet"
              maxlength="120"
              spellcheck="false"
              class="mx-6 w-full min-w-0 border-0 bg-transparent text-center outline-none not-mac:text-left"
              [value]="sessions.title(tab)"
              (blur)="rename(tab, name.value)"
              (keydown.enter)="rename(tab, name.value)"
              (keydown.escape)="renaming.set(null)"
            />
          } @else {
            <button
              type="button"
              role="tab"
              class="flex h-full min-w-0 flex-1 items-center gap-2 px-6 not-mac:pl-3 mac:justify-center"
              [attr.aria-selected]="shown"
              [tabindex]="tab.id === sessions.active()?.id ? 0 : -1"
              [title]="sessions.title(tab)"
              (click)="sessions.show(tab.id)"
              (dblclick)="renaming.set(tab.id)"
              (auxclick)="$event.button === 1 && sessions.closeTab(tab.id)"
              (contextmenu)="menu($event, tab)"
            >
              @if (!shown && attention(tab)) {
                <svg
                  lucideCircleAlert
                  [size]="13"
                  class="shrink-0 text-warn"
                  aria-label="Attention requise"
                ></svg>
              } @else {
                <span class="size-2 shrink-0 rounded-full bg-current" [class]="color(tab)"></span>
              }
              <span class="truncate">{{ sessions.title(tab) }}</span>
            </button>
            <button
              type="button"
              tabindex="-1"
              class="absolute top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded-row hover:bg-hover not-mac:right-1 mac:left-1 mac:opacity-0 mac:group-hover:opacity-100"
              [attr.aria-label]="'Fermer l’onglet ' + sessions.title(tab)"
              (click)="sessions.closeTab(tab.id)"
            >
              <svg lucideX [size]="12"></svg>
            </button>
          }
        </div>
      }
    </div>
    <button
      type="button"
      class="flex w-8 shrink-0 items-center justify-center rounded-control text-muted hover:bg-hover"
      aria-label="Ouvrir une session"
      [title]="'Ouvrir une session (' + actions.keys('search') + ')'"
      (click)="actions.run('search')"
    >
      <svg lucidePlus [size]="15"></svg>
    </button>
  `,
})
export class SessionTabs {
  protected readonly sessions = inject(Sessions);
  protected readonly actions = inject(Actions);
  protected readonly app = inject(AppStore);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly field = viewChild<ElementRef<HTMLInputElement>>('name');
  protected readonly renaming = signal<string | null>(null);

  constructor() {
    effect(() => {
      const field = this.field()?.nativeElement;
      field?.focus();
      field?.select();
    });
  }

  protected color(tab: Tab): string {
    const server = this.sessions.panes().get(tab.focused)?.server();
    return server ? serverClass(server.connection.color, server.folder) : 'text-muted';
  }

  protected attention(tab: Tab): boolean {
    return this.sessions.panesOf(tab).some(({ session }) => session.needsAttention());
  }

  protected rename(tab: Tab, name: string): void {
    // Échap retire le champ, ce qui déclenche aussi « blur ».
    if (this.renaming() !== tab.id) return;
    this.renaming.set(null);
    if (name.trim() !== this.sessions.title(tab)) this.sessions.rename(tab.id, name);
  }

  protected onKey(event: KeyboardEvent): void {
    if (!(event.target as Element).matches('[role=tab]')) return;
    const step = { ArrowLeft: -1, ArrowRight: 1 }[event.key] as 1 | -1 | undefined;
    if (!step) return;
    event.preventDefault();
    this.sessions.cycle(step);
    requestAnimationFrame(() =>
      this.host.nativeElement.querySelector<HTMLElement>('[role=tab][tabindex="0"]')?.focus(),
    );
  }

  protected menu(event: MouseEvent, tab: Tab): void {
    this.native
      .contextMenu(event, [
        { label: 'Renommer', run: () => this.renaming.set(tab.id) },
        'separator',
        { label: 'Fermer l’onglet', run: () => void this.sessions.closeTab(tab.id) },
      ])
      .catch((cause: unknown) => this.notices.report(cause));
  }
}
