import { Component, computed, inject } from '@angular/core';
import type { ProbeOutcome } from '../../core/ipc/bindings/ProbeOutcome';
import type { TcpReport } from '../../core/ipc/bindings/TcpReport';
import { CoreApi } from '../../core/ipc/core-api';
import { milliseconds } from '../../shared/units';
import { Field, portOf } from './field';
import { ToolForm } from './tool-form';
import { ToolMemory } from './tool-memory';
import { ToolRun } from './tool-run';

const OUTCOMES: Readonly<Record<ProbeOutcome, string>> = {
  reachable: 'Le port est ouvert',
  refused: 'La machine répond, mais refuse ce port',
  timed_out: 'Aucune réponse : un pare-feu bloque peut-être ce port',
  unreachable: 'Machine injoignable depuis ce réseau',
  name_not_found: 'Ce nom n’existe pas',
};

@Component({
  selector: 'app-tcp-tool',
  imports: [Field, ToolForm],
  host: { class: 'flex flex-col gap-4' },
  template: `
    <app-tool-form
      primary="Tester"
      [busy]="run.busy()"
      [blocked]="!host().trim() || port() === null"
      [failure]="run.failure()"
      (started)="start()"
      (stopped)="run.stop()"
    >
      <app-field class="w-64" label="Hôte" placeholder="exemple.fr" [(value)]="host" />
      <app-field class="w-24" label="Port" placeholder="443" [(value)]="typed" />
      <app-field
        class="w-64"
        label="Texte à envoyer (facultatif)"
        placeholder="PING"
        [(value)]="text"
      />
    </app-tool-form>
    <div aria-live="polite" class="flex flex-col gap-4">
      @if (run.result(); as report) {
        <div class="form-group">
          @for (attempt of report.attempts; track attempt.address) {
            <div class="form-row">
              <span class="flex items-center gap-2">
                <span
                  class="size-2 shrink-0 rounded-full"
                  [class]="attempt.outcome === 'reachable' ? 'bg-ok' : 'bg-danger'"
                ></span>
                {{ outcomes[attempt.outcome] }}
              </span>
              <span class="selectable font-mono text-xs text-muted">
                {{ attempt.address }}, {{ time(attempt.milliseconds) }}
              </span>
            </div>
          }
        </div>
        @if (report.reply !== null) {
          <section aria-labelledby="tcp-reply">
            <h2 id="tcp-reply" class="form-title">Réponse du service</h2>
            @if (report.reply) {
              <pre class="output">{{ report.reply }}</pre>
            } @else {
              <p class="text-muted">
                Rien reçu. Beaucoup de services attendent que le client parle en premier.
              </p>
            }
          </section>
        }
      }
    </div>
  `,
})
export class TcpTool {
  private readonly api = inject(CoreApi);
  private readonly memory = inject(ToolMemory);
  protected readonly outcomes = OUTCOMES;
  protected readonly time = milliseconds;
  protected readonly host = this.memory.signal('host', '');
  protected readonly typed = this.memory.signal('tcp.port', '');
  protected readonly text = this.memory.signal('tcp.text', '');
  protected readonly port = computed(() => portOf(this.typed()));
  protected readonly run = new ToolRun<TcpReport>('tcp');

  protected start(): void {
    const [host, port, text] = [this.host().trim(), this.port(), this.text()];
    if (port === null) return;
    void this.run.start((run) => this.api.testTcp(run, host, port, text ? `${text}\r\n` : null));
  }
}
