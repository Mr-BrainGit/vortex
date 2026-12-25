import { Component, computed, inject } from '@angular/core';
import { LucideCircleCheck, LucideTriangleAlert } from '@lucide/angular';
import { CodeEditor } from '../../shared/code/code-editor';
import { TextDocument } from '../../shared/code/text-document';
import { Button } from '../../shared/ui/button';
import { CopyButton } from './copy-button';
import { formatJson, scanJson } from './json';
import { ToolMemory } from './tool-memory';

@Component({
  selector: 'app-json-tool',
  imports: [Button, CodeEditor, CopyButton, LucideCircleCheck, LucideTriangleAlert],
  host: { class: 'flex h-full flex-col gap-3' },
  template: `
    <div class="flex flex-wrap items-center gap-2">
      <button appButton kind="primary" type="button" [disabled]="!valid()" (click)="format(2)">
        Mettre en forme
      </button>
      <button appButton type="button" [disabled]="!valid()" (click)="format(0)">Compacter</button>
      <app-copy-button [text]="document.text" />
      <button appButton type="button" [disabled]="document.empty" (click)="document.load('')">
        Vider
      </button>
      <p role="status" class="ml-2 flex min-w-0 items-center gap-2">
        @if (document.empty) {
          <span class="text-muted">Collez ou écrivez du JSON.</span>
        } @else if (scan().error; as error) {
          <svg lucideTriangleAlert [size]="16" class="shrink-0 text-danger"></svg>
          Ligne {{ error.line }}, colonne {{ error.column }} : {{ error.message }}
        } @else {
          <svg lucideCircleCheck [size]="16" class="shrink-0 text-ok"></svg> JSON valide
        }
      </p>
    </div>
    <app-code-editor
      class="min-h-60 flex-1 rounded-panel border border-line"
      label="JSON"
      path="texte.json"
      [document]="document"
      [focused]="true"
    />
  `,
})
export class JsonTool {
  protected readonly document = inject(ToolMemory).keep('json', () => new TextDocument());
  protected readonly scan = computed(() => scanJson(this.document.text));
  protected readonly valid = computed(() => !this.document.empty && !this.scan().error);

  protected format(indent: number): void {
    this.document.replace(formatJson(this.scan().tokens, indent));
  }
}
