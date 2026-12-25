import { Component, computed, inject, input, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import { CoreApi } from '../../core/ipc/core-api';
import { overSsh } from '../../core/sessions/protocols';
import { Sessions } from '../../core/sessions/sessions';
import { serverClass } from '../../shared/look';
import { Sheet } from '../../shared/ui/sheet';

/** Autorise une clé publique sur un serveur déjà connecté. Le bouton vaut accord pour ce seul serveur. */
@Component({
  selector: 'app-key-install-sheet',
  imports: [Sheet],
  template: `
    <app-sheet
      [heading]="'Installer la clé « ' + name() + ' »'"
      primary="Installer"
      [busy]="busy()"
      [blocked]="!chosen()"
      [failure]="failure()"
      (submitted)="save()"
      (closed)="closed.emit()"
    >
      @if (panes().length) {
        <div role="radiogroup" aria-label="Serveur" class="form-group max-h-[38vh] overflow-y-auto">
          @for (pane of panes(); track pane.id) {
            <label class="form-row justify-start! gap-2.5!">
              <input
                type="radio"
                name="install-server"
                [checked]="pane.id === chosen()?.id"
                (change)="picked.set(pane.id)"
              />
              <span
                class="size-2 shrink-0 rounded-full bg-current"
                [class]="color(pane.server().connection.color, pane.server().folder)"
              ></span>
              <span class="flex-1 truncate">{{ pane.server().connection.name }}</span>
              <span class="truncate font-mono text-xs text-muted">
                {{ pane.session.info()?.username }}@{{ pane.server().connection.host }}
              </span>
            </label>
          }
        </div>
        <p class="form-hint">
          Vortex ajoutera une ligne à <span class="font-mono">~/.ssh/authorized_keys</span> sur ce
          serveur. Les clés déjà présentes ne changent pas.
        </p>
      } @else {
        <p class="text-muted">
          Connectez-vous d’abord au serveur, avec son mot de passe par exemple, puis revenez ici.
        </p>
      }
    </app-sheet>
  `,
})
export class KeyInstallSheet {
  private readonly api = inject(CoreApi);
  private readonly notices = inject(Notices);
  private readonly sessions = inject(Sessions);
  protected readonly panes = computed(() =>
    this.sessions.reachable().filter((pane) => overSsh(pane.server().connection.protocol)),
  );
  readonly name = input.required<string>();
  readonly publicKey = input.required<string>();
  readonly closed = output();
  protected readonly color = serverClass;
  protected readonly picked = signal<string | null>(null);
  /** Un seul serveur connecté : c'est lui. Sinon, l'utilisateur choisit. */
  protected readonly chosen = computed(() => {
    const panes = this.panes();
    if (panes.length === 1) return panes[0];
    return panes.find(({ id }) => id === this.picked()) ?? null;
  });
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  protected async save(): Promise<void> {
    const pane = this.chosen();
    if (!pane) return;
    this.busy.set(true);
    this.failure.set(null);
    try {
      const server = pane.server().connection.name;
      const added = await this.api.installSshKey(
        pane.session.handle,
        this.publicKey(),
        this.name(),
      );
      this.notices.inform(
        added
          ? `« ${server} » accepte maintenant la clé « ${this.name()} ».`
          : `« ${server} » acceptait déjà cette clé.`,
        added ? 'Choisissez-la dans la connexion pour ne plus saisir de mot de passe.' : null,
      );
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
