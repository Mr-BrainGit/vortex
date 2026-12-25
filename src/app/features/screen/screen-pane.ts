import {
  Component,
  DestroyRef,
  ElementRef,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  untracked,
  viewChild,
} from '@angular/core';
import RFB from '@novnc/novnc';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import { Sessions, type Pane } from '../../core/sessions/sessions';
import { PaneFrame } from '../../shared/session/pane-frame';
import { ScreenChannel } from './screen-channel';
import { ScreenViews } from './screen-view';

/** L'écran d'un serveur. noVNC dessine l'image et traduit le clavier et la souris. */
@Component({
  selector: 'app-screen-pane',
  imports: [PaneFrame],
  host: {
    class: 'flex min-h-0 flex-col overflow-hidden bg-surface',
    '(focusin)': 'sessions.focus(pane().id)',
    '(pointerdown)': 'sessions.focus(pane().id)',
  },
  template: `
    <app-pane-frame [pane]="pane()" [visible]="visible()" [focused]="focused()">
      <div
        #target
        class="min-h-0 flex-1 border-t border-line bg-black"
        role="application"
        [attr.aria-label]="'Écran de ' + pane().server().connection.name"
      ></div>
    </app-pane-frame>
  `,
})
export class ScreenPane {
  protected readonly sessions = inject(Sessions);
  private readonly notices = inject(Notices);
  private readonly views = inject(ScreenViews);

  readonly pane = input.required<Pane>();
  readonly visible = input.required<boolean>();
  readonly focused = input.required<boolean>();
  private readonly target = viewChild.required<ElementRef<HTMLElement>>('target');
  private readonly view = computed(() => this.views.view(this.pane()));

  private rfb: RFB | null = null;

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
      const text = this.pane().session.copied();
      if (text) this.view().copied.set(text);
    });
    effect(() => {
      const [fit, watching] = [this.view().fit(), this.view().watching()];
      if (!this.view().remote() || !this.rfb) return;
      this.rfb.scaleViewport = fit;
      this.rfb.viewOnly = watching;
    });
    effect(() => {
      if (this.view().remote() && this.visible() && this.focused()) {
        untracked(() => requestAnimationFrame(() => this.takeFocus()));
      }
    });
    // Un serveur RDP adapte son écran à la place disponible, dès la connexion.
    afterNextRender(() => {
      const target = this.target().nativeElement;
      const observer = new ResizeObserver(() => this.measure(target));
      observer.observe(target);
      destroyed.onDestroy(() => observer.disconnect());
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
    rfb.background = 'black';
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
      view.remote.set({
        // RDP confie le texte au cœur, qui le propose au serveur sans perdre d'accent.
        paste: (text) => (this.adapts() ? session.write(text) : rfb.clipboardPasteFrom(text)),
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

  private measure({ clientWidth, clientHeight }: HTMLElement): void {
    // Un onglet caché n'a pas de taille.
    if (this.adapts() && clientWidth && clientHeight) {
      this.pane().session.resize({ columns: clientWidth, rows: clientHeight });
    }
  }

  private hide(): void {
    const { rfb } = this;
    if (!rfb) return;
    this.rfb = null;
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
