import {
  Component,
  ElementRef,
  afterRenderEffect,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  untracked,
  viewChild,
} from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import { Notices } from '../../core/errors/notices';
import type { Answer } from '../../core/ipc/bindings/Answer';
import type { AuthMethod } from '../../core/ipc/bindings/AuthMethod';
import type { Question } from '../../core/ipc/bindings/Question';
import { CoreApi } from '../../core/ipc/core-api';
import { VaultStore } from '../../core/state/vault.store';
import { AUTH_METHODS } from '../look';
import { Button } from '../ui/button';
import { Select } from '../ui/select';
import { VaultGate } from '../vault/vault-gate';

interface Field {
  readonly label: string;
  readonly secret: boolean;
}

/**
 * Question posée pendant une connexion. Une réponse part vers le cœur Rust, qui ne la garde que dans
 * le coffre et sur demande.
 */
@Component({
  selector: 'app-session-prompt',
  imports: [Button, Select, VaultGate],
  template: `
    @let asked = question();
    @if (gate(); as reason) {
      <app-vault-gate [reason]="reason" [focused]="focused()" (opened)="unlocked()">
        @if (asked.kind === 'unlock') {
          <button appButton type="button" (click)="cancelled.emit()">Annuler</button>
          <button appButton type="button" (click)="answered.emit({ kind: 'manual' })">
            Saisir à la main
          </button>
        } @else {
          <button appButton type="button" (click)="waiting.set(null)">Retour</button>
        }
      </app-vault-gate>
    }
    <form class="flex flex-col gap-3" novalidate autocomplete="off" [hidden]="gate()">
      <h2 class="font-bold">{{ heading() }}</h2>
      @if (asked.kind === 'host_key') {
        <p>
          C’est la première connexion à <span class="font-mono">{{ asked.address }}</span>. Comparez
          cette empreinte avec celle donnée par l’administrateur du serveur. Rien ne lui a encore
          été envoyé.
        </p>
        <div class="rounded-panel border border-line bg-group px-3 py-2">
          <p class="text-xs text-muted">Clé présentée ({{ asked.algorithm }})</p>
          <p class="selectable font-mono text-xs break-all">{{ asked.fingerprint }}</p>
        </div>
      } @else if (asked.kind === 'certificate') {
        @if (asked.changed) {
          <p role="alert" class="text-danger">
            Le certificat de ce serveur a changé depuis votre dernier accord. Il a pu être
            renouvelé, ou quelqu’un se fait passer pour ce serveur. Vérifiez avant de continuer.
          </p>
        }
        <p>
          Votre ordinateur ne reconnaît pas le certificat de
          <span class="font-mono">{{ asked.address }}</span>. {{ asked.problem }} Comparez son
          empreinte avec celle donnée par l’administrateur du serveur. Aucun mot de passe ne lui a
          été envoyé.
        </p>
        <dl
          class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 rounded-panel border border-line bg-group px-3 py-2 text-xs"
        >
          <dt class="text-muted">Présenté par</dt>
          <dd class="selectable break-all">{{ asked.certificate.subject }}</dd>
          <dt class="text-muted">Signé par</dt>
          <dd class="selectable break-all">{{ asked.certificate.issuer }}</dd>
          <dt class="text-muted">Expire le</dt>
          <dd>{{ day(asked.certificate.notAfter) }}</dd>
          <dt class="text-muted">SHA-256</dt>
          <dd class="selectable font-mono break-all">{{ asked.certificate.sha256 }}</dd>
        </dl>
      } @else {
        @if (subtitle(); as text) {
          <p class="-mt-2 text-muted whitespace-pre-line">{{ text }}</p>
        }
        @if (refused()) {
          <p role="alert" class="text-danger">{{ refused() }}</p>
        }
        @if (asked.kind === 'method') {
          <label class="flex flex-col gap-1" for="session-method">
            Méthode
            <span class="form-row min-h-0! border-0! [&_select]:w-full">
              <app-select
                fieldId="session-method"
                [choices]="methods"
                [value]="method()"
                (picked)="method.set($event ?? 'password')"
              />
            </span>
          </label>
          @if (method() === 'key') {
            <label class="flex flex-col gap-1">
              Clé privée
              <span class="flex gap-2">
                <input
                  #key
                  class="form-field min-w-0 flex-1 font-mono"
                  spellcheck="false"
                  placeholder="Celle de ~/.ssh"
                  [value]="keyPath()"
                  (input)="keyPath.set(key.value)"
                />
                <button appButton type="button" (click)="pickKey()">Choisir…</button>
              </span>
            </label>
          }
        }
        @if (fromVault()) {
          <div class="form-row min-h-0! border-0! [&_select]:w-full [&_select]:max-w-none">
            <label class="sr-only" for="session-secret">Secret</label>
            <app-select
              fieldId="session-secret"
              [choices]="stored()"
              [value]="secretId()"
              (picked)="secretId.set($event)"
            />
          </div>
        }
        @for (field of fromVault() ? [] : fields(); track $index; let i = $index) {
          <label class="flex flex-col gap-1">
            {{ field.label }}
            <input
              #text
              class="form-field w-full font-mono"
              autocomplete="off"
              autocapitalize="off"
              spellcheck="false"
              [type]="field.secret ? 'password' : 'text'"
              [value]="values()[i]"
              (input)="setValue(i, text.value)"
            />
          </label>
        }
        @if (asked.kind === 'password' || asked.kind === 'passphrase') {
          @if (asked.canSave) {
            <label class="flex items-center gap-2">
              <input #keep type="checkbox" [checked]="save()" (change)="save.set(keep.checked)" />
              {{ saveLabel() }}
            </label>
          }
          @if (stored().length) {
            <button
              type="button"
              class="self-start text-accent-ink"
              (click)="fromVault.set(!fromVault())"
            >
              {{ fromVault() ? 'Saisir à la main' : 'Prendre dans le coffre…' }}
            </button>
          }
          @if (!save() && !fromVault()) {
            <p class="text-xs text-muted">Utilisé pour cette connexion, puis oublié.</p>
          }
        }
      }
      <div class="flex justify-end gap-2 win:flex-row-reverse win:justify-start">
        <button appButton type="button" (click)="cancelled.emit()">Annuler</button>
        <button
          appButton
          kind="primary"
          type="submit"
          [disabled]="incomplete()"
          (click)="submit($event)"
        >
          {{ trusting() ? 'Faire confiance et continuer' : 'Continuer' }}
        </button>
      </div>
    </form>
  `,
})
export class SessionPrompt {
  private readonly api = inject(CoreApi);
  private readonly vault = inject(VaultStore);
  private readonly notices = inject(Notices);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  readonly question = input.required<Question>();
  /** Prendre le focus dès l'affichage. */
  readonly focused = input(true);
  readonly answered = output<Answer>();
  readonly cancelled = output();

