import {
  Component,
  ElementRef,
  afterNextRender,
  computed,
  DestroyRef,
  effect,
  inject,
  input,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { LucideChevronDown, LucideChevronUp, LucideX } from '@lucide/angular';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { Unicode11Addon } from '@xterm/addon-unicode11';
import { WebglAddon } from '@xterm/addon-webgl';
import { Terminal } from '@xterm/xterm';
import { Actions } from '../../core/actions/actions';
import { Notices } from '../../core/errors/notices';
import type { AppSettings } from '../../core/ipc/bindings/AppSettings';
import type { Session, TerminalView } from '../../core/sessions/session';
import { Sessions } from '../../core/sessions/sessions';
import { AppStore } from '../../core/state/app.store';
import { Native } from '../../core/window/native';
import { CommandHighlight } from './command-highlight';
import { terminalTheme, tokenColor } from './themes';

const [MIN_FONT, MAX_FONT, DEFAULT_FONT] = [9, 28, 13];
const SCROLL_TIME = 90;
const MATCHES = {
  matchBackground: '#7a5c00',
  activeMatchBackground: '#c47a00',
  matchOverviewRuler: '#c47a00',
  activeMatchColorOverviewRuler: '#ffb224',
};

/** L'écran xterm.js d'une session : affichage, saisie, copier-coller et recherche. */
@Component({
  selector: 'app-terminal-screen',
  imports: [LucideChevronDown, LucideChevronUp, LucideX],
  host: { class: 'relative isolate block min-h-0', '[style.background]': 'background()' },
  template: `
    <!-- xterm.js gère lui-même le clavier et l'accessibilité de son champ de saisie. -->
    <!-- « isolate » : ses calques, dont un transparent en mode accéléré, ne doivent rien recouvrir
         d'autre, sinon ils prennent les clics de ce qui est posé sur le terminal. -->
    <div
      #screen
      class="selectable absolute inset-0 isolate py-1 pl-3.5"
      (contextmenu)="menu($event)"
    ></div>
    @if (searching()) {
      <div
        role="search"
        class="absolute top-1.5 right-4 z-[2] flex items-center gap-1 rounded-panel bg-popover p-1 pl-2.5 shadow-[0_0_0_1px_var(--edge),0_6px_18px_rgb(0_0_0/0.3)]"
      >
        <input
          #field
          aria-label="Rechercher dans le terminal"
          placeholder="Rechercher"
          autocomplete="off"
          spellcheck="false"
          class="w-44 border-0 bg-transparent outline-none"
          (input)="search(1, true)"
          (keydown)="searchKey($event)"
        />
        <span class="min-w-14 text-right text-xs text-muted tabular-nums" aria-live="polite">{{
          found()
        }}</span>
        <button
          type="button"
          class="flex size-6 items-center justify-center rounded-row hover:bg-hover"
          aria-label="Résultat précédent"
          (click)="search(-1)"
        >
          <svg lucideChevronUp [size]="15"></svg>
        </button>
        <button
          type="button"
          class="flex size-6 items-center justify-center rounded-row hover:bg-hover"
          aria-label="Résultat suivant"
          (click)="search(1)"
        >
          <svg lucideChevronDown [size]="15"></svg>
        </button>
        <button
          type="button"
          class="flex size-6 items-center justify-center rounded-row hover:bg-hover"
          aria-label="Fermer la recherche"
          (click)="stopSearch()"
        >
          <svg lucideX [size]="14"></svg>
        </button>
      </div>
    }
  `,
})
export class TerminalScreen implements TerminalView {
  private readonly app = inject(AppStore);
  private readonly native = inject(Native);
  private readonly notices = inject(Notices);
  private readonly actions = inject(Actions);
  private readonly sessions = inject(Sessions);
  private readonly screen = viewChild.required<ElementRef<HTMLElement>>('screen');
  private readonly field = viewChild<ElementRef<HTMLInputElement>>('field');

  readonly session = input.required<Session>();
  /** L'onglet est affiché. */
  readonly visible = input.required<boolean>();
  /** Ce panneau reçoit le clavier. */
  readonly focused = input.required<boolean>();

  /** La marge autour du texte a la couleur du terminal, pas celle de l'application. */
  protected readonly background = computed(() => terminalTheme(this.palette()).background);
  private readonly palette = computed(() => this.app.settings()?.terminalTheme ?? 'vortex');
  protected readonly searching = signal(false);
  protected readonly found = signal('');
  private readonly term = new Terminal({
    allowProposedApi: true,
    cursorBlink: true,
    // Sous macOS, Option sert à composer des caractères comme « | » ou « \\ ».
    macOptionIsMeta: false,
    rightClickSelectsWord: false,
    // Un serveur peut cacher une adresse derrière un texte (OSC 8) : Vortex ne l'ouvre pas.
    linkHandler: { activate: () => undefined },
  });
  private readonly fit = new FitAddon();
  private readonly finder = new SearchAddon();
  private webgl: WebglAddon | null = null;
  private readonly ready = signal(false);
  private placed: { prompt: object; high: boolean } | null = null;

  constructor() {
    const { term } = this;
    term.loadAddon(this.fit);
    term.loadAddon(this.finder);
    term.loadAddon(new Unicode11Addon());
    term.unicode.activeVersion = '11';
    term.attachCustomKeyEventHandler((event) => this.onKey(event));
    const highlight = new CommandHighlight(term, (kind) => tokenColor(this.palette(), kind));
    term.onData((data) => this.session().write(data));
    term.onResize(({ cols, rows }) => this.session().resize({ columns: cols, rows }));
    this.finder.onDidChangeResults(({ resultIndex, resultCount }) =>
      this.found.set(
        resultCount
          ? resultIndex < 0
            ? `${resultCount}`
            : `${resultIndex + 1} sur ${resultCount}`
          : 'Aucun',
      ),
    );

    const observer = new ResizeObserver(() => requestAnimationFrame(() => this.adjust()));
    afterNextRender(() => {
      const host = this.screen().nativeElement;
      this.configure();
      term.open(host);
      // Sans sélection dans la page, WebKit n'activerait pas « Copier » dans le menu Édition.
      host.addEventListener('beforecopy', (event) => event.preventDefault());
      // Avant xterm.js, qui collerait sans rien demander.
      host.addEventListener('paste', (event) => this.onPaste(event), { capture: true });
      observer.observe(host);
      this.adjust();
      this.ready.set(true);
      this.session().attach(this);
    });
    inject(DestroyRef).onDestroy(() => {
      observer.disconnect();
      this.session().detach();
      this.webgl?.dispose();
      highlight.dispose();
      term.dispose();
    });

    effect(() => {
      this.configure();
      if (this.ready()) untracked(() => this.adjust());
    });
    effect(() => {
      const accelerated = this.ready() && this.visible() && this.usesWebgl();
      untracked(() => this.setWebgl(accelerated));
    });
    effect(() => {
      const wanted =
        this.ready() &&
        this.visible() &&
        this.focused() &&
        // Avant la connexion, le texte saisi ici serait perdu sans que rien ne le montre.
        this.session().status() === 'connected';
      if (wanted) untracked(() => requestAnimationFrame(() => this.takeFocus()));
    });
  }

  write(data: Uint8Array | string, done?: () => void): void {
    this.term.write(data, done);
  }

  focus(): void {
    this.term.focus();
  }

  find(): void {
    this.searching.set(true);
    requestAnimationFrame(() => {
      const field = this.field()?.nativeElement;
      if (!field) return;
      const selected = this.term.getSelection();
      if (selected && !selected.includes('\n')) field.value = selected;
      field.focus();
      field.select();
      if (field.value) this.search(1, true);
    });
  }

  /** Le curseur est dans la moitié haute. `prompt` : à calculer une fois par question. */
  cursorIsHigh(prompt: object): boolean {
    if (this.placed?.prompt !== prompt) {
      this.placed = { prompt, high: this.term.buffer.active.cursorY < this.term.rows / 2 };
    }
    return this.placed.high;
  }

  clear(): void {
    this.term.clear();
  }

  text(): string {
    const buffer = this.term.buffer.normal;
    const lines: string[] = [];
    for (let i = 0; i < buffer.length; i++) {
      const line = buffer.getLine(i);
      if (!line) continue;
      const next = buffer.getLine(i + 1);
      // Une ligne qui continue sur la suivante garde ses espaces de fin.
      const text = line.translateToString(!next?.isWrapped);
      if (line.isWrapped && lines.length) lines[lines.length - 1] += text;
      else lines.push(text);
    }
    return `${lines.join('\n').trimEnd()}\n`;
  }

  protected search(step: 1 | -1, incremental = false): void {
    const query = this.field()?.nativeElement.value ?? '';
    if (!query) {
      this.finder.clearDecorations();
      this.found.set('');
      return;
    }
    // L'interface commence par le plus récent : « suivant » remonte à partir du bas la première fois.
    const options = { incremental, decorations: MATCHES };
    if (step > 0) this.finder.findNext(query, options);
    else this.finder.findPrevious(query, options);
  }

  protected searchKey(event: KeyboardEvent): void {
    if (event.key === 'Enter') this.search(event.shiftKey ? -1 : 1);
    else if (event.key === 'Escape') this.stopSearch();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  protected stopSearch(): void {
    this.finder.clearDecorations();
    this.searching.set(false);
    this.found.set('');
    this.term.focus();
  }

  private onPaste(event: ClipboardEvent): void {
    event.preventDefault();
    event.stopPropagation();
    void this.paste(event.clipboardData?.getData('text/plain') ?? '');
  }

  protected menu(event: MouseEvent): void {
    event.stopPropagation();
    const mac = this.app.isMac();
    const keys = (key: string) => (mac ? `Cmd+${key}` : `Ctrl+Shift+${key}`);
    const run = (id: string) => () => this.actions.run(id);
    this.native
      .contextMenu(event, [
        {
          label: 'Copier',
          keys: keys('C'),
          disabled: !this.term.hasSelection(),
          run: () => this.copy(),
        },
        { label: 'Coller', keys: keys('V'), run: () => void this.pasteFromSystem() },
        { label: 'Tout sélectionner', run: () => this.term.selectAll() },
        'separator',
        { label: 'Rechercher…', keys: keys('F'), run: run('find') },
        { label: 'Effacer l’écran', run: run('clear') },
        { label: 'Exporter la sortie…', run: run('export-output') },
        'separator',
        { label: 'Diviser à droite', run: run('split-right') },
        { label: 'Diviser en bas', run: run('split-down') },
        'separator',
        { label: 'Fermer la session', run: run('close-pane') },
      ])
      .catch((cause: unknown) => this.notices.report(cause));
  }

  /** `false` laisse la touche à Vortex au lieu de l'envoyer au serveur. */
  private onKey(event: KeyboardEvent): boolean {
    const mac = this.app.isMac();
    if (event.key === 'Tab' && event.ctrlKey) return false;
    const command = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (!command || event.altKey) return !(mac && event.metaKey);
    const zoom = { '+': 1, '=': 1, '-': -1, '0': 0 }[event.key];
    if (zoom !== undefined) {
      if (event.type === 'keydown') this.zoom(zoom);
      event.preventDefault();
      return false;
    }
    if (mac) {
      if (event.type === 'keydown' && event.code === 'KeyC' && this.term.hasSelection()) {
        event.preventDefault();
        this.copy();
      }
      return false;
    }
    if (!event.shiftKey) return true;
    if (event.type === 'keydown' && event.key.toLowerCase() === 'c') {
      event.preventDefault();
      this.copy();
    } else if (event.type === 'keydown' && event.key.toLowerCase() === 'v') {
      event.preventDefault();
      void this.pasteFromSystem();
    }
    return false;
  }

  private copy(): void {
    const text = this.term.getSelection();
    if (text) this.native.copy(text).catch((cause: unknown) => this.notices.report(cause));
  }

  private async pasteFromSystem(): Promise<void> {
    // Un presse-papiers sans texte est signalé par une erreur.
    await this.paste(await this.native.paste().catch(() => ''));
  }

  /**
   * Un programme qui reconnaît le collage le reçoit en bloc. Sinon, chaque ligne s'exécuterait
   * aussitôt : elles sont montrées avant.
   */
  private async paste(raw: string): Promise<void> {
    // Un texte copié ailleurs ne doit pas pouvoir simuler la fin du collage.
    const text = raw.replaceAll('\x1b', '');
    const lines = text.trimEnd().split(/\r\n|\r|\n/);
    const runs = /[\r\n]/.test(text) && !this.term.modes.bracketedPasteMode;
    if (runs) {
      const preview = lines.slice(0, 8).map((line) => line.slice(0, 100));
      if (lines.length > 8) preview.push(`… et ${lines.length - 8} autres lignes`);
      const agreed = await this.native.confirm(
        lines.length > 1 ? `Coller ${lines.length} lignes ?` : 'Coller et exécuter cette ligne ?',
        `Le serveur les exécutera dès le collage.\n\n${preview.join('\n')}`,
        'Coller',
      );
      if (!agreed) return;
    }
    if (text) this.term.paste(text);
    this.term.focus();
  }

  private zoom(step: number): void {
    const current = this.app.settings()?.terminalFontSize ?? DEFAULT_FONT;
    const size = step ? Math.min(MAX_FONT, Math.max(MIN_FONT, current + step)) : DEFAULT_FONT;
    if (size !== current) void this.app.updateSettings({ terminalFontSize: size });
  }

  private configure(): void {
    const settings = this.app.settings();
    if (!settings) return;
    const css = getComputedStyle(document.documentElement);
    const system = css.getPropertyValue('--mono').trim();
    Object.assign(this.term.options, {
      fontFamily: settings.terminalFont ? `"${settings.terminalFont}", ${system}` : system,
      fontSize: settings.terminalFontSize,
      scrollback: settings.terminalScrollback,
      // Un cran de molette fait glisser le texte au lieu de le faire sauter.
      smoothScrollDuration: matchMedia('(prefers-reduced-motion: reduce)').matches
        ? 0
        : SCROLL_TIME,
      theme: terminalTheme(settings.terminalTheme),
      // Les palettes publiées gardent leurs couleurs exactes.
      minimumContrastRatio: settings.terminalTheme === 'vortex' ? 4.5 : 1,
    });
  }

  private usesWebgl(): boolean {
    const renderer: AppSettings['terminalRenderer'] =
      this.app.settings()?.terminalRenderer ?? 'auto';
    return renderer === 'webgl' || (renderer === 'auto' && this.app.platform() !== 'linux');
  }

  /** Le nombre de surfaces WebGL est limité : seuls les panneaux affichés en ont une. */
  private setWebgl(on: boolean): void {
    if (on === (this.webgl !== null)) return;
    if (!on) {
      this.webgl?.dispose();
      this.webgl = null;
      return;
    }
    const addon = new WebglAddon();
    try {
      addon.onContextLoss(() => {
        addon.dispose();
        if (this.webgl === addon) this.webgl = null;
      });
      this.term.loadAddon(addon);
      this.webgl = addon;
    } catch {
      // Sans WebGL, xterm.js dessine avec le navigateur.
      addon.dispose();
    }
  }

  private adjust(): void {
    if (!this.visible() || !this.screen().nativeElement.clientHeight) return;
    this.fit.fit();
  }

  private takeFocus(): void {
    // Un champ de saisie ouvert par-dessus garde le clavier.
    const active = document.activeElement;
    const elsewhere = active?.closest('dialog, [role=search], [data-keep-focus]');
    if (!elsewhere && this.sessions.visible()) this.term.focus();
  }
}
