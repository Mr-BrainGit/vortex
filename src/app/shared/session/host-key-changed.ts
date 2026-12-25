import { Component, inject, input, output } from '@angular/core';
import { LucideTriangleAlert } from '@lucide/angular';
import { Notices } from '../../core/errors/notices';
import type { HostKeyAlert } from '../../core/ipc/bindings/HostKeyAlert';
import type { KnownFingerprint } from '../../core/ipc/bindings/KnownFingerprint';
import { Native } from '../../core/window/native';
import { Button } from '../ui/button';

const DATE = new Intl.DateTimeFormat('fr', { dateStyle: 'long' });

/** Connexion bloquée : la clé du serveur n'est plus celle qui est connue. */
@Component({
  selector: 'app-host-key-changed',
  imports: [Button, LucideTriangleAlert],
  host: { role: 'alert', class: 'flex flex-col gap-3' },
  template: `
    @let changed = alert();
    <h2 class="flex items-center gap-2.5 text-[15px] font-bold">
      <svg lucideTriangleAlert [size]="20" class="shrink-0 text-danger"></svg>
      {{
        changed.revoked
          ? 'La clé d’hôte de « ' + changed.server + ' » est révoquée'
          : 'La clé d’hôte de « ' + changed.server + ' » a changé'
      }}
    </h2>
    <p>
      La connexion est bloquée et aucun identifiant n’a été envoyé. Le serveur a peut-être été
      réinstallé, ou quelqu’un intercepte la connexion. Vérifiez l’empreinte auprès de son
      administrateur.
    </p>
    @for (known of changed.known; track known.fingerprint) {
      <div class="rounded-panel border border-line bg-group px-3 py-2">
        <p class="text-xs text-muted">{{ origin(known) }} ({{ known.algorithm }})</p>
        <p class="selectable font-mono text-xs break-all">{{ known.fingerprint }}</p>
      </div>
    }
    <div class="rounded-panel border border-danger px-3 py-2">
      <p class="text-xs text-muted">Clé présentée maintenant ({{ changed.algorithm }})</p>
      <p class="selectable font-mono text-xs break-all">{{ changed.fingerprint }}</p>
    </div>
    <div class="flex flex-wrap justify-end gap-2">
      <button appButton type="button" class="mr-auto" (click)="copy()">
        Copier les empreintes
      </button>
      @if (!changed.revoked) {
        <button appButton type="button" class="text-danger!" (click)="replace()">
          Remplacer la clé…
        </button>
      }
      <button appButton kind="primary" type="button" (click)="closed.emit()">Fermer</button>
    </div>
  `,
})
export class HostKeyChanged {
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);

  readonly alert = input.required<HostKeyAlert>();
  /** Accord donné pour l'empreinte présentée. */
  readonly replaced = output<string>();
  readonly closed = output();

  protected origin({ acceptedAt }: KnownFingerprint): string {
    return acceptedAt
      ? `Clé enregistrée le ${DATE.format(new Date(acceptedAt))}`
      : 'Clé connue dans ~/.ssh/known_hosts';
  }

  protected copy(): void {
    const { server, address, known, algorithm, fingerprint } = this.alert();
    const lines = [
      `${server} (${address})`,
      ...known.map((key) => `${this.origin(key)} (${key.algorithm}) : ${key.fingerprint}`),
      `Clé présentée (${algorithm}) : ${fingerprint}`,
    ];
    this.native.copy(lines.join('\n')).catch((cause: unknown) => this.notices.report(cause));
  }

  protected async replace(): Promise<void> {
    const { server, fingerprint } = this.alert();
    const agreed = await this.native.confirm(
      `Remplacer la clé de « ${server} » ?`,
      `Vortex fera désormais confiance à ${fingerprint}. Ne continuez que si l’administrateur du serveur a confirmé cette empreinte.`,
      'Remplacer la clé',
    );
    if (agreed) this.replaced.emit(fingerprint);
  }
}