  protected readonly trusting = computed(() =>
    ['host_key', 'certificate'].includes(this.question().kind),
  );
  protected readonly methods = AUTH_METHODS;
  protected readonly method = linkedSignal<Question, AuthMethod>({
    source: this.question,
    computation: () => 'password',
  });
  protected readonly keyPath = linkedSignal({ source: this.question, computation: () => '' });
  /** Le secret vient du coffre au lieu d'être saisi. */
  protected readonly fromVault = linkedSignal({ source: this.question, computation: () => false });
  protected readonly save = linkedSignal({ source: this.question, computation: () => false });
  /** Réponse prête, qui attend que le coffre s'ouvre. */
  protected readonly waiting = linkedSignal<Question, Answer | null>({
    source: this.question,
    computation: () => null,
  });
  protected readonly gate = computed(() => {
    const question = this.question();
    if (question.kind === 'unlock') {
      return `« ${question.secret} » servira à vous identifier sur ${question.account}.`;
    }
    if (!this.waiting()) return '';
    return this.vault.exists()
      ? 'Le coffre doit être ouvert pour continuer.'
      : 'Votre premier secret crée le coffre. Un seul mot de passe à retenir protège tous les autres : sans lui, personne ne peut l’ouvrir.';
  });
  /** Ceux du même utilisateur viennent en tête. */
  protected readonly stored = computed(() => {
    const question = this.question();
    if (question.kind !== 'password' && question.kind !== 'passphrase') return [];
    const user = question.kind === 'password' ? question.account.split('@')[0] : null;
    const list =
      question.kind === 'password'
        ? this.vault.passwords()
        : this.vault.secrets().filter(({ category }) => category === 'passphrase');
    return [...list]
      .sort((a, b) => Number(b.username === user) - Number(a.username === user))
      .map(({ id, name }) => ({ value: id, label: name }));
  });
  protected readonly secretId = linkedSignal<string | null>(() => this.stored()[0]?.value ?? null);
  protected readonly saveLabel = computed(() => {
    const question = this.question();
    if (this.fromVault()) return 'L’utiliser à chaque connexion';
    return 'stored' in question && question.stored
      ? `Mettre à jour « ${question.stored} » dans le coffre`
      : 'Enregistrer dans le coffre';
  });
  private readonly first = viewChild<ElementRef<HTMLInputElement>>('text');

