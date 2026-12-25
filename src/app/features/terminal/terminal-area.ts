import { NgTemplateOutlet } from '@angular/common';
import {
  Component,
  ElementRef,
  TemplateRef,
  computed,
  inject,
  input,
  signal,
  viewChild,
} from '@angular/core';
import {
  LucideColumns2,
  LucideFolderOpen,
  LucideInfo,
  LucideSearch,
  LucideSend,
} from '@lucide/angular';
import { overSsh } from '../../core/sessions/protocols';
import { Actions } from '../../core/actions/actions';
import { Notices } from '../../core/errors/notices';
import { place, type Divider } from '../../core/sessions/layout';
import { Sessions, type Pane, type Tab } from '../../core/sessions/sessions';
import { Native } from '../../core/window/native';
import { Button } from '../../shared/ui/button';
import { Page } from '../../shared/ui/page';
import { ServerInfo } from './server-info';
import { TerminalPane } from './terminal-pane';

const percent = (value: number) => `${value * 100}%`;

/** Ce que le cadre de la fenêtre fournit pour un panneau qui vient d'une autre fonctionnalité. */
export interface PaneContext {
  readonly $implicit: Pane;
  readonly visible: boolean;
  readonly focused: boolean;
}

/**
 * Tous les panneaux de tous les onglets. Ils restent dans la page quand un autre écran
 * est affiché : leur contenu et leur position de lecture sont conservés.
 */
@Component({
  selector: 'app-terminal-area',
  imports: [
    Button,
    LucideColumns2,
    LucideFolderOpen,
    LucideInfo,
    LucideSearch,
    LucideSend,
    NgTemplateOutlet,
    Page,
    ServerInfo,
    TerminalPane,
  ],
  host: { class: 'block h-full' },
  template: `
    <app-page [heading]="heading()" [subtitle]="subtitle()" [fixed]="true">
      <div pageActions class="flex items-center gap-2">
        @if (sessions.current(); as pane) {
          @if (pane.kind === 'files') {
            <ng-container
              [ngTemplateOutlet]="filesToolbar()"
              [ngTemplateOutletContext]="{ $implicit: pane }"
            />
          } @else if (pane.kind === 'screen') {
            <ng-container
              [ngTemplateOutlet]="screenToolbar()"
              [ngTemplateOutletContext]="{ $implicit: pane }"
            />
          } @else if (overSsh(pane.server().connection.protocol)) {
            <button
              appButton
              type="button"
              aria-label="Fichiers du serveur"
              [title]="'Fichiers du serveur (' + actions.keys('session-files') + ')'"
              (click)="actions.run('session-files')"
            >
              <svg lucideFolderOpen [size]="16"></svg
              ><span class="hidden not-mac:min-[1080px]:inline">Fichiers</span>
            </button>
          }
        }
        @if (!sessions.current() || sessions.current()?.kind === 'terminal') {
          <button
            appButton
            type="button"
            title="Diviser"
            aria-label="Diviser"
            aria-haspopup="menu"
            (click)="splitMenu($event)"
          >
            <svg lucideColumns2 [size]="16"></svg
            ><span class="hidden not-mac:min-[1080px]:inline">Diviser</span>
          </button>
          <button
            appButton
            type="button"
            aria-label="Envoi groupé"
            [title]="'Envoi groupé (' + actions.keys('broadcast') + ')'"
            [disabled]="!sessions.connected().length"
            (click)="actions.run('broadcast')"
          >
            <svg lucideSend [size]="16"></svg
            ><span class="hidden not-mac:min-[1080px]:inline">Envoi groupé</span>
          </button>
          <button
            appButton
            type="button"
            aria-label="Rechercher dans le terminal"
            [title]="'Rechercher dans le terminal (' + actions.keys('find') + ')'"
            (click)="actions.run('find')"
          >
            <svg lucideSearch [size]="16"></svg>
          </button>
        }
        <button
          appButton
          type="button"
          title="Informations"
          aria-label="Informations"
          [attr.aria-expanded]="informing()"
          (click)="informing.set(!informing())"
        >
          <svg lucideInfo [size]="16"></svg>
        </button>
      </div>
      <div #area class="relative h-full overflow-hidden">
        @for (item of placed(); track item.pane.id) {
          <div
            class="absolute"
            [class.hidden]="!item.active"
            [style.left]="item.left"
            [style.top]="item.top"
            [style.width]="item.width"
            [style.height]="item.height"
          >
            @if (item.pane.kind === 'files') {
              <ng-container
                [ngTemplateOutlet]="filesPane()"
                [ngTemplateOutletContext]="context(item)"
              />
            } @else if (item.pane.kind === 'screen') {
              <ng-container
                [ngTemplateOutlet]="screenPane()"
                [ngTemplateOutletContext]="context(item)"
              />
            } @else {
              <app-terminal-pane
                class="absolute inset-0"
                [pane]="item.pane"
                [visible]="item.active && sessions.visible()"
                [focused]="item.focused"
              />
            }
          </div>
        }
        @for (divider of dividers(); track divider.path) {
          <div
            role="separator"
            tabindex="0"
            class="absolute z-[1] touch-none"
            [class]="
              divider.direction === 'row'
                ? 'w-2 -translate-x-1 cursor-col-resize'
                : 'h-2 -translate-y-1 cursor-row-resize'
            "
            [attr.aria-label]="'Taille des panneaux'"
            [attr.aria-orientation]="divider.direction === 'row' ? 'vertical' : 'horizontal'"
            [attr.aria-valuenow]="round(divider.ratio)"
            [style.left]="line(divider).left"
            [style.top]="line(divider).top"
            [style.width]="line(divider).width"
            [style.height]="line(divider).height"
            (pointerdown)="grab($event, divider)"
            (pointermove)="drag($event)"
            (pointerup)="grabbed = null"
            (pointercancel)="grabbed = null"
            (dblclick)="setRatio(divider, 0.5)"
            (keydown)="nudge($event, divider)"
          >
            <span
              class="absolute bg-line"
              [class]="
                divider.direction === 'row' ? 'inset-y-0 left-1 w-px' : 'inset-x-0 top-1 h-px'
              "
            ></span>
          </div>
        }
        @if (informing() && sessions.current(); as pane) {
          <app-server-info [pane]="$any(pane)" (closed)="informing.set(false)" />
        }
      </div>
    </app-page>
  `,
})
export class TerminalArea {
  protected readonly overSsh = overSsh;
  protected readonly sessions = inject(Sessions);
  protected readonly actions = inject(Actions);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly area = viewChild.required<ElementRef<HTMLElement>>('area');

