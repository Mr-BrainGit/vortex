import {
  Component,
  DestroyRef,
  ElementRef,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import RFB from '@novnc/novnc';
import { LucideLockOpen } from '@lucide/angular';
import { Actions } from '../../core/actions/actions';
import { AppFailure } from '../../core/errors/app-failure';
import { CoreApi } from '../../core/ipc/core-api';
import { Notices } from '../../core/errors/notices';
import { AppStore } from '../../core/state/app.store';
import { Sessions, type Pane } from '../../core/sessions/sessions';
import { FullScreen } from '../../core/window/full-screen';
import { PaneFrame } from '../../shared/session/pane-frame';
import { ClipboardShare } from './clipboard-share';
import { RawDecoder } from './raw-decoder';
import { ScreenChannel } from './screen-channel';
import { ScreenToolbar } from './screen-toolbar';
import { ScreenViews } from './screen-view';

/** Près du bord du haut, la souris fait revenir la barre. Plus bas, la barre s'efface. */
const SHOW_ABOVE = 4;
const HIDE_BELOW = 160;
const BAR_DELAY = 4000;
/** Laisse au serveur le temps de changer de taille. */
const FIT_DELAY = 2000;
/** Numéro que le protocole VNC donne aux images sans compression. */
const RAW = 0;
/** Écart ignoré, en points : les serveurs arrondissent. */
const FIT_MARGIN = 8;

/** L'écran d'un serveur. noVNC dessine l'image et traduit le clavier et la souris. */
@Component({
  selector: 'app-screen-pane',
  imports: [LucideLockOpen, PaneFrame, ScreenToolbar],
  host: {
    class: 'flex min-h-0 flex-col overflow-hidden bg-surface',
    '[style.position]': "full() ? 'fixed' : null",
    '[style.z-index]': 'full() ? 5 : null',
    '(pointermove)': 'follow($event)',
    '(focusin)': 'sessions.focus(pane().id)',
    '(pointerdown)': 'sessions.focus(pane().id)',
  },
  template: `
    <app-pane-frame
      [pane]="pane()"
      [visible]="visible()"
      [focused]="focused()"
      [bare]="full()"
      #frame
    >
      <div
        #target
        class="min-h-0 flex-1 border-line bg-black"
        [class.border-t]="!full()"
        role="application"
        [attr.aria-label]="'Écran de ' + pane().server().connection.name"
      ></div>
    </app-pane-frame>
    @if (full() && (bar() || pane().session.status() !== 'connected')) {
      <!-- Sur Mac, la barre de menus descend du bord du haut : elle ne doit pas couvrir celle-ci. -->
      <div
        class="absolute left-1/2 z-[1] flex -translate-x-1/2 items-center gap-3 rounded-dialog bg-popover p-2 pl-4 shadow-[0_0_0_1px_var(--edge),0_12px_36px_rgb(0_0_0/0.35)]"
        [class]="store.isMac() ? 'top-18' : 'top-2'"
        role="toolbar"
        aria-label="Plein écran"
      >
        <span
          class="size-2.5 shrink-0 rounded-full bg-current"
          [class]="frame.color()"
          aria-hidden="true"
        ></span>
        <span class="max-w-60 truncate font-semibold">{{ pane().server().connection.name }}</span>
        @if (frame.clear()) {
          <span class="flex shrink-0 items-center gap-1 text-xs text-warn">
            <svg lucideLockOpen [size]="12"></svg>Non chiffré
          </span>
        }
        <app-screen-toolbar [pane]="pane()" />
      </div>
    }
  `,
})
export class ScreenPane {
  protected readonly sessions = inject(Sessions);
  protected readonly store = inject(AppStore);
  private readonly actions = inject(Actions);
  private readonly fullScreen = inject(FullScreen);
  private readonly notices = inject(Notices);
  private readonly api = inject(CoreApi);
  private readonly views = inject(ScreenViews);

  readonly pane = input.required<Pane>();
  readonly visible = input.required<boolean>();
  readonly focused = input.required<boolean>();
  private readonly target = viewChild.required<ElementRef<HTMLElement>>('target');
  private readonly view = computed(() => this.views.view(this.pane()));

  protected readonly full = computed(() => this.fullScreen.pane() === this.pane().id);
  protected readonly bar = signal(false);
  private barTimer: ReturnType<typeof setTimeout> | undefined;
  private fitTimer: ReturnType<typeof setTimeout> | undefined;

  private rfb: RFB | null = null;
  private share: ClipboardShare | null = null;

  constructor() {
    const destroyed = inject(DestroyRef);
    effect((onCleanup) => {
      const { session } = this.pane();
      if (session.status() !== 'connected') return;
      const target = this.target().nativeElement;
      untracked(() => this.show(target));
      onCleanup(() => this.hide());
    });
    effect(() => {
      const copied = this.pane().session.copied();
      if (!copied) return;
      this.view().copied.set(copied.text);
      if (copied.shared) untracked(() => void this.views.receive(copied.text));
    });
    effect(() => {
      if (this.pane().session.clipboard() !== 'not_given') return;
      this.notices.inform(
        'Ce serveur n’a pas donné le texte copié.',
        'Un bastion, comme WALLIX, peut l’interdire. Demandez ce droit à son administrateur.',
      );
    });
    effect(() => {
      const [fit, watching] = [this.view().fit(), this.view().watching()];
      if (!this.view().remote() || !this.rfb) return;
      this.rfb.scaleViewport = fit;
      this.rfb.viewOnly = watching;
      this.share?.check();
    });
    effect(() => {
      if (this.view().remote() && this.visible() && this.focused()) {
        untracked(() => requestAnimationFrame(() => this.takeFocus()));
      }
    });
    // La barre se montre un instant, pour apprendre comment sortir.
    effect((onCleanup) => {
      if (!this.full()) return;
      this.bar.set(true);
      this.barTimer = setTimeout(() => {
        this.barTimer = undefined;
        this.bar.set(false);
      }, BAR_DELAY);
      onCleanup(() => clearTimeout(this.barTimer));
    });
    // Un serveur RDP adapte son écran à la place disponible, dès la connexion.
    afterNextRender(() => {
      const target = this.target().nativeElement;
      const observer = new ResizeObserver(() => this.measure(target));
      observer.observe(target);
      // noVNC garde toutes les touches : celle-ci est prise avant lui.
      const onKey = (event: KeyboardEvent) => {
        if (!this.actions.leavesScreen(event)) return;
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat) this.actions.run('fullscreen');
      };
      target.addEventListener('keydown', onKey, { capture: true });
      destroyed.onDestroy(() => {
        observer.disconnect();
        target.removeEventListener('keydown', onKey, { capture: true });
      });
    });
    destroyed.onDestroy(() => this.hide());
  }

  private show(target: HTMLElement): void {
    const { session } = this.pane();
    const view = this.view();
    const channel = new ScreenChannel((bytes) => session.send(bytes));
    // L'écran reste partagé : ouvrir Vortex ne chasse pas la personne déjà connectée.
    const rfb = new RFB(target, channel, { shared: true });
    this.rfb = rfb;
    rfb._decoders[RAW] = new RawDecoder();
    rfb.background = 'black';
    this.watchSize(target);
    rfb.addEventListener('clipboard', ({ detail }) => view.copied.set(detail.text));
    rfb.addEventListener('disconnect', () => {
      if (this.rfb !== rfb) return;
      // Le serveur a envoyé une image illisible : garder la liaison ouverte ne servirait à rien.
      this.notices.report(
        new AppFailure({
          code: 'ssh_protocol',
          message: 'L’image envoyée par ce serveur n’a pas pu être affichée.',
          action: 'Reconnectez-vous. Si l’erreur revient, vérifiez les réglages du serveur.',
          detail: null,
        }),
      );
      session.close();
    });
    rfb.addEventListener('connect', () => {
      if (this.rfb !== rfb) return;
      if (this.adapts()) {
        const isMac = this.store.isMac();
        this.share = new ClipboardShare(target, rfb, session, this.api, this.notices, isMac);
      }
      view.remote.set({
        // RDP confie le texte au cœur, qui le propose au serveur sans perdre d'accent.
        paste: (text) => {
          if (!this.share) return rfb.clipboardPasteFrom(text);
          session.write(text);
          this.share.sent();
        },
        ctrlAltDel: () => rfb.sendCtrlAltDel(),
        focus: () => rfb.focus({ preventScroll: true }),
      });
    });
    session.attach({
      write: (bytes, done) => {
        if (typeof bytes !== 'string') channel.receive(bytes);
        done?.();
      },
      focus: () => this.takeFocus(),
      find: () => undefined,
      clear: () => undefined,
      text: () => '',
    });
    channel.start();
  }

  private readonly adapts = computed(() => this.pane().server().connection.protocol === 'rdp');

  private measure(target: HTMLElement): void {
    const { clientWidth, clientHeight } = target;
    // Un onglet caché n'a pas de taille.
    if (this.adapts() && clientWidth && clientHeight) {
      this.pane().session.resize({ columns: clientWidth, rows: clientHeight });
      this.compare(target);
    }
  }

  protected follow({ clientY }: PointerEvent): void {
    if (!this.full()) return;
    if (clientY <= SHOW_ABOVE) {
      clearTimeout(this.barTimer);
      this.barTimer = undefined;
      this.bar.set(true);
    } else if (clientY > HIDE_BELOW && !this.barTimer) this.bar.set(false);
  }

  private sizes: MutationObserver | null = null;

  /** noVNC donne au canevas la taille du bureau, sans prévenir quand elle change. */
  private watchSize(target: HTMLElement): void {
    const canvas = target.querySelector('canvas');
    if (!canvas) return;
    this.sizes = new MutationObserver(() => this.compare(target));
    this.sizes.observe(canvas, { attributeFilter: ['width', 'height'] });
  }

  private compare(target: HTMLElement): void {
    clearTimeout(this.fitTimer);
    this.fitTimer = setTimeout(() => {
      const canvas = this.adapts() && target.clientWidth ? target.querySelector('canvas') : null;
      if (!canvas) return;
      const gap = Math.max(
        Math.abs(canvas.width - target.clientWidth),
        Math.abs(canvas.height - target.clientHeight),
      );
      this.view().misfit.set(gap > FIT_MARGIN);
    }, FIT_DELAY);
  }

  private hide(): void {
    const { rfb } = this;
    if (!rfb) return;
    this.rfb = null;
    this.share?.close();
    this.share = null;
    this.sizes?.disconnect();
    clearTimeout(this.fitTimer);
    this.view().misfit.set(false);
    this.pane().session.detach();
    this.view().remote.set(null);
    this.view().copied.set('');
    rfb.disconnect();
  }

  private takeFocus(): void {
    // Un champ de saisie ouvert par-dessus garde le clavier.
    const elsewhere = document.activeElement?.closest('dialog, [role=search], [data-keep-focus]');
    if (!elsewhere && this.sessions.visible()) this.rfb?.focus({ preventScroll: true });
  }
}
