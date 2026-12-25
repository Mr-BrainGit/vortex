import { Component, computed, inject, signal } from '@angular/core';
import type { ScanProgress } from '../../core/ipc/bindings/ScanProgress';
import type { ScanReport } from '../../core/ipc/bindings/ScanReport';
import { CoreApi } from '../../core/ipc/core-api';
import { Native } from '../../core/window/native';
import { Field } from './field';
import { ToolForm } from './tool-form';
import { ToolMemory } from './tool-memory';
import { ToolRun } from './tool-run';

const COMMON =
  '21-23, 25, 53, 80, 110, 143, 443, 445, 465, 587, 993, 995, 1433, 1521, 2375, 2376, 3000, 3306, 3389, 5432, 5672, 5900, 6379, 6443, 8000, 8080, 8443, 9000, 9090, 9200, 11211, 27017';

/** Usage habituel d'un port. Rien ne garantit que c'est bien ce service qui répond. */
const SERVICES: Readonly<Record<number, string>> = {
  21: 'FTP',
  22: 'SSH',
  23: 'Telnet',
  25: 'SMTP',
  53: 'DNS',
  80: 'HTTP',
  110: 'POP3',
  143: 'IMAP',
  443: 'HTTPS',
  445: 'SMB',
  465: 'SMTPS',
  587: 'SMTP',
  993: 'IMAPS',
  995: 'POP3S',
  1433: 'SQL Server',
  1521: 'Oracle',
  2375: 'Docker, sans chiffrement',
  2376: 'Docker',
  3306: 'MySQL, MariaDB',
  3389: 'RDP',
  5432: 'PostgreSQL',
  5672: 'RabbitMQ',
  5900: 'VNC',
  6379: 'Redis',
  6443: 'Kubernetes',
  9200: 'Elasticsearch',
  11211: 'Memcached',
  27017: 'MongoDB',
};

@Component({
  selector: 'app-ports-tool',
  imports: [Field, ToolForm],
  host: { class: 'flex flex-col gap-4' },
  template: `
    <app-tool-form
      primary="Scanner…"
      [busy]="run.busy()"
      [blocked]="!host().trim() || !ports().trim()"
      [failure]="run.failure()"
      (started)="start()"
      (stopped)="run.stop()"
    >
      <app-field class="w-60" label="Hôte" placeholder="192.0.2.10" [(value)]="host" />
      <app-field
        class="min-w-60 flex-1"
        label="Ports"
        placeholder="22, 80, 8000-8100"
        [(value)]="ports"
      />
      <p more class="form-hint mt-0!">
        Une seule machine à la fois, 1024 ports au plus. Ne scannez que des machines qui sont à vous
        ou dont le responsable vous a donné son accord.
      </p>
    </app-tool-form>
    @if (run.busy() && progress(); as step) {
      <div class="flex items-center gap-3">
        <progress
          class="h-1.5 flex-1 accent-accent"
          aria-label="Avancement"
          [value]="step.done"
          [max]="step.total"
        ></progress>
        <span class="text-xs text-muted tabular-nums">{{ step.done }} / {{ step.total }}</span>
      </div>
    }
    @if (open().length) {
      <section aria-labelledby="open-ports">
        <h2 id="open-ports" class="form-title">Ports ouverts</h2>
        <div class="form-group">
          @for (port of open(); track port) {
            <div class="form-row">
              <span class="flex items-center gap-2 font-mono">
                <span class="size-2 rounded-full bg-ok"></span>{{ port }}
              </span>
              <span class="text-muted">{{ services[port] }}</span>
            </div>
          }
        </div>
      </section>
    }
    <p role="status">
      @if (run.result(); as report) {
        {{ report.address }} :
        {{ report.open.length ? report.open.length + ' ouverts' : 'aucun port ouvert' }},
        {{ report.closed }} fermés, {{ report.silent }} sans réponse, sans doute filtrés.
      }
    </p>
  `,
})
export class PortsTool {
  private readonly api = inject(CoreApi);
  private readonly native = inject(Native);
  private readonly memory = inject(ToolMemory);
  protected readonly services = SERVICES;
  protected readonly host = this.memory.signal('host', '');
  protected readonly ports = this.memory.signal('ports.list', COMMON);
  protected readonly run = new ToolRun<ScanReport>('ports');
  protected readonly progress = signal<ScanProgress | null>(null);
  private readonly found = signal<readonly number[]>([]);
  protected readonly open = computed(() => this.run.result()?.open ?? this.found());

  protected async start(): Promise<void> {
    const [host, ports] = [this.host().trim(), this.ports()];
    const authorized = await this.native.confirm(
      `Scanner les ports de « ${host} » ?`,
      'Un scan se voit dans les journaux de la machine visée et peut être interdit par la loi sans accord. En continuant, vous confirmez être autorisé à tester cette machine.',
      'Je suis autorisé, scanner',
    );
    if (!authorized) return;
    this.found.set([]);
    this.progress.set(null);
    await this.run.start((run) =>
      this.api.scanPorts(run, host, ports, authorized, (step) => {
        // Les ports sont testés en parallèle : ils n'arrivent pas dans l'ordre.
        if (step.done >= (this.progress()?.done ?? 0)) this.progress.set(step);
        if (step.open) this.found.update((open) => [...open, step.port].sort((a, b) => a - b));
      }),
    );
  }
}
