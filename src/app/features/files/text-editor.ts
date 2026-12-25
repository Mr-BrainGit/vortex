import { Component, afterNextRender, computed, inject, input, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { TextVersion } from '../../core/ipc/bindings/TextVersion';
import { CoreApi } from '../../core/ipc/core-api';
import type { Pane } from '../../core/sessions/sessions';
import { Native } from '../../core/window/native';
import { CodeEditor } from '../../shared/code/code-editor';
import { TextDocument } from '../../shared/code/text-document';
import { Failure } from '../../shared/ui/failure';
import { Sheet } from '../../shared/ui/sheet';

/** Fichier texte d'un serveur. Une modification faite par quelqu'un d'autre n'est jamais écrasée sans question. */
@Component({
  selector: 'app-text-editor',
  imports: [CodeEditor, Failure, Sheet],
  template: `
    <app-sheet
      [heading]="name() + (dirty() ? ' (modifié)' : '')"
      [width]="1000"
      [busy]="busy()"
      [blocked]="!dirty()"
      [dirty]="dirty()"
      [failure]="failure()"
      (submitted)="save(true)"
      (closed)="closed.emit()"
    >
      <p class="selectable mb-2 truncate font-mono text-xs text-muted">
        {{ pane().server().connection.name }}:{{ path() }}
      </p>
      @if (unreadable(); as failure) {
        <app-failure [failure]="failure" (retry)="load()" />
      } @else {
        <div
          class="h-[min(62vh,760px)] rounded-panel border border-line bg-field"
          [attr.aria-busy]="!document()"
        >
          @if (document(); as document) {
            <app-code-editor
              class="h-full rounded-panel"
              [document]="document"
              [label]="'Contenu de ' + name()"
              [path]="path()"
              [focused]="true"
              (saving)="save(false)"
            />
          }
        </div>
      }
    </app-sheet>
  `,
})
export class TextEditor {
  private readonly api = inject(CoreApi);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);

  readonly pane = input.required<Pane>();
  readonly path = input.required<string>();
  readonly saved = input.required<() => void>();
  readonly closed = output();

  protected readonly name = computed(() => this.path().split('/').at(-1) ?? '');
  protected readonly document = signal<TextDocument | null>(null);
  protected readonly dirty = computed(() => this.document()?.dirty ?? false);
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly unreadable = signal<AppFailure | null>(null);
  private crlf = false;
  private version: TextVersion | null = null;

  constructor() {
    afterNextRender(() => void this.load());
  }

  protected async load(): Promise<void> {
    this.unreadable.set(null);
    try {
      const file = await this.api.readText(this.pane().session.handle, this.path());
      this.version = file.version;
      this.crlf = file.crlf;
      this.document.set(new TextDocument(file.text));
    } catch (cause) {
      this.unreadable.set(AppFailure.from(cause));
    }
  }

  protected async save(close: boolean, force = false): Promise<void> {
    const document = this.document();
    if (!document?.dirty || this.busy()) return;
    this.busy.set(true);
    this.failure.set(null);
    try {
      const { handle } = this.pane().session;
      const expected = force ? null : this.version;
      const { content, text } = document;
      this.version = await this.api.writeText(handle, this.path(), text, this.crlf, expected);
      document.markSaved(content);
      this.saved()();
      if (close) {
        this.notices.inform(`« ${this.name()} » est enregistré sur le serveur.`);
        this.closed.emit();
      }
    } catch (cause) {
      const failure = AppFailure.from(cause);
      if (failure.code === 'file_conflict') void this.overwrite(failure.message, close);
      else this.failure.set(failure);
    } finally {
      this.busy.set(false);
    }
  }

  private async overwrite(message: string, close: boolean): Promise<void> {
    const confirmed = await this.native.confirm(
      'Remplacer la version du serveur ?',
      `${message} Vos modifications remplaceraient les siennes.`,
      'Remplacer',
    );
    if (confirmed) await this.save(close, true);
  }
}
