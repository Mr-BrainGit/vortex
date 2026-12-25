import { Component, computed, inject, output, signal } from '@angular/core';
import { LucideTriangleAlert } from '@lucide/angular';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import { CoreApi } from '../../core/ipc/core-api';
import { paneIds } from '../../core/sessions/layout';
import { Sessions } from '../../core/sessions/sessions';
import { Button } from '../../shared/ui/button';
import { Sheet } from '../../shared/ui/sheet';
import { ServerChecklist } from './server-checklist';

/**
 * Même commande pour plusieurs terminaux, en deux temps : la saisie, puis une relecture
 * de la commande et des serveurs. Rien ne part avant la seconde confirmation.
 */
@Component({
  selector: 'app-broadcast-sheet',
  imports: [Button, LucideTriangleAlert, ServerChecklist, Sheet],
  template: `
    <app-sheet
      [heading]="
        reviewing() ? 'Envoyer cette commande à ' + servers(count()) + ' ?' : 'Envoi groupé'
      "
      [primary]="
        !reviewing()
          ? 'Vérifier…'
          : count() > 1
            ? 'Envoyer aux ' + servers(count())
            : 'Envoyer au serveur'
      "
      [width]="480"
      [busy]="busy()"
      [blocked]="!command().trim() || !count()"
      [failure]="failure()"
      (submitted)="reviewing() ? send() : reviewing.set(true)"
      (closed)="closed.emit()"
    >
      @if (reviewing()) {
        <div class="form-group mb-3 py-2">
          <p class="text-xs text-muted">Commande</p>
          <p class="selectable font-mono break-all whitespace-pre-wrap">{{ command().trim() }}</p>
        </div>
      } @else {
        <label class="mb-3 flex flex-col gap-1">
          Commande
          <input
            #field
            class="form-field w-full font-mono"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            maxlength="4096"
            [value]="command()"
            (input)="command.set(field.value)"
          />
        </label>
      }
      <app-server-checklist
        [rows]="reviewing() ? targets() : rows()"
        [selected]="selected()"
        [locked]="reviewing()"
        (changed)="picked.set($event)"
      />
      @if (production(); as production) {
        <p class="mt-3 flex gap-2.5 rounded-panel border border-warn px-3 py-2">
          <svg lucideTriangleAlert [size]="16" class="mt-0.5 shrink-0 text-warn"></svg>
          <span
            >{{ servers(production) }} en PRODUCTION. La commande sera exécutée dès l’envoi.</span
          >
        </p>
      } @else {
        <p class="form-hint">
          La commande s’ajoute à ce qui est déjà saisi dans chaque terminal, puis elle est exécutée.
        </p>
      }
      @if (reviewing()) {
        <button sheetStart appButton type="button" (click)="reviewing.set(false)">Modifier</button>
      }
    </app-sheet>
  `,
})
export class BroadcastSheet {
  private readonly api = inject(CoreApi);
  private readonly notices = inject(Notices);
  private readonly sessions = inject(Sessions);
  readonly closed = output();

  protected readonly command = signal('');
  protected readonly reviewing = signal(false);
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly rows = computed(() =>
    this.sessions.connected().map((pane) => ({ id: pane.id, server: pane.server(), pane })),
  );
  /** Au départ, les terminaux de l'onglet affiché. */
  protected readonly picked = signal<ReadonlySet<string>>(
    new Set(paneIds(this.sessions.active()?.layout ?? { kind: 'pane', id: '' })),
  );
  protected readonly targets = computed(() =>
    this.rows().filter(({ id }) => this.picked().has(id)),
  );
  protected readonly selected = computed(() => new Set(this.targets().map(({ id }) => id)));
  protected readonly count = computed(() => this.selected().size);
  protected readonly production = computed(
    () => this.targets().filter(({ server }) => server.folder?.environment === 'production').length,
  );

  /** Un serveur ouvert dans deux panneaux recevrait la commande deux fois : le compte le dit. */
  private readonly distinct = computed(
    () => new Set(this.targets().map(({ server }) => server.connection.id)).size === this.count(),
  );

  protected servers(count: number): string {
    const [one, many] = this.distinct() ? ['serveur', 'serveurs'] : ['terminal', 'terminaux'];
    return `${count} ${count > 1 ? many : one}`;
  }

  protected async send(): Promise<void> {
    const targets = this.targets();
    this.busy.set(true);
    try {
      const missed = await this.api.broadcast(
        targets.map(({ pane }) => pane.session.handle),
        this.command().trim(),
      );
      const sent = targets.length - missed.length;
      this.notices.inform(
        `Commande envoyée à ${this.servers(sent)}.`,
        missed.length ? `${this.servers(missed.length)} sans réponse : session fermée.` : null,
      );
      this.closed.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    } finally {
      this.busy.set(false);
    }
  }
}
