import { Component, inject, input } from '@angular/core';
import type { RouteReport } from '../../core/ipc/bindings/RouteReport';
import { CoreApi } from '../../core/ipc/core-api';
import { Field } from './field';
import { ToolForm } from './tool-form';
import { ToolMemory } from './tool-memory';
import { ToolRun } from './tool-run';

/** Ping et traceroute, par les programmes du système. */
@Component({
  selector: 'app-route-tool',
  imports: [Field, ToolForm],
  host: { class: 'flex flex-col gap-4' },
  template: `
    <app-tool-form
      [primary]="kind() === 'ping' ? 'Envoyer 5 pings' : 'Tracer la route'"
      [busy]="run.busy()"
      [blocked]="!host().trim()"
      [failure]="run.failure()"
      (started)="start()"
      (stopped)="run.stop()"
    >
      <app-field class="w-72" label="Hôte" placeholder="exemple.fr" [(value)]="host" />
    </app-tool-form>
    @if (lines()[kind()]; as text) {
      <pre class="output" role="log" aria-label="Sortie du programme">{{ text }}</pre>
    }
    <p role="status" class="text-muted">
      @if (run.busy()) {
        {{ kind() === 'ping' ? 'En cours…' : 'En cours, une minute au plus…' }}
      } @else if (run.result(); as report) {
        @if (report.answered) {
          {{ report.address }} répond.
        } @else {
          {{ report.address }} n’a pas répondu. Certaines machines ignorent ces paquets par choix.
        }
      }
    </p>
  `,
})
export class RouteTool {
  private readonly api = inject(CoreApi);
  private readonly memory = inject(ToolMemory);
  readonly kind = input.required<'ping' | 'traceroute'>();
  protected readonly host = this.memory.signal('host', '');
  protected readonly lines = this.memory.signal('route.lines', { ping: '', traceroute: '' });
  private readonly runs = {
    ping: new ToolRun<RouteReport>('ping'),
    traceroute: new ToolRun<RouteReport>('traceroute'),
  };

  protected get run(): ToolRun<RouteReport> {
    return this.runs[this.kind()];
  }

  protected start(): void {
    const kind = this.kind();
    this.lines.update((lines) => ({ ...lines, [kind]: '' }));
    void this.run.start((run) => {
      const probe = kind === 'ping' ? ({ kind, count: 5 } as const) : { kind };
      return this.api.traceRoute(run, this.host().trim(), probe, (line) => {
        this.lines.update((lines) => ({ ...lines, [kind]: `${lines[kind]}${line}\n` }));
      });
    });
  }
}
