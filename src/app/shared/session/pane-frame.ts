import { Component, computed, inject, input } from '@angular/core';
import { LucideLockOpen, LucideX } from '@lucide/angular';
import { Notices } from '../../core/errors/notices';
import { hasScreen, inClear } from '../../core/sessions/protocols';
import { Sessions, type Pane } from '../../core/sessions/sessions';
import { serverClass } from '../look';
import { Button } from '../ui/button';
import { HostKeyChanged } from './host-key-changed';
import { SessionPrompt } from './session-prompt';

const STEPS = {
  connecting: 'Connexion',
  authenticating: 'Identification',
  opening_terminal: 'Ouverture du terminal',
  opening_files: 'Ouverture des fichiers',
};

/** Cadre d'un panneau : le serveur en tête, son contenu, et ce que la session demande ou signale. */
@Component({
  selector: 'app-pane-frame',
  imports: [Button, HostKeyChanged, LucideLockOpen, LucideX, SessionPrompt],
  host: { class: 'contents' },
  template: `
    @if (!bare()) {
      <!-- La couleur de l'environnement reste visible pendant toute la session. -->
      <div
        class="h-[3px] shrink-0 bg-current"
        [class]="color()"
        [class.opacity-50]="!focused()"
      ></div>
      <header class="group flex h-7 shrink-0 items-center gap-2 pr-2 pl-3.5 text-xs">
        <span class="truncate font-semibold" [class.text-muted]="!focused()">{{
          server().connection.name
        }}</span>
        <span class="min-w-0 flex-1 truncate font-mono text-muted">{{
          server().connection.host
        }}</span>
        <!-- Reste visible pendant toute la session. -->
        @if (clear()) {
          <span
            class="flex shrink-0 items-center gap-1 text-warn"
            title="Tout ce qui circule peut être lu sur le réseau, mots de passe compris."
          >
            <svg lucideLockOpen [size]="12"></svg>Non chiffré
          </span>
        }
        <span class="flex shrink-0 items-center gap-1.5 text-muted" role="status">
          <span class="size-2 rounded-full" [class]="status().dot"></span>{{ status().label }}
        </span>
        <button
          type="button"
          class="flex size-5 items-center justify-center rounded-row text-muted opacity-0 group-hover:opacity-100 hover:bg-hover focus-visible:opacity-100"
          [attr.aria-label]="'Fermer la session ' + server().connection.name"
          (click)="sessions.closePane(pane().id)"
        >
          <svg lucideX [size]="13"></svg>
        </button>
      </header>
    }
    <ng-content />
    @if (panel(); as kind) {
      <div
        class="absolute inset-0 flex overflow-y-auto p-3"
        [class.top-[31px]]="!bare()"
        [class.items-end]="kind === 'ended'"
        [class.pointer-events-none]="kind === 'ended'"
        (mousedown)="keepFocus($event)"
      >
        <div
          data-keep-focus
          class="pointer-events-auto m-auto rounded-dialog bg-popover p-5 shadow-[0_0_0_1px_var(--edge),0_12px_36px_rgb(0_0_0/0.35)]"
          [class]="
            kind === 'ended' || kind === 'idle'
              ? 'mb-0 w-full rounded-panel! p-3.5!'
              : 'w-[min(440px,100%)]'
          "
        >
          @switch (kind) {
            @case ('question') {
              @if (session().question(); as asked) {
                <app-session-prompt
                  [question]="asked.question"
                  [focused]="visible() && focused()"
                  (answered)="session().answer($event)"
                  (cancelled)="sessions.closePane(pane().id)"
                />
              }
            }
            @case ('host_key') {
              @if (session().end()?.hostKey; as alert) {
                <app-host-key-changed
                  [alert]="alert"
                  (replaced)="replaceKey($event)"
                  (closed)="sessions.closePane(pane().id)"
                />
              }
            }
            @case ('connecting') {
              <div class="appear-late flex items-center gap-3">
                <p class="flex-1" role="status">{{ status().label }}</p>
                <button appButton type="button" (click)="sessions.closePane(pane().id)">
                  Annuler
                </button>
              </div>
            }
            @case ('idle') {
              <div class="flex items-center gap-3">
                <p class="flex-1">Cette session n’est pas connectée.</p>
                <button appButton kind="primary" type="button" (click)="session().connect()">
                  Se connecter
                </button>
              </div>
            }
            @default {
              <div class="flex flex-wrap items-center gap-3">
                <div class="min-w-48 flex-1">
                  <p class="font-semibold">{{ ending().title }}</p>
                  <p class="text-muted">{{ ending().text }}</p>
                  @if (session().end()?.error?.detail; as detail) {
                    <p class="selectable font-mono text-xs text-muted">{{ detail }}</p>
                  }
                </div>
                @if (session().retry()) {
                  <button appButton type="button" (click)="session().stopRetrying()">
                    Ne plus essayer
                  </button>
                } @else {
                  <button appButton type="button" (click)="sessions.closePane(pane().id)">
                    Fermer
                  </button>
                }
                <button appButton kind="primary" type="button" (click)="session().connect()">
                  {{ session().retry() ? 'Reconnecter maintenant' : 'Reconnecter' }}
                </button>
              </div>
            }
          }
        </div>
      </div>
    }
  `,
})
export class PaneFrame {
  protected readonly sessions = inject(Sessions);
  private readonly notices = inject(Notices);

