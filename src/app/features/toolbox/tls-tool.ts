import { Component, computed, inject } from '@angular/core';
import { LucideShieldAlert, LucideShieldCheck } from '@lucide/angular';
import type { TlsReport } from '../../core/ipc/bindings/TlsReport';
import { CoreApi } from '../../core/ipc/core-api';
import { Field, portOf } from './field';
import { ToolForm } from './tool-form';
import { ToolMemory } from './tool-memory';
import { ToolRun } from './tool-run';
import { commonName, daysLeft } from './certificate';

const DATE = new Intl.DateTimeFormat('fr', { dateStyle: 'medium', timeStyle: 'short' });

@Component({
  selector: 'app-tls-tool',
  imports: [Field, LucideShieldAlert, LucideShieldCheck, ToolForm],
  host: { class: 'flex flex-col gap-4' },
  template: `
    <app-tool-form
      primary="Inspecter"
      [busy]="run.busy()"
      [blocked]="!host().trim() || port() === null"
      [failure]="run.failure()"
      (started)="start()"
      (stopped)="run.stop()"
    >
      <app-field class="w-72" label="Hôte" placeholder="exemple.fr" [(value)]="host" />
      <app-field class="w-24" label="Port" [(value)]="typed" />
    </app-tool-form>
    <div aria-live="polite" class="flex flex-col gap-4">
      @if (run.result(); as report) {
        @let days = left();
        <p class="flex items-center gap-2 font-semibold">
          @if (report.problem; as problem) {
            <svg lucideShieldAlert [size]="18" class="shrink-0 text-danger"></svg>{{ problem }}
          } @else {
            <svg
              lucideShieldCheck
              [size]="18"
              class="shrink-0"
              [class]="days < 15 ? 'text-warn' : 'text-ok'"
            ></svg>
            Certificat valide, expire
            {{ days < 1 ? 'aujourd’hui' : days === 1 ? 'demain' : 'dans ' + days + ' jours' }}
          }
        </p>
        <dl class="form-group m-0">
          @for (row of rows(); track row.label) {
            <div class="form-row py-1">
              <dt class="shrink-0">{{ row.label }}</dt>
              <dd class="selectable m-0 min-w-0 text-right text-xs break-words text-muted">
                {{ row.value }}
              </dd>
            </div>
          }
        </dl>
        <section aria-labelledby="tls-chain">
          <h2 id="tls-chain" class="form-title">Certificats envoyés par le service</h2>
          <ol class="form-group m-0 list-none">
            @for (item of report.certificates; track item.sha256) {
              <li class="form-row py-1">
                <span class="min-w-0">
                  <span class="block truncate">{{ short(item.subject) }}</span>
                  <span class="block truncate text-xs text-muted">
                    signé par {{ short(item.issuer) }}
                  </span>
                </span>
                <span class="shrink-0 text-xs text-muted">
                  {{ item.authority ? 'Autorité' : 'Serveur' }}, jusqu’au {{ date(item.notAfter) }}
                </span>
              </li>
            }
          </ol>
        </section>
      }
    </div>
  `,
})
export class TlsTool {
  private readonly api = inject(CoreApi);
  private readonly memory = inject(ToolMemory);
  protected readonly host = this.memory.signal('host', '');
  protected readonly typed = this.memory.signal('tls.port', '443');
  protected readonly port = computed(() => portOf(this.typed()));
  protected readonly run = new ToolRun<TlsReport>('tls');
  protected readonly short = commonName;
  protected readonly date = (seconds: number) => DATE.format(new Date(seconds * 1000));
  protected readonly left = computed(() =>
    daysLeft(this.run.result()?.certificates[0].notAfter ?? 0, Date.now()),
  );
  protected readonly rows = computed(() => {
    const report = this.run.result();
    if (!report) return [];
    const [server] = report.certificates;
    return [
      { label: 'Sujet', value: server.subject },
      { label: 'Émetteur', value: server.issuer },
      { label: 'Noms couverts', value: server.names.join(', ') || 'Aucun' },
      { label: 'Valide du', value: this.date(server.notBefore) },
      { label: 'Au', value: this.date(server.notAfter) },
      { label: 'Protocole', value: `${report.protocol}, ${report.cipher}` },
      { label: 'Clé', value: server.key },
      { label: 'Signature', value: server.signature },
      { label: 'Numéro de série', value: server.serial },
      { label: 'Empreinte SHA-256', value: server.sha256 },
      { label: 'Adresse jointe', value: report.address },
    ];
  });

  protected start(): void {
    const port = this.port();
    if (port === null) return;
    void this.run.start((run) => this.api.inspectTls(run, this.host().trim(), port));
  }
}
