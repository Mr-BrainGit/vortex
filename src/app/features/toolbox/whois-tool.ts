import { Component, computed, inject } from '@angular/core';
import type { WhoisAnswer } from '../../core/ipc/bindings/WhoisAnswer';
import { CoreApi } from '../../core/ipc/core-api';
import { Field } from './field';
import { ToolForm } from './tool-form';
import { ToolMemory } from './tool-memory';
import { ToolRun } from './tool-run';

@Component({
  selector: 'app-whois-tool',
  imports: [Field, ToolForm],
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
        class="w-72"
        label="Domaine ou adresse IP"
        placeholder="exemple.fr"
        [(value)]="name"
      />
    </app-tool-form>
    <div aria-live="polite" class="flex flex-col gap-4">
      @for (answer of answers(); track answer.server) {
        <section [attr.aria-label]="'Réponse de ' + answer.server">
          <h2 class="form-title">
            Réponse de <span class="font-mono text-[0.92em]">{{ answer.server }}</span>
          </h2>
          <pre class="output max-h-[60vh]">{{ answer.text }}</pre>
        </section>
      }
    </div>
    <p class="form-hint">
      Le protocole whois n’est pas chiffré : votre recherche circule en clair sur le réseau.
    </p>
  `,
})
export class WhoisTool {
  private readonly api = inject(CoreApi);
  protected readonly name = inject(ToolMemory).signal('host', '');
  protected readonly run = new ToolRun<WhoisAnswer[]>('whois');

  /** La dernière réponse est la plus précise : elle passe devant. */
  protected readonly answers = computed(() => [...(this.run.result() ?? [])].reverse());

  protected start(): void {
    void this.run.start((run) => this.api.lookupWhois(run, this.name().trim()));
  }
}