  readonly pane = input.required<Pane>();
  readonly visible = input.required<boolean>();
  readonly focused = input.required<boolean>();
  /** Sans l'en-tête, en plein écran. Le contenu montre alors lui-même le serveur. */
  readonly bare = input(false);

  protected readonly session = computed(() => this.pane().session);
  protected readonly server = computed(() => this.pane().server());
  readonly color = computed(() =>
    serverClass(this.server().connection.color, this.server().folder),
  );

  /** VNC peut être protégé par TLS, ou jusqu'à un bastion : on ne le sait qu'une fois connecté. */
  readonly clear = computed(() => {
    const { protocol } = this.server().connection;
    const info = this.session().status() === 'connected' ? this.session().info() : null;
    return (
      inClear(protocol) || (hasScreen(protocol) && !!info && !info.encrypted && !info.via.length)
    );
  });

  protected readonly panel = computed(() => {
    const session = this.session();
    if (session.question()) return 'question';
    if (session.status() === 'idle') return 'idle';
    if (session.status() === 'connecting') return 'connecting';
    if (session.status() !== 'ended') return null;
    return session.end()?.hostKey ? 'host_key' : 'ended';
  });

  protected readonly status = computed(() => {
    const session = this.session();
    if (session.question()) return { label: 'Réponse attendue', dot: 'bg-warn' };
    switch (session.status()) {
      case 'connected':
        return { label: 'Connecté', dot: 'bg-ok' };
      case 'connecting': {
        const step = session.step();
        const name = this.server().connection.name;
        const label = STEPS[step?.step ?? 'connecting'];
        return {
          label: step && step.server !== name ? `${label} à ${step.server}…` : `${label}…`,
          dot: 'bg-warn animate-pulse',
        };
      }
      case 'idle':
        return { label: 'Non connecté', dot: 'bg-muted' };
      case 'ended':
        return session.retry()
          ? { label: 'Coupé', dot: 'bg-warn' }
          : session.end()?.outcome === 'closed'
            ? { label: 'Fermé', dot: 'bg-muted' }
            : { label: 'Déconnecté', dot: 'bg-danger' };
    }
  });

  protected readonly ending = computed(() => {
    const [end, retry] = [this.session().end(), this.session().retry()];
    if (retry) {
      return {
        title: end?.error?.message ?? 'La connexion a été coupée.',
        text: `Nouvelle tentative dans ${retry.seconds} s (essai ${retry.attempt}).`,
      };
    }
    if (end?.error) return { title: end.error.message, text: end.error.action ?? '' };
    return {
      title: 'Session terminée',
      text: end?.exitStatus ? `Le serveur a rendu le code ${end.exitStatus}.` : '',
    };
  });

  /** Un clic à côté de la question ne lui retire pas le clavier. */
  protected keepFocus(event: MouseEvent): void {
    if (event.target === event.currentTarget) event.preventDefault();
  }

  protected replaceKey(fingerprint: string): void {
    this.session()
      .replaceHostKey(fingerprint)
      .catch((cause: unknown) => this.notices.report(cause));
  }
}