  protected readonly fields = computed<readonly Field[]>(() => {
    const question = this.question();
    switch (question.kind) {
      case 'username':
        return [{ label: 'Utilisateur', secret: false }];
      case 'password':
        return [{ label: 'Mot de passe', secret: true }];
      case 'passphrase':
        return [{ label: 'Phrase secrète', secret: true }];
      case 'interactive':
        return question.fields.map(({ label, echo }) => ({
          label: label || 'Réponse',
          secret: !echo,
        }));
      default:
        return [];
    }
  });
  protected readonly values = linkedSignal(() => this.fields().map(() => ''));

  protected readonly heading = computed(() => {
    const question = this.question();
    switch (question.kind) {
      case 'username':
        return `Se connecter à « ${question.server} »`;
      case 'method':
        return 'Choisir une méthode';
      case 'password':
        return 'Mot de passe';
      case 'passphrase':
        return 'Clé protégée';
      case 'interactive':
        return question.title || 'Le serveur demande une vérification';
      case 'unlock':
        return 'Coffre verrouillé';
      case 'host_key':
      case 'certificate':
        return `Faire confiance à « ${question.server} » ?`;
    }
  });
  protected readonly subtitle = computed(() => {
    const question = this.question();
    switch (question.kind) {
      case 'method':
      case 'password':
        return question.account;
      case 'passphrase':
        return question.keyPath;
      case 'interactive':
        return [question.account, question.instructions].filter(Boolean).join('\n');
      default:
        return '';
    }
  });
  protected readonly refused = computed(() => {
    const question = this.question();
    if (question.kind === 'password' && question.refused) return 'Mot de passe refusé.';
    if (question.kind === 'passphrase' && question.refused) return 'Phrase secrète incorrecte.';
    return '';
  });
  /** Une réponse vide peut être voulue, sauf pour l'utilisateur. */
  protected readonly incomplete = computed(
    () => this.question().kind === 'username' && !this.values()[0].trim(),
  );

  constructor() {
    // Un seul déverrouillage suffit à toutes les sessions qui attendent le coffre.
    effect(() => {
      if (this.question().kind === 'unlock' && this.vault.unlocked()) {
        untracked(() => this.answered.emit({ kind: 'unlocked' }));
      }
    });
    afterRenderEffect(() => {
      this.question();
      if (!this.focused() || this.gate()) return;
      const field = this.first()?.nativeElement;
      // Pour une clé d'hôte ou un certificat, Entrée ne doit pas valoir accord : le focus va à « Annuler ».
      (field ?? this.host.nativeElement.querySelector<HTMLElement>('select, button'))?.focus();
    });
  }

  /** Pour la question « unlock », l'effet ci-dessus répond. */
  protected unlocked(): void {
    const answer = this.waiting();
    if (!answer) return;
    this.waiting.set(null);
    this.answered.emit(answer);
  }

  private send(answer: Answer): void {
    if (this.vault.unlocked()) this.answered.emit(answer);
    else this.waiting.set(answer);
  }

  protected day(seconds: number): string {
    return new Date(seconds * 1000).toLocaleDateString('fr', { dateStyle: 'long' });
  }

  protected setValue(index: number, value: string): void {
    this.values.update((values) => values.map((old, i) => (i === index ? value : old)));
  }

  protected async pickKey(): Promise<void> {
    try {
      const path = await this.api.pickKeyFile();
      if (path) this.keyPath.set(path);
    } catch (cause) {
      this.notices.report(AppFailure.from(cause));
    }
  }

  protected submit(event: Event): void {
    event.preventDefault();
    const question = this.question();
    const values = this.values();
    const secretId = this.fromVault() && this.secretId();
    if (secretId) {
      this.send({ kind: 'stored', secretId, link: this.save() });
      return;
    }
    this.values.set(values.map(() => ''));
    switch (question.kind) {
      case 'host_key':
      case 'certificate':
        this.answered.emit({ kind: 'trust' });
        break;
      case 'method': {
        const keyPath = this.method() === 'key' ? this.keyPath().trim() || null : null;
        this.answered.emit({ kind: 'method', method: this.method(), keyPath });
        break;
      }
      case 'interactive':
        this.answered.emit({ kind: 'fields', values });
        break;
      default: {
        const answer: Answer = { kind: 'text', value: values[0], save: this.save() };
        if (answer.save) this.send(answer);
        else this.answered.emit(answer);
      }
    }
  }
}
