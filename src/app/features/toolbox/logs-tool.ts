import { Component, computed, inject, signal } from '@angular/core';
import { RangeSetBuilder, type Extension } from '@codemirror/state';
import {
  Decoration,
  EditorView,
  ViewPlugin,
  lineNumbers,
  type DecorationSet,
  type ViewUpdate,
} from '@codemirror/view';
import { Notices } from '../../core/errors/notices';
import { CoreApi } from '../../core/ipc/core-api';
import { Native } from '../../core/window/native';
import { CodeEditor } from '../../shared/code/code-editor';
import { TextDocument } from '../../shared/code/text-document';
import { Button } from '../../shared/ui/button';
import { matches } from '../../core/search/matches';
import { readLog, repeated, type Level, type LogLine } from './logs';
import { ToolMemory } from './tool-memory';

const LEVELS: readonly { value: Level; label: string; color: string }[] = [
  { value: 'error', label: 'Erreurs', color: 'text-danger' },
  { value: 'warn', label: 'Avertissements', color: 'text-warn' },
  { value: 'info', label: 'Informations', color: 'text-accent-ink' },
  { value: 'debug', label: 'Débogage', color: 'text-personal' },
  { value: 'none', label: 'Sans gravité', color: 'text-muted' },
];
const MARKS = {
  error: Decoration.line({ class: 'text-danger' }),
  warn: Decoration.line({ class: 'text-warn' }),
  debug: Decoration.line({ class: 'text-muted' }),
} as const;

/** Couleurs des lignes visibles, et leur numéro dans le journal complet. */
function display(lines: readonly LogLine[]): Extension {
  const marks = (view: EditorView): DecorationSet => {
    const builder = new RangeSetBuilder<Decoration>();
    for (const { from, to } of view.visibleRanges) {
      for (let at = from; at <= to;) {
        const line = view.state.doc.lineAt(at);
        const level = lines[line.number - 1]?.level;
        if (level === 'error' || level === 'warn' || level === 'debug')
          builder.add(line.from, line.from, MARKS[level]);
        at = line.to + 1;
      }
    }
    return builder.finish();
  };
  return [
    lineNumbers({ formatNumber: (number) => String(lines[number - 1]?.number ?? number) }),
    ViewPlugin.fromClass(
      class {
        decorations: DecorationSet;
        constructor(view: EditorView) {
          this.decorations = marks(view);
        }
        update(update: ViewUpdate) {
          if (update.docChanged || update.viewportChanged) this.decorations = marks(update.view);
        }
      },
      { decorations: (plugin) => plugin.decorations },
    ),
  ];
}

@Component({
  selector: 'app-logs-tool',
  imports: [Button, CodeEditor],
  host: { class: 'flex h-full flex-col gap-3' },
  template: `
    <div class="flex flex-wrap items-center gap-2">
      <button appButton kind="primary" type="button" [disabled]="busy()" (click)="open()">
        Ouvrir un journal…
      </button>
      <button appButton type="button" [disabled]="busy()" (click)="paste()">Coller</button>
      <p role="status" class="ml-1 min-w-0 flex-1 truncate text-muted">
        @if (lines().length) {
          {{ name() }}, {{ shown().length }} lignes sur {{ lines().length }}
        } @else {
          Le journal reste sur cet ordinateur.
        }
      </p>
    </div>
    @if (lines().length) {
      <div class="flex flex-wrap items-center gap-x-4 gap-y-2">
        <input
          #field
          type="search"
          class="form-field w-60"
          aria-label="Filtrer les lignes"
          placeholder="Filtrer les lignes"
          spellcheck="false"
          [value]="query()"
          (input)="query.set(field.value)"
        />
        @for (level of levels; track level.value) {
          <label class="flex items-center gap-1.5">
            <input
              type="checkbox"
              [checked]="!hidden().has(level.value)"
              (change)="toggle(level.value)"
            />
            <span [class]="level.color">{{ level.label }}</span>
            <span class="text-xs text-muted tabular-nums">{{ counts()[level.value] }}</span>
          </label>
        }
      </div>
      <app-code-editor
        class="min-h-60 flex-1 rounded-panel border border-line"
        label="Lignes du journal"
        [document]="document()"
        [readonly]="true"
        [extensions]="extensions()"
      />
      @if (frequent().length) {
        <details class="shrink-0">
          <summary class="form-title mb-0!">Messages les plus fréquents</summary>
          <ol class="form-group m-0 mt-2 max-h-52 list-none overflow-y-auto">
            @for (item of frequent(); track item.text) {
              <li class="form-row justify-start! py-1">
                <span class="w-12 shrink-0 text-right tabular-nums">{{ item.count }} ×</span>
                <span class="selectable min-w-0 truncate font-mono text-xs" [title]="item.text">
                  {{ item.text }}
                </span>
              </li>
            }
          </ol>
        </details>
      }
    }
  `,
})
export class LogsTool {
  private readonly api = inject(CoreApi);
  private readonly memory = inject(ToolMemory);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  protected readonly levels = LEVELS;
  protected readonly busy = signal(false);
  protected readonly name = this.memory.signal('logs.name', '');
  protected readonly lines = this.memory.signal<readonly LogLine[]>('logs.lines', []);
  protected readonly query = this.memory.signal('logs.query', '');
  protected readonly hidden = this.memory.signal<ReadonlySet<Level>>('logs.hidden', new Set());

  protected readonly counts = computed(() => {
    const counts: Record<Level, number> = { error: 0, warn: 0, info: 0, debug: 0, none: 0 };
    for (const { level } of this.lines()) counts[level]++;
    return counts;
  });
  protected readonly shown = computed(() => {
    const [hidden, query] = [this.hidden(), this.query().trim()];
    return this.lines().filter(
      ({ level, text }) => !hidden.has(level) && (!query || matches(text, query)),
    );
  });
  protected readonly document = computed(
    () =>
      new TextDocument(
        this.shown()
          .map(({ text }) => text)
          .join('\n'),
      ),
  );
  protected readonly extensions = computed(() => display(this.shown()));
  protected readonly frequent = computed(() => repeated(this.shown()));

  protected toggle(level: Level): void {
    const hidden = new Set(this.hidden());
    if (!hidden.delete(level)) hidden.add(level);
    this.hidden.set(hidden);
  }

  protected open(): Promise<void> {
    return this.load(async () => {
      const found = await this.api.openDocument();
      return found && { name: found.name, text: found.text };
    });
  }

  protected paste(): Promise<void> {
    return this.load(async () => ({ name: 'Texte collé', text: await this.native.paste() }));
  }

  private async load(read: () => Promise<{ name: string; text: string } | null>): Promise<void> {
    this.busy.set(true);
    try {
      const found = await read();
      if (!found) return;
      this.name.set(found.name);
      this.lines.set(readLog(found.text));
      this.query.set('');
      this.hidden.set(new Set());
    } catch (cause) {
      this.notices.report(cause);
    } finally {
      this.busy.set(false);
    }
  }
}
