import {
  Component,
  DestroyRef,
  ElementRef,
  afterRenderEffect,
  inject,
  input,
  output,
  untracked,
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
import { Compartment, EditorState, type Extension } from '@codemirror/state';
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
import { language } from './languages';
import type { TextDocument } from './text-document';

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

/** Éditeur de texte. Ce qui est tapé va dans `document`. */
@Component({
  selector: 'app-code-editor',
  host: { class: 'block overflow-hidden' },
  template: `<div #host class="h-full"></div>`,
})
export class CodeEditor {
  private readonly appearance = inject(Appearance);
  private readonly host = viewChild.required<ElementRef<HTMLElement>>('host');

  readonly document = input.required<TextDocument>();
  readonly label = input.required<string>();
  /** Le langage s'en déduit. */
  readonly path = input('');
  readonly readonly = input(false);
  readonly focused = input(false);
  readonly wrapped = input(false);
  readonly extensions = input<Extension>([]);
  /** Raccourci d'enregistrement du système. */
  readonly saving = output();
  private view: EditorView | null = null;

  constructor() {
    afterRenderEffect(() => {
      const [document, path] = [this.document(), this.path()];
      document.replaced();
      const options: Extension = [
        this.readonly() ? [EditorState.readOnly.of(true)] : [],
        this.wrapped() ? EditorView.lineWrapping : [],
        EditorView.darkTheme.of(this.appearance.theme() === 'dark'),
        this.extensions(),
      ];
      untracked(() => this.show(document, path, options));
    });
    inject(DestroyRef).onDestroy(() => this.view?.destroy());
  }

  private show(document: TextDocument, path: string, options: Extension): void {
    const highlighting = new Compartment();
    const save = () => {
      this.saving.emit();
      return true;
    };
    this.view?.destroy();
    const view = new EditorView({
      parent: this.host().nativeElement,
      state: EditorState.create({
        doc: document.content,
        extensions: [
          // Seul « \n » coupe les lignes : les autres fins de ligne restent intactes et visibles.
          EditorState.lineSeparator.of('\n'),
          EditorState.phrases.of(PHRASES),
          options,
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
            'aria-label': this.label(),
            autocapitalize: 'off',
            autocorrect: 'off',
            spellcheck: 'false',
          }),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) document.edit(update.state.doc);
          }),
          syntaxHighlighting(COLORS),
          THEME,
          highlighting.of([]),
        ],
      }),
    });
    this.view = view;
    if (this.focused()) view.focus();
    // Les couleurs arrivent après le texte. Sans elles, le fichier reste modifiable.
    void language(path, document.content.sliceString(0, 10_000))
      .then((found) => {
        if (this.view === view) view.dispatch({ effects: highlighting.reconfigure(found) });
      })
      .catch(() => undefined);
  }
}
