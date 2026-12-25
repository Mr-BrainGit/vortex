import {
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  signal,
  untracked,
} from '@angular/core';
import { LucideLock, LucideX } from '@lucide/angular';
import { Actions } from '../../core/actions/actions';
import { AppFailure } from '../../core/errors/app-failure';
import { suggestedSecret } from '../../core/sessions/password-suggestion';
import type { Pane } from '../../core/sessions/sessions';
import { LibraryStore } from '../../core/state/library.store';
import { VaultStore } from '../../core/state/vault.store';
import { Button } from '../../shared/ui/button';
import { Select } from '../../shared/ui/select';
import { VaultGate } from '../../shared/vault/vault-gate';

/**
 * Proposition affichée quand un programme distant attend un mot de passe. Rien ne part sans un clic
 * ou un raccourci : ce programme pourrait imiter `sudo`.
 */
@Component({
  selector: 'app-password-offer',
  imports: [Button, LucideLock, LucideX, Select, VaultGate],
  host: {
    'data-keep-focus': '',
    role: 'region',
    'aria-label': 'Mot de passe du coffre',
    class:
      'block w-[min(400px,calc(100%-24px))] rounded-panel bg-popover p-3 shadow-[0_0_0_1px_var(--edge),0_8px_24px_rgb(0_0_0/0.35)]',
    '(keydown.escape)': 'dismiss()',
  },
  template: `
    <div class="flex items-start gap-2">
      <svg lucideLock [size]="15" class="mt-0.5 shrink-0 text-muted"></svg>
      <p class="min-w-0 flex-1" role="status">{{ title() }}</p>
      <button
        type="button"
        class="flex size-5 shrink-0 items-center justify-center rounded-row text-muted hover:bg-hover"
        aria-label="Ne pas utiliser le coffre"
        (click)="dismiss()"
      >
        <svg lucideX [size]="13"></svg>
      </button>
    </div>
    @if (gate()) {
      <app-vault-gate class="mt-3" (opened)="unlocked()" />
    } @else if (picking()) {
      <div class="mt-3 flex flex-col gap-2.5">
        <div class="form-row min-h-0! border-0! [&_select]:w-full [&_select]:max-w-none">
          <label class="sr-only" for="offer-secret">Secret</label>
          <app-select
            fieldId="offer-secret"
            none="Nouveau mot de passe…"
            [choices]="choices()"
            [value]="chosen()"
            (picked)="chosen.set($event)"
          />
        </div>
        @if (chosen() === null) {
          <input
            #text
            type="password"
            class="form-field w-full font-mono"
            autocomplete="off"
            aria-label="Nouveau mot de passe"
            placeholder="Il sera gardé dans le coffre"
            [value]="typed()"
            (input)="typed.set(text.value)"
            (keydown.enter)="$event.preventDefault(); confirm()"
          />
        }
        <label class="flex items-center gap-2">
          <input
            #keep
            type="checkbox"
            [checked]="remember()"
            (change)="remember.set(keep.checked)"
          />
          Le proposer la prochaine fois sur ce serveur
        </label>
        <div class="flex justify-end">
          <button
            appButton
            kind="primary"
            type="button"
            [disabled]="busy() || (chosen() === null && !typed())"
            (click)="confirm()"
          >
            Envoyer
          </button>
        </div>
      </div>
    } @else {
      <div class="mt-2.5 flex flex-wrap justify-end gap-2">
        @if (suggested(); as secret) {
          <button appButton type="button" (click)="picking.set(true)">Autre…</button>
          <button
            appButton
            kind="primary"
            type="button"
            class="min-w-0 shrink!"
            [disabled]="busy()"
            [title]="actions.keys('send-password') ?? ''"
            (click)="send(secret.id, false)"
          >
            <span class="truncate">Envoyer « {{ secret.name }} »</span>
          </button>
        } @else {
          <button appButton type="button" (click)="pick()">Prendre dans le coffre…</button>
        }
      </div>
    }
    @if (failure(); as failure) {
      <p role="alert" class="mt-2 text-danger">{{ failure.message }} {{ failure.action }}</p>
    }
  `,
})
export class PasswordOffer {
  protected readonly actions = inject(Actions);
  private readonly vault = inject(VaultStore);
  private readonly library = inject(LibraryStore);

