import {
  Component,
  DestroyRef,
  ElementRef,
  afterNextRender,
  computed,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import {
  HighlightStyle,
  bracketMatching,
  indentOnInput,
  syntaxHighlighting,
} from '@codemirror/language';
import { highlightSelectionMatches, searchKeymap } from '@codemirror/search';
import { Compartment, EditorState } from '@codemirror/state';
import {
  EditorView,
  drawSelection,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
} from '@codemirror/view';
import { tags } from '@lezer/highlight';
import { Appearance } from '../../core/appearance/appearance';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { TextVersion } from '../../core/ipc/bindings/TextVersion';
import { CoreApi } from '../../core/ipc/core-api';
import type { Pane } from '../../core/sessions/sessions';
import { Native } from '../../core/window/native';
import { Failure } from '../../shared/ui/failure';
import { Sheet } from '../../shared/ui/sheet';
import { language } from './languages';

const PHRASES = {
  Find: 'Rechercher',
  Replace: 'Remplacer',
  next: 'suivant',
  previous: 'précédent',
  all: 'tout',
  'match case': 'respecter la casse',
  regexp: 'expression régulière',
  'by word': 'mot entier',
  replace: 'remplacer',
  'replace all': 'tout remplacer',
  close: 'fermer',
};

const THEME = EditorView.theme({
  '&': { height: '100%', backgroundColor: 'var(--field)', color: 'var(--ink)' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--mono)', fontSize: '12.5px', lineHeight: '1.5' },
  '.cm-content': { caretColor: 'var(--accent-ink)' },
  '.cm-cursor': { borderLeftColor: 'var(--accent-ink)', borderLeftWidth: '2px' },
  '.cm-gutters': {
    backgroundColor: 'var(--field)',
    color: 'var(--muted)',
    borderRight: '1px solid var(--line)',
  },
  '.cm-activeLine, .cm-activeLineGutter': { backgroundColor: 'var(--hover)' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground':
    { backgroundColor: 'color-mix(in srgb, var(--accent) 30%, transparent)' },
  '.cm-panels': { backgroundColor: 'var(--popover)', color: 'var(--ink)' },
  '.cm-panels.cm-panels-bottom': { borderTop: '1px solid var(--line)' },
  '.cm-textfield': { border: '1px solid var(--line)', backgroundColor: 'var(--field)' },
  '.cm-button': {
    border: '1px solid var(--line)',
    backgroundImage: 'none',
    backgroundColor: 'var(--control)',
  },
});

const COLORS = HighlightStyle.define([
  { tag: tags.comment, color: 'var(--muted)', fontStyle: 'italic' },
  { tag: [tags.keyword, tags.definitionKeyword, tags.modifier], color: 'var(--personal)' },
  { tag: [tags.string, tags.special(tags.string)], color: 'var(--ok)' },
  { tag: [tags.number, tags.bool, tags.atom], color: 'var(--warn)' },
  {
    tag: [tags.propertyName, tags.attributeName, tags.definition(tags.variableName)],
    color: 'var(--accent-ink)',
  },
  { tag: [tags.tagName, tags.standard(tags.name), tags.meta], color: 'var(--dev)' },
  { tag: tags.invalid, color: 'var(--danger)' },
]);

/** Fichier texte d'un serveur. Une modification faite par quelqu'un d'autre n'est jamais écrasée sans question. */
@Component({
  selector: 'app-text-editor',
  imports: [Failure, Sheet],
  template: `
    <app-sheet
      [heading]="name() + (dirty() ? ' (modifié)' : '')"
      [width]="1000"
      [busy]="busy()"
      [blocked]="!ready() || !dirty()"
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
      }
      <div
        #host
        class="h-[min(62vh,760px)] overflow-hidden rounded-panel border border-line"
        [class.hidden]="unreadable()"
        [attr.aria-busy]="!ready()"
      ></div>
    </app-sheet>
  `,
})
export class TextEditor {
  private readonly api = inject(CoreApi);
  private readonly appearance = inject(Appearance);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly host = viewChild.required<ElementRef<HTMLElement>>('host');

  readonly pane = input.required<Pane>();
  readonly path = input.required<string>();
  readonly saved = input.required<() => void>();
  readonly closed = output();

  protected readonly name = computed(() => this.path().split('/').at(-1) ?? '');
  protected readonly ready = signal(false);
  protected readonly dirty = signal(false);
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly unreadable = signal<AppFailure | null>(null);
  private view: EditorView | null = null;
  private original = '';
  private crlf = false;
  private version: TextVersion | null = null;

  constructor() {
    afterNextRender(() => void this.load());
    inject(DestroyRef).onDestroy(() => this.view?.destroy());
  }

  protected async load(): Promise<void> {
    this.unreadable.set(null);
    try {
      const file = await this.api.readText(this.pane().session.handle, this.path());
      this.version = file.version;
      this.crlf = file.crlf;
      this.original = file.text;
      this.show(file.text);
      this.ready.set(true);
    } catch (cause) {
      this.unreadable.set(AppFailure.from(cause));
    }
  }

  private show(text: string): void {
    const highlighting = new Compartment();
    const save = () => {
      void this.save(false);
      return true;
    };
    this.view?.destroy();
    this.view = new EditorView({
      parent: this.host().nativeElement,
      state: EditorState.create({
        doc: text,
        extensions: [
          // Seul « \n » coupe les lignes : les autres fins de ligne restent intactes et visibles.
          EditorState.lineSeparator.of('\n'),
          EditorState.phrases.of(PHRASES),
          lineNumbers(),
          history(),
          drawSelection(),
          highlightSpecialChars(),
          highlightActiveLine(),
          highlightActiveLineGutter(),
          highlightSelectionMatches(),
          bracketMatching(),
          indentOnInput(),
          keymap.of([
            { key: 'Mod-s', run: save, preventDefault: true },
            ...searchKeymap,
            ...historyKeymap,
            ...defaultKeymap,
            indentWithTab,
          ]),
          EditorView.contentAttributes.of({
            'aria-label': `Contenu de ${this.name()}`,
            autocapitalize: 'off',
            autocorrect: 'off',
            spellcheck: 'false',
          }),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) this.dirty.set(update.state.doc.toString() !== this.original);
          }),
          EditorView.darkTheme.of(this.appearance.theme() === 'dark'),
          syntaxHighlighting(COLORS),
          THEME,
          highlighting.of([]),
        ],
      }),
    });
    this.view.focus();
    const { view } = this;
    // Les couleurs arrivent après le texte. Sans elles, le fichier reste modifiable.
    void language(this.path(), text)
      .then((found) => view.dispatch({ effects: highlighting.reconfigure(found) }))
      .catch(() => undefined);
  }

  protected async save(close: boolean, force = false): Promise<void> {
    const text = this.view?.state.doc.toString();
    if (text === undefined || this.busy() || !this.dirty()) return;
    this.busy.set(true);
    this.failure.set(null);
    try {
      const { handle } = this.pane().session;
      const expected = force ? null : this.version;
      this.version = await this.api.writeText(handle, this.path(), text, this.crlf, expected);
      this.original = text;
      this.dirty.set(this.view?.state.doc.toString() !== text);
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
