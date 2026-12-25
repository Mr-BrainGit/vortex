import { Component, inject } from '@angular/core';
import type { DnsAnswer } from '../../core/ipc/bindings/DnsAnswer';
import type { DnsKind } from '../../core/ipc/bindings/DnsKind';
import { CoreApi } from '../../core/ipc/core-api';
import type { Choice } from '../../shared/look';
import { Select } from '../../shared/ui/select';
import { milliseconds } from '../../shared/units';
import { Field } from './field';
import { ToolForm } from './tool-form';
import { ToolMemory } from './tool-memory';
import { ToolRun } from './tool-run';

const KINDS: readonly Choice<DnsKind>[] = [
  { value: 'A', label: 'A, adresse IPv4' },
  { value: 'AAAA', label: 'AAAA, adresse IPv6' },
  { value: 'CNAME', label: 'CNAME, alias' },
  { value: 'MX', label: 'MX, courrier' },
  { value: 'NS', label: 'NS, serveurs de noms' },
  { value: 'TXT', label: 'TXT, texte' },
  { value: 'SOA', label: 'SOA, zone' },
  { value: 'SRV', label: 'SRV, service' },
  { value: 'CAA', label: 'CAA, autorités de certification' },
  { value: 'PTR', label: 'PTR, nom d’une adresse' },
];

@Component({
  selector: 'app-dns-tool',
  imports: [Field, Select, ToolForm],
  host: { class: 'flex flex-col gap-4' },
  template: `
    <app-tool-form
      primary="Chercher"
      [busy]="run.busy()"
      [blocked]="!name().trim()"
      [failure]="run.failure()"
      (started)="start()"
      (stopped)="run.stop()"
    >
      <app-field
        class="w-60"
        [label]="kind() === 'PTR' ? 'Adresse IP' : 'Nom'"
        [placeholder]="kind() === 'PTR' ? '192.0.2.1' : 'exemple.fr'"
        [(value)]="name"
      />
      <div class="flex flex-col gap-1">
        <label for="dns-kind" class="text-xs text-muted">Type</label>
        <div class="form-row min-h-0! border-0!">
          <app-select
            fieldId="dns-kind"
            [choices]="kinds"
            [value]="kind()"
            (picked)="kind.set($event ?? 'A')"
          />
        </div>
      </div>
      <app-field
        class="w-44"
        label="Serveur (facultatif)"
        placeholder="celui du système"
        [(value)]="server"
      />
    </app-tool-form>
    <div aria-live="polite">
      @if (run.result(); as answer) {
        @if (answer.records.length) {
          <table class="w-full table-fixed border-collapse text-left">
            <thead class="text-xs text-muted">
              <tr class="border-b border-line">
                <th scope="col" class="w-[30%] px-2 py-1.5 font-normal">Nom</th>
                <th scope="col" class="w-16 px-2 py-1.5 font-normal">Type</th>
                <th scope="col" class="px-2 py-1.5 font-normal">Valeur</th>
                <th scope="col" class="w-24 px-2 py-1.5 text-right font-normal">Durée</th>
              </tr>
            </thead>
            <tbody class="font-mono text-xs">
              @for (record of answer.records; track $index) {
                <tr class="border-b border-line align-top">
                  <td class="selectable px-2 py-1.5 break-all">{{ record.name }}</td>
                  <td class="px-2 py-1.5">{{ record.kind }}</td>
                  <td class="selectable px-2 py-1.5 break-all">{{ record.value }}</td>
                  <td class="px-2 py-1.5 text-right tabular-nums">{{ record.ttl }} s</td>
                </tr>
              }
            </tbody>
          </table>
        } @else {
          <p>
            {{
              answer.exists
                ? 'Ce nom existe, mais n’a aucun enregistrement de ce type.'
                : 'Ce nom n’existe pas.'
            }}
          </p>
        }
        <p class="form-hint">
          Réponse de {{ answer.servers.join(', ') }} en {{ time(answer.milliseconds) }}.
        </p>
      }
    </div>
  `,
})
export class DnsTool {
  private readonly api = inject(CoreApi);
  private readonly memory = inject(ToolMemory);
  protected readonly kinds = KINDS;
  protected readonly time = milliseconds;
  protected readonly name = this.memory.signal('host', '');
  protected readonly server = this.memory.signal('dns.server', '');
  protected readonly kind = this.memory.signal<DnsKind>('dns.kind', 'A');
  protected readonly run = new ToolRun<DnsAnswer>('dns');

  protected start(): void {
    const server = this.server().trim() || null;
    void this.run.start((run) => this.api.lookupDns(run, this.name().trim(), this.kind(), server));
  }
}
