import {
  Component,
  ElementRef,
  afterNextRender,
  computed,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { CoreApi } from '../../core/ipc/core-api';
import { VaultStore } from '../../core/state/vault.store';
import { Button } from '../ui/button';

const MIN_PASSWORD = 12;

/** Crée ou déverrouille le coffre, là où il est nécessaire. Ce qui est saisi part vers Rust, puis s'efface. */
@Component({
  selector: 'app-vault-gate',
  imports: [Button],
  // Un groupe et non un formulaire : il s'insère dans ceux des feuilles et des questions.
  host: {
    role: 'group',
    '[attr.aria-label]': 'heading()',
    class: 'flex flex-col gap-3 text-left',
    '(keydown.enter)': 'enter($event)',
  },
  template: `
    <h2 class="font-bold">{{ heading() }}</h2>
    <p class="-mt-2 text-muted">{{ reason() || text() }}</p>
    @if (mode() === 'recover') {
      <label class="flex flex-col gap-1">
        Clé de secours
        <input
          #recovery
          class="form-field w-full font-mono"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          placeholder="ABCD-EFGH-…"
          [value]="code()"
          (input)="code.set(recovery.value)"
        />
      </label>
    }
    <label class="flex flex-col gap-1">
      {{ mode() === 'recover' ? 'Nouveau mot de passe maître' : 'Mot de passe maître' }}
      <input
        #first
        class="form-field w-full font-mono"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        [type]="shown() ? 'text' : 'password'"
        [value]="password()"
        (input)="password.set(first.value); failure.set(null)"
      />
    </label>
    @if (mode() !== 'unlock') {
      <label class="flex flex-col gap-1">
        Confirmation
        <input
          #second
          class="form-field w-full font-mono"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          [type]="shown() ? 'text' : 'password'"
          [value]="again()"
          (input)="again.set(second.value)"
        />
      </label>
      <p class="text-xs text-muted">
        {{ hint() }}
      </p>
    }
    @if (failure(); as failure) {
      <p role="alert" class="text-danger">{{ failure.message }} {{ failure.action }}</p>
    }
    <div class="flex flex-wrap items-center justify-end gap-2">
      @if (mode() === 'unlock') {
        @if (vault.status()?.recovery) {
          <button type="button" class="mr-auto text-accent-ink" (click)="go('recover')">
            Mot de passe oublié ?
          </button>
        }
      } @else {
        <button appButton type="button" class="mr-auto" [disabled]="busy()" (click)="suggest()">
          Proposer une phrase
        </button>
      }
      <ng-content />
      <button
        appButton
        kind="primary"
        type="button"
        [disabled]="blocked() || busy()"
        (click)="submit()"
      >
        {{ busy() ? 'Un instant…' : mode() === 'create' ? 'Créer le coffre' : 'Déverrouiller' }}
      </button>
    </div>
  `,
})
export class VaultGate {
  protected readonly vault = inject(VaultStore);
  private readonly api = inject(CoreApi);
  private readonly field = viewChild.required<ElementRef<HTMLInputElement>>('first');

  /** Pourquoi le coffre est demandé ici. */
  readonly reason = input('');
  readonly focused = input(true);
  readonly opened = output();

  private readonly recovering = signal(false);
  protected readonly mode = computed(() =>
    !this.vault.exists() ? 'create' : this.recovering() ? 'recover' : 'unlock',
  );
  protected readonly password = signal('');
  protected readonly again = signal('');
  protected readonly code = signal('');
  protected readonly shown = signal(false);
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  protected readonly heading = computed(
    () =>
      ({
        create: 'Créer votre coffre',
        unlock: 'Coffre verrouillé',
        recover: 'Mot de passe maître oublié',
      })[this.mode()],
  );
  protected readonly text = computed(
    () =>
      ({
        create:
          'Un seul mot de passe à retenir protège tous les autres. Vortex ne le garde nulle part : sans lui, personne ne peut ouvrir le coffre.',
        unlock: 'Saisissez votre mot de passe maître.',
        recover:
          'La clé de secours ouvre le coffre et vous laisse choisir un nouveau mot de passe.',
      })[this.mode()],
  );
  protected readonly hint = computed(() => {
    const length = [...this.password()].length;
    if (length && length < MIN_PASSWORD)
      return `Encore ${MIN_PASSWORD - length} caractères au moins.`;
    if (this.again() && this.again() !== this.password()) return 'Les deux saisies diffèrent.';
    return `${MIN_PASSWORD} caractères au moins. Plusieurs mots se retiennent mieux qu’un seul compliqué.`;
  });
  protected readonly blocked = computed(() => {
    if (this.mode() === 'unlock') return !this.password();
    if (this.mode() === 'recover' && !this.code().trim()) return true;
    return [...this.password()].length < MIN_PASSWORD || this.again() !== this.password();
  });

  constructor() {
    afterNextRender(() => {
      if (this.focused()) this.field().nativeElement.focus();
    });
  }

  protected go(mode: 'recover'): void {
    this.recovering.set(mode === 'recover');
    this.password.set('');
    this.failure.set(null);
  }

  protected async suggest(): Promise<void> {
    try {
      const phrase = await this.api.generatePassword({ kind: 'passphrase', words: 7 });
      this.password.set(phrase);
      this.again.set(phrase);
      // Elle doit être lue pour être notée ou retenue.
      this.shown.set(true);
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
    }
  }

  protected enter(event: Event): void {
    if (!(event.target instanceof HTMLInputElement)) return;
    event.preventDefault();
    event.stopPropagation();
    if (!this.blocked() && !this.busy()) void this.submit();
  }

  protected async submit(): Promise<void> {
    const [mode, password, code] = [this.mode(), this.password(), this.code()];
    this.busy.set(true);
    this.failure.set(null);
    try {
      await this.vault.apply((api) =>
        mode === 'create'
          ? api.createVault(password)
          : mode === 'recover'
            ? api.recoverVault(code, password)
            : api.unlockVault(password),
      );
      this.again.set('');
      this.code.set('');
      this.password.set('');
      this.opened.emit();
    } catch (cause) {
      this.failure.set(AppFailure.from(cause));
      if (mode === 'unlock') {
        this.password.set('');
        this.field().nativeElement.focus();
      }
    } finally {
      this.busy.set(false);
    }
  }
}
