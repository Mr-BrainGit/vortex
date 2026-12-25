import { Component, computed, inject, signal } from '@angular/core';
import { Notices } from '../../core/errors/notices';
import { CoreApi } from '../../core/ipc/core-api';
import { Native } from '../../core/window/native';
import { CodeEditor } from '../../shared/code/code-editor';
import { TextDocument } from '../../shared/code/text-document';
import { Button } from '../../shared/ui/button';
import { ToolMemory } from './tool-memory';

@Component({
  selector: 'app-text-tool',
  imports: [Button, CodeEditor],
  host: { class: 'flex h-full flex-col gap-3' },
  template: `
    <div class="flex flex-wrap items-center gap-2">
      <button appButton type="button" [disabled]="busy()" (click)="create()">Nouveau</button>
      <button appButton type="button" [disabled]="busy()" (click)="open()">Ouvrir…</button>
      <button
        appButton
        kind="primary"
        type="button"
        [disabled]="busy() || (!document.dirty && !!file())"
        (click)="save(false)"
      >
        Enregistrer
      </button>
      <button appButton type="button" [disabled]="busy()" (click)="save(true)">
        Enregistrer sous…
      </button>
      <p role="status" class="ml-2 min-w-0 flex-1 truncate text-muted" [title]="file()?.path ?? ''">
        {{ file()?.name ?? 'Sans titre' }}{{ document.dirty ? ', modifié' : '' }}
      </p>
    </div>
    <app-code-editor
      class="min-h-60 flex-1 rounded-panel border border-line"
      label="Texte"
      [document]="document"
      [path]="file()?.path ?? ''"
      [focused]="true"
      (saving)="save(false)"
    />
  `,
})
export class TextTool {
  private readonly api = inject(CoreApi);
  private readonly memory = inject(ToolMemory);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  protected readonly document = this.memory.keep('text', () => new TextDocument());
  protected readonly file = this.memory.signal<{
    path: string;
    name: string;
    crlf: boolean;
  } | null>('text.file', null);
  protected readonly busy = signal(false);
  protected readonly name = computed(() => this.file()?.name ?? 'sans-titre.txt');

  protected async create(): Promise<void> {
    if (!(await this.agree())) return;
    this.file.set(null);
    this.document.load('');
  }

  protected async open(): Promise<void> {
    if (this.busy() || !(await this.agree())) return;
    await this.work(async () => {
      const found = await this.api.openDocument();
      if (!found) return;
      this.file.set({ path: found.path, name: found.name, crlf: found.crlf });
      this.document.load(found.text);
    });
  }

  protected async save(elsewhere: boolean): Promise<void> {
    if (this.busy()) return;
    await this.work(async () => {
      const file = this.file();
      const { content, text } = this.document;
      const path = elsewhere ? null : (file?.path ?? null);
      const saved = await this.api.saveDocument(path, this.name(), text, file?.crlf ?? false);
      if (!saved) return;
      this.document.markSaved(content);
      const name = saved.split(/[/\\]/).at(-1) ?? saved;
      this.file.set({ path: saved, name, crlf: file?.crlf ?? false });
    });
  }

  private async work(run: () => Promise<void>): Promise<void> {
    this.busy.set(true);
    try {
      await run();
    } catch (cause) {
      this.notices.report(cause);
    } finally {
      this.busy.set(false);
    }
  }

  private async agree(): Promise<boolean> {
    return (
      !this.document.dirty ||
      this.native.confirm(
        `Abandonner les modifications de « ${this.name()} » ?`,
        'Elles ne sont pas enregistrées et seront perdues.',
        'Abandonner',
      )
    );
  }
}