  /** Contenu et boutons d'un onglet de fichiers. */
  readonly filesPane = input.required<TemplateRef<PaneContext>>();
  readonly filesToolbar = input.required<TemplateRef<{ $implicit: Pane }>>();

  /** Contenu et boutons d'un écran distant. */
  readonly screenPane = input.required<TemplateRef<PaneContext>>();
  readonly screenToolbar = input.required<TemplateRef<{ $implicit: Pane }>>();

  protected readonly informing = signal(false);
  protected grabbed: Divider | null = null;

  /** Dans l'ordre de création : une division ne déplace aucun terminal déjà affiché. */
  protected readonly placed = computed(() => {
    const activeId = this.sessions.active()?.id;
    const where = new Map(
      this.sessions
        .tabs()
        .flatMap((tab) =>
          [...place(tab.layout).panes].map(([id, rect]) => [id, { tab, rect }] as const),
        ),
    );
    return [...this.sessions.panes().values()].flatMap((pane) => {
      const found = where.get(pane.id);
      if (!found) return [];
      const { tab, rect } = found;
      return {
        pane,
        active: tab.id === activeId,
        focused: tab.focused === pane.id,
        left: percent(rect.x),
        top: percent(rect.y),
        width: percent(rect.width),
        height: percent(rect.height),
      };
    });
  });

  protected readonly dividers = computed(() => {
    const tab = this.sessions.active();
    return tab ? place(tab.layout).dividers : [];
  });

  protected readonly heading = computed(() => {
    const tab = this.sessions.active();
    return tab ? this.sessions.title(tab) : '';
  });
  protected readonly subtitle = computed(() => {
    const tab = this.sessions.active();
    return tab ? this.summary(tab) : '';
  });

  protected context(item: { pane: Pane; active: boolean; focused: boolean }): PaneContext {
    return {
      $implicit: item.pane,
      visible: item.active && this.sessions.visible(),
      focused: item.focused,
    };
  }

  protected round = (ratio: number) => Math.round(ratio * 100);

  protected line({ x, y, width, height, direction, ratio }: Divider) {
    return direction === 'row'
      ? { left: percent(x + width * ratio), top: percent(y), width: null, height: percent(height) }
      : { left: percent(x), top: percent(y + height * ratio), width: percent(width), height: null };
  }

  protected grab(event: PointerEvent, divider: Divider): void {
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    this.grabbed = divider;
  }

  protected drag(event: PointerEvent): void {
    const divider = this.grabbed;
    if (!divider) return;
    const box = this.area().nativeElement.getBoundingClientRect();
    const position =
      divider.direction === 'row'
        ? ((event.clientX - box.left) / box.width - divider.x) / divider.width
        : ((event.clientY - box.top) / box.height - divider.y) / divider.height;
    this.setRatio(divider, position);
  }

  protected nudge(event: KeyboardEvent, divider: Divider): void {
    const step = { ArrowLeft: -0.02, ArrowUp: -0.02, ArrowRight: 0.02, ArrowDown: 0.02 }[event.key];
    if (!step) return;
    event.preventDefault();
    this.setRatio(divider, divider.ratio + step);
  }

  protected setRatio(divider: Divider, ratio: number): void {
    const tab = this.sessions.active();
    if (tab) this.sessions.resizePanes(tab.id, divider.path, ratio);
  }

  protected splitMenu(event: MouseEvent): void {
    this.native
      .contextMenu(event, [
        { label: 'À droite', run: () => this.actions.run('split-right') },
        { label: 'En bas', run: () => this.actions.run('split-down') },
      ])
      .catch((cause: unknown) => this.notices.report(cause));
  }

  private summary(tab: Tab): string {
    const panes = this.sessions.panesOf(tab);
    if (panes.length === 1) {
      const { connection, path } = panes[0].server();
      return [path, connection.host].filter(Boolean).join(', ');
    }
    const open = panes.filter(({ session }) => session.status() === 'connected').length;
    return open === panes.length
      ? `${open} sessions connectées`
      : `${open} ${open > 1 ? 'sessions connectées' : 'session connectée'} sur ${panes.length}`;
  }
}
