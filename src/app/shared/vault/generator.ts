import { Component, computed, inject, output, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { Recipe } from '../../core/ipc/bindings/Recipe';
import { CoreApi } from '../../core/ipc/core-api';
import type { Choice } from '../look';
import { Segmented } from '../ui/segmented';

type Kind = Recipe['kind'];
type PasswordOptions = Omit<Extract<Recipe, { kind: 'password' }>, 'kind'>;

/** Réglages d'un mot de passe ou d'une phrase secrète. Chaque changement en propose un nouveau. */
@Component({
  selector: 'app-generator',
  imports: [Segmented],
  template: `
    <div class="mb-3 flex justify-center win:justify-start">
      <app-segmented
        label="Type"
        [choices]="kinds"
        [value]="kind()"
        (picked)="kind.set($event); generate()"
      />
    </div>
    <div class="form-group">
      @if (kind() === 'password') {
        <div class="form-row">
          <label for="generator-length">Longueur</label>
          <span class="flex items-center gap-3">
            <input
              #length
              id="generator-length"
              type="range"
              min="8"
              max="64"
              class="w-44 accent-accent"
              [value]="password().length"
              (input)="set({ length: length.valueAsNumber })"
            />
            <span class="w-6 text-right tabular-nums">{{ password().length }}</span>
          </span>
        </div>
        @for (option of options; track option.key) {
          <div class="form-row">
            <label [for]="'generator-' + option.key">{{ option.label }}</label>
            <input
              #check
              type="checkbox"
              [id]="'generator-' + option.key"
              [checked]="password()[option.key]"
              (change)="toggle(option.key, check.checked)"
            />
          </div>
        }
      } @else {
        <div class="form-row">
          <label for="generator-words">Nombre de mots</label>
          <span class="flex items-center gap-3">
            <input
              #count
              id="generator-words"
              type="range"
              min="5"
              max="12"
              class="w-44 accent-accent"
              [value]="words()"
              (input)="words.set(count.valueAsNumber); generate()"
            />
            <span class="w-6 text-right tabular-nums">{{ words() }}</span>
          </span>
        </div>
      }
    </div>
  `,
})
export class Generator {
  private readonly api = inject(CoreApi);
  private readonly notices = inject(Notices);
  readonly generated = output<string>();

  protected readonly kinds: readonly Choice<Kind>[] = [
    { value: 'password', label: 'Mot de passe' },
    { value: 'passphrase', label: 'Phrase secrète' },
  ];
  protected readonly options = [
    { key: 'uppercase', label: 'Majuscules' },
    { key: 'digits', label: 'Chiffres' },
    { key: 'symbols', label: 'Symboles' },
    { key: 'lookalikes', label: 'Caractères qui se ressemblent (l, 1, O, 0)' },
  ] as const;
  protected readonly kind = signal<Kind>('password');
  protected readonly words = signal(7);
  protected readonly password = signal<PasswordOptions>({
    length: 20,
    uppercase: true,
    digits: true,
    symbols: true,
    lookalikes: false,
  });
  private readonly recipe = computed<Recipe>(() =>
    this.kind() === 'password'
      ? { kind: 'password', ...this.password() }
      : { kind: 'passphrase', words: this.words() },
  );
  private turn = 0;

  constructor() {
    void this.generate();
  }

  protected toggle(key: keyof PasswordOptions, on: boolean): void {
    this.set({ [key]: on });
  }

  protected set(change: Partial<PasswordOptions>): void {
    this.password.update((options) => ({ ...options, ...change }));
    void this.generate();
  }

  async generate(): Promise<void> {
    const turn = ++this.turn;
    try {
      const text = await this.api.generatePassword(this.recipe());
      if (turn === this.turn) this.generated.emit(text);
    } catch (cause) {
      this.notices.report(AppFailure.from(cause));
    }
  }
}
