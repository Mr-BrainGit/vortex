import { Component, computed, inject } from '@angular/core';
import type { HttpResponse } from '../../core/ipc/bindings/HttpResponse';
import { CoreApi } from '../../core/ipc/core-api';
import { CodeEditor } from '../../shared/code/code-editor';
import { TextDocument } from '../../shared/code/text-document';
import type { Choice } from '../../shared/look';
import { Segmented } from '../../shared/ui/segmented';
import { Select } from '../../shared/ui/select';
import { binarySize, milliseconds } from '../../shared/units';
import { CopyButton } from './copy-button';
import { Field } from './field';
import { parseHeaders } from './http-text';
import { formatJson, scanJson } from './json';
import { ToolForm } from './tool-form';
import { ToolMemory } from './tool-memory';
import { ToolRun } from './tool-run';

const METHODS: readonly Choice<string>[] = [
  'GET',
  'POST',
  'PUT',
  'PATCH',
  'DELETE',
  'HEAD',
  'OPTIONS',
].map((value) => ({ value, label: value }));

@Component({
  selector: 'app-http-tool',
  imports: [CodeEditor, CopyButton, Field, Segmented, Select, ToolForm],
  host: { class: 'flex flex-col gap-4' },
  template: `
    <app-tool-form
      primary="Envoyer"
      [busy]="run.busy()"
      [blocked]="!url().trim() || wrongHeader() !== null"
      [failure]="run.failure()"
      (started)="start()"
      (stopped)="run.stop()"
    >
      <div class="flex flex-col gap-1">
        <label for="http-method" class="text-xs text-muted">Méthode</label>
        <div class="form-row min-h-0! border-0!">
          <app-select
            fieldId="http-method"
            [choices]="methods"
            [value]="method()"
            (picked)="method.set($event ?? 'GET')"
          />
        </div>
      </div>
      <app-field
        class="min-w-60 flex-1"
        label="Adresse"
        placeholder="https://api.exemple.fr/v1/etat"
        [(value)]="url"
      />
      <div more class="flex gap-3 max-[1000px]:flex-col">
        <label class="flex flex-1 flex-col gap-1 text-xs text-muted">
          En-têtes, un par ligne
          <textarea
            #heads
            rows="4"
            class="tool-text"
            spellcheck="false"
            autocapitalize="off"
            placeholder="Accept: application/json"
            [value]="headers()"
            [attr.aria-invalid]="wrongHeader() !== null"
            (input)="headers.set(heads.value)"
          ></textarea>
        </label>
        @if (method() !== 'GET' && method() !== 'HEAD') {
          <label class="flex flex-1 flex-col gap-1 text-xs text-muted">
            Corps
            <textarea
              #content
              rows="4"
              class="tool-text"
              spellcheck="false"
              autocapitalize="off"
              [value]="body()"
              (input)="body.set(content.value)"
            ></textarea>
          </label>
        }
      </div>
      <label more class="flex items-center gap-2">
        <input #check type="checkbox" [checked]="follow()" (change)="follow.set(check.checked)" />
        Suivre les redirections
      </label>
      @if (wrongHeader(); as line) {
        <p more role="alert" class="text-danger">
          « {{ line }} » n’est pas un en-tête. Écrivez « Nom: valeur ».
        </p>
      }
    </app-tool-form>
    @if (run.busy()) {
      <p role="status" class="appear-late text-muted">En attente de la réponse…</p>
    }
    @if (run.result(); as response) {
      <section aria-label="Réponse" class="flex flex-col gap-2">
        <div class="flex flex-wrap items-center gap-3">
          <p role="status">
            <strong [class]="tone(response.status)"
              >{{ response.status }} {{ response.reason }}</strong
            >
            <span class="text-muted">
              {{ response.version }}, {{ time(response.milliseconds) }}, {{ size(response.size) }}
            </span>
          </p>
          <span class="flex-1"></span>
          <app-segmented
            label="Partie de la réponse"
            [choices]="parts()"
            [value]="part()"
            (picked)="chosen.set($event)"
          />
          <app-copy-button [text]="shown()" />
        </div>
        @if (response.url !== url().trim()) {
          <p class="selectable truncate font-mono text-xs text-muted">{{ response.url }}</p>
        }
        @if (response.truncated) {
          <p class="text-warn">Réponse coupée : Vortex n’en lit que les 2 premiers Mio.</p>
        }
        @if (response.body === null && part() !== 'headers') {
          <p class="text-muted">Ce contenu n’est pas du texte.</p>
        } @else {
          <app-code-editor
            class="h-[46vh] rounded-panel border border-line"
            label="Réponse"
            [document]="document()"
            [path]="part() === 'pretty' ? 'reponse.json' : ''"
            [readonly]="true"
            [wrapped]="true"
          />
        }
      </section>
    }
  `,
})
export class HttpTool {
  private readonly api = inject(CoreApi);
  private readonly memory = inject(ToolMemory);
  protected readonly methods = METHODS;
  protected readonly time = milliseconds;
  protected readonly size = binarySize;
  protected readonly method = this.memory.signal('http.method', 'GET');
  protected readonly url = this.memory.signal('http.url', '');
  protected readonly headers = this.memory.signal('http.headers', '');
  protected readonly body = this.memory.signal('http.body', '');
  protected readonly follow = this.memory.signal('http.follow', true);
  protected readonly chosen = this.memory.signal<'pretty' | 'raw' | 'headers'>(
    'http.part',
    'pretty',
  );
  protected readonly run = new ToolRun<HttpResponse>('http');

  private readonly parsed = computed(() => parseHeaders(this.headers()));
  protected readonly wrongHeader = computed(() => {
    const parsed = this.parsed();
    return typeof parsed === 'string' ? parsed : null;
  });
  /** Réponse mise en forme, si c'est du JSON. */
  private readonly pretty = computed(() => {
    const body = this.run.result()?.body;
    if (!body || !/^\s*[[{]/.test(body)) return null;
    const { tokens, error } = scanJson(body);
    return error ? null : formatJson(tokens, 2);
  });
  protected readonly parts = computed(() => [
    ...(this.pretty() === null ? [] : [{ value: 'pretty', label: 'Mis en forme' } as const]),
    { value: 'raw', label: 'Brut' } as const,
    { value: 'headers', label: 'En-têtes' } as const,
  ]);
  protected readonly part = computed(() =>
    this.chosen() === 'pretty' && this.pretty() === null ? 'raw' : this.chosen(),
  );
  protected readonly shown = computed(() => {
    const response = this.run.result();
    if (this.part() === 'pretty') return this.pretty() ?? '';
    if (this.part() === 'raw') return response?.body ?? '';
    return (response?.headers ?? []).map(([name, value]) => `${name}: ${value}`).join('\n');
  });
  protected readonly document = computed(() => new TextDocument(this.shown()));

  protected tone(status: number): string {
    return status < 300 ? 'text-ok' : status < 400 ? 'text-warn' : 'text-danger';
  }

  protected start(): void {
    const headers = this.parsed();
    if (typeof headers === 'string') return;
    const method = this.method();
    const body = method === 'GET' || method === 'HEAD' ? null : this.body() || null;
    void this.run.start((run) =>
      this.api.sendHttp(run, {
        method,
        url: this.url().trim(),
        headers,
        body,
        followRedirects: this.follow(),
      }),
    );
  }
}