  readonly pane = input.required<Pane>();
  /** Ce panneau reçoit le clavier. */
  private readonly session = computed(() => this.pane().session);
  private readonly prompt = computed(() => this.session().passwordPrompt());

  protected readonly title = computed(() => {
    const prompt = this.prompt();
    if (!prompt) return '';
    const server = `«\u00a0${this.pane().server().connection.name}\u00a0»`;
    if (!prompt.sudo) return `Un mot de passe est attendu sur ${server} : ${prompt.text}`;
    return prompt.user
      ? `sudo attend le mot de passe de ${prompt.user} sur ${server}.`
      : `sudo attend un mot de passe sur ${server}.`;
  });
  protected readonly suggested = computed(() => {
    const [prompt, info] = [this.prompt(), this.session().info()];
    if (!prompt) return null;
    const { connection } = this.pane().server();
    return suggestedSecret(prompt, connection, info?.username ?? '', this.vault.byId());
  });
  protected readonly choices = computed(() =>
    this.vault.passwords().map(({ id, name }) => ({ value: id, label: name })),
  );

  protected readonly picking = signal(false);
  /** Le coffre s'ouvre ici même, puis la suite se fait seule : le geste a déjà eu lieu. */
  protected readonly gate = signal<(() => void) | null>(null);
  protected readonly chosen = linkedSignal<string | null>(() => this.choices()[0]?.value ?? null);
  protected readonly typed = signal('');
  protected readonly remember = signal(true);
  protected readonly busy = signal(false);
  protected readonly failure = signal<AppFailure | null>(null);

  constructor() {
    effect(() => {
      const session = this.session();
      session.sendPassword = () => {
        const secret = untracked(this.suggested);
        if (secret) void this.send(secret.id, false);
        else this.pick();
      };
    });
    inject(DestroyRef).onDestroy(() => (this.session().sendPassword = null));
  }

  protected dismiss(): void {
    this.session().passwordPrompt.set(null);
    this.session().focus();
  }

  protected pick(): void {
    this.withVault(() => this.picking.set(true));
  }

  protected unlocked(): void {
    const next = this.gate();
    this.gate.set(null);
    next?.();
  }

  protected async send(secretId: string, remember: boolean): Promise<void> {
    this.withVault(() => void this.deliver(() => Promise.resolve(secretId), remember));
  }

  protected confirm(): void {
    const [chosen, typed] = [this.chosen(), this.typed()];
    if (this.busy() || (chosen === null && !typed)) return;
    this.withVault(
      () => void this.deliver(async () => chosen ?? this.create(typed), this.remember()),
    );
  }

  private withVault(next: () => void): void {
    this.failure.set(null);
    if (this.vault.unlocked()) next();
    else this.gate.set(next);
  }

  /** La question a pu disparaître entre-temps : le cœur refuse alors d'envoyer quoi que ce soit. */
  private async deliver(secret: () => Promise<string>, remember: boolean): Promise<void> {
    const prompt = this.prompt();
    if (!prompt) return;
    const session = this.session();
    this.busy.set(true);
    try {
      const id = await secret();
      await this.library.apply((api) => api.sendSecret(session.handle, prompt.id, id, remember));
      this.typed.set('');
      session.focus();
    } catch (cause) {
      const failure = AppFailure.from(cause);
      if (failure.code === 'vault_locked') {
        await this.vault.load();
        this.gate.set(() => void this.deliver(secret, remember));
      } else this.failure.set(failure);
    } finally {
      this.busy.set(false);
    }
  }

  private async create(value: string): Promise<string> {
    const user = this.prompt()?.user ?? this.session().info()?.username ?? null;
    const id = await this.vault.apply((api) =>
      api.saveSecret(null, {
        name: `${user ?? 'sudo'}@${this.pane().server().connection.name}`,
        category: 'account',
        username: user,
        content: { value, passphrase: null, notes: null },
      }),
    );
    // Si l'envoi échoue, le secret existe déjà : il ne sera pas créé deux fois.
    this.chosen.set(id);
    return id;
  }
}
