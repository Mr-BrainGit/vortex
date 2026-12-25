import { Component, computed, inject, input, output } from '@angular/core';
import { LucideDynamicIcon } from '@lucide/angular';
import type { Connected } from '../../core/ipc/bindings/Connected';
import type { Protocol } from '../../core/ipc/bindings/Protocol';
import type { Pane } from '../../core/sessions/sessions';
import { hasScreen, inClear, overSsh } from '../../core/sessions/protocols';
import { LibraryActions } from '../../core/actions/library-actions';
import { serverClass, serverIcon } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { ServerMonitor } from './server-monitor';

function duration(since: number): string {
  const minutes = Math.floor((Date.now() - since) / 60_000);
  if (minutes < 1) return 'depuis moins d’une minute';
  if (minutes < 60) return `depuis ${minutes} min`;
  return `depuis ${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`;
}

/** Détails du serveur, affichés à la demande. Seules des valeurs réellement connues y figurent. */
/** Ce qui protège la liaison, quand le protocole seul ne le dit pas. */
function protection(protocol: Protocol, info: Connected | null): string | null {
  if (protocol === 'ftps') return 'TLS';
  if (!hasScreen(protocol) || !info) return null;
  if (info.encrypted) return 'TLS';
  return info.via.length ? 'SSH, jusqu’au bastion' : 'Aucun';
}

@Component({
  selector: 'app-server-info',
  imports: [Button, LucideDynamicIcon, ServerMonitor],
  host: {
    role: 'dialog',
    'aria-label': 'Informations sur le serveur',
    class:
      'absolute top-2 right-3 z-[3] flex max-h-[calc(100%-16px)] w-80 flex-col gap-3 overflow-y-auto rounded-dialog bg-popover p-4 shadow-[0_0_0_1px_var(--edge),0_12px_36px_rgb(0_0_0/0.35)]',
    '(document:keydown.escape)': 'closed.emit()',
  },
  template: `
    @let shown = server();
    <div class="flex items-center gap-3">
      <svg [lucideIcon]="icon()" [size]="22" class="shrink-0" [class]="color()"></svg>
      <div class="min-w-0">
        <h2 class="truncate text-[15px] font-bold">{{ shown.connection.name }}</h2>
        <p class="truncate text-xs text-muted">{{ shown.path || 'Aucun dossier' }}</p>
      </div>
    </div>
    <dl class="form-group m-0">
      @for (row of rows(); track row.label) {
        <div class="form-row min-h-8! gap-4">
          <dt class="shrink-0">{{ row.label }}</dt>
          <dd
            class="selectable m-0 min-w-0 text-right text-xs break-all text-muted"
            [class.font-mono]="row.mono"
          >
            {{ row.value }}
          </dd>
        </div>
      }
    </dl>
    @if (ssh()) {
      <app-server-monitor [pane]="pane()" />
    }
    <div class="flex justify-end gap-2">
      <button appButton type="button" (click)="actions.editConnection(shown.connection.id)">
        Modifier…
      </button>
      <button appButton type="button" (click)="closed.emit()">Fermer</button>
    </div>
  `,
})
export class ServerInfo {
  protected readonly actions = inject(LibraryActions);
  readonly pane = input.required<Pane>();
  readonly closed = output();

  protected readonly server = computed(() => this.pane().server());
  protected readonly icon = computed(() => serverIcon(this.server().connection.icon));
  protected readonly color = computed(() =>
    serverClass(this.server().connection.color, this.server().folder),
  );

  protected readonly ssh = computed(() => overSsh(this.server().connection.protocol));

  protected readonly rows = computed(() => {
    const { connection } = this.server();
    const { session } = this.pane();
    const serial = connection.protocol === 'serial';
    const info = session.status() === 'connected' ? session.info() : null;
    const row = (label: string, value: string | null | undefined, mono = false) =>
      value ? [{ label, value, mono }] : [];
    return [
      ...row(serial ? 'Port série' : 'Hôte', connection.host, true),
      ...row('Adresse jointe', serial ? null : info?.address, true),
      ...row('Port', serial ? null : String(connection.port), true),
      ...row('Utilisateur', info?.username || connection.username, true),
      ...row('Bastion', info?.via.join(', ')),
      ...row('État', info ? `Connecté ${duration(session.connectedAt())}` : 'Non connecté'),
      ...row('Vitesse', serial ? `${connection.options.serial.baudRate} bauds` : null),
      ...row(
        'Chiffrement',
        inClear(connection.protocol) ? 'Aucun' : protection(connection.protocol, info),
      ),
      ...row('Clé d’hôte', info?.algorithm && `Vérifiée, ${info.algorithm}`),
      ...row('Empreinte', info?.fingerprint, true),
      ...row('Description', connection.description),
    ];
  });
}
