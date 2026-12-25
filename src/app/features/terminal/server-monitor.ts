import { Component, computed, effect, inject, input, resource, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import type { Metrics } from '../../core/ipc/bindings/Metrics';
import type { Usage } from '../../core/ipc/bindings/Usage';
import { CoreApi } from '../../core/ipc/core-api';
import type { Pane } from '../../core/sessions/sessions';
import { Button } from '../../shared/ui/button';
import { binarySize, uptimeText } from '../../shared/units';
import { Monitoring } from './monitoring';

const EVERY = 5000;
/** Le processeur et les débits demandent deux mesures : la seconde suit de près. */
const SECOND = 1000;
const ABSENT = 'Non disponible';
const LOAD = new Intl.NumberFormat('fr', { minimumFractionDigits: 2, maximumFractionDigits: 2 });

interface Row {
  readonly label: string;
  readonly value: string;
  /** De 0 à 1, pour la jauge. */
  readonly part?: number;
  readonly detail?: string;
}

const usage = (label: string, value: Usage | null): Row =>
  value
    ? {
        label,
        value: `${binarySize(value.used)} sur ${binarySize(value.total)}`,
        part: value.used / value.total,
      }
    : { label, value: ABSENT };

/** Supervision d'un serveur. Rien n'est lancé avant l'accord de l'utilisateur, ni panneau fermé. */
@Component({
  selector: 'app-server-monitor',
  imports: [Button],
  template: `
    <h3 class="form-title">Supervision</h3>
    @if (!enabled()) {
      <p class="text-xs text-muted">
        Processeur, mémoire, disques et réseau. Vortex lancera des commandes de lecture sur ce
        serveur toutes les 5 secondes, tant que ce panneau est ouvert.
      </p>
      <button appButton type="button" class="mt-2" [disabled]="!connected()" (click)="allow(true)">
        Activer la supervision
      </button>
    } @else {
      @if (failure(); as failure) {
        <div role="alert" class="text-xs">
          <p>{{ failure.message }}</p>
          <p class="text-muted">{{ failure.action }}</p>
          <button appButton type="button" class="mt-2" (click)="retry()">Réessayer</button>
        </div>
      } @else if (!connected()) {
        <p class="text-xs text-muted">Ce serveur n’est pas connecté.</p>
      } @else if (metrics()) {
        <dl class="form-group m-0">
          @for (row of rows(); track row.label) {
            <div class="border-line py-1.5 not-last:border-b">
              <div class="flex items-baseline justify-between gap-4">
                <dt class="shrink-0 truncate">{{ row.label }}</dt>
                <dd
                  class="selectable m-0 min-w-0 truncate text-right text-xs text-muted tabular-nums"
                >
                  {{ row.value }}
                </dd>
              </div>
              @if (row.part !== undefined) {
                <div class="mt-1 h-1 overflow-hidden rounded-full bg-control" aria-hidden="true">
                  <div
                    class="h-full rounded-full"
                    [class]="
                      row.part > 0.9 ? 'bg-danger' : row.part > 0.75 ? 'bg-warn' : 'bg-accent'
                    "
                    [style.width.%]="row.part * 100"
                  ></div>
                </div>
              }
              @if (row.detail) {
                <p class="selectable text-xs break-all text-muted">{{ row.detail }}</p>
              }
            </div>
          }
        </dl>
      } @else {
        <p role="status" class="text-xs text-muted">Première mesure en cours…</p>
      }
      <button type="button" class="mt-2 text-xs text-accent-ink" (click)="allow(false)">
        Arrêter la supervision
      </button>
    }
    <details class="mt-2 text-xs" (toggle)="listed.set(true)">
      <summary class="text-muted">Voir les commandes lancées</summary>
      @for (group of commands.value(); track group.system) {
        <h4 class="mt-2 mb-1 font-semibold">{{ group.system }}</h4>
        <pre class="output px-2.5! py-1.5! text-[11px]!">{{ group.commands.join('\\n') }}</pre>
      }
      <p class="form-hint">
        Le système est d’abord reconnu par « uname -s ». Aucune commande n’écrit sur le serveur.
      </p>
    </details>
  `,
})
export class ServerMonitor {
  private readonly api = inject(CoreApi);
  private readonly monitoring = inject(Monitoring);
  readonly pane = input.required<Pane>();

  protected readonly metrics = signal<Metrics | null>(null);
  protected readonly failure = signal<AppFailure | null>(null);
  protected readonly connected = computed(() => this.pane().session.status() === 'connected');
  protected readonly enabled = computed(() => this.monitoring.enabled(this.pane().connectionId));
  private readonly attempt = signal(0);
  protected readonly listed = signal(false);
  protected readonly commands = resource({
    params: () => this.listed() || undefined,
    loader: () => this.api.monitorCommands(),
  });

  protected readonly rows = computed<readonly Row[]>(() => {
    const now = this.metrics();
    if (!now) return [];
    const cores = now.cores ? `, ${now.cores} cœur${now.cores > 1 ? 's' : ''}` : '';
    const cpu: Row =
      now.cpu === null
        ? { label: 'Processeur', value: now.first ? 'Mesure en cours…' : ABSENT }
        : { label: 'Processeur', value: `${Math.round(now.cpu)} %${cores}`, part: now.cpu / 100 };
    const rate = (value: number | null) => (value === null ? '…' : `${binarySize(value)}/s`);
    // Un Linux déclare souvent des tunnels jamais utilisés : une seule ligne les réunit.
    const active = now.interfaces?.filter(({ up }) => up !== false);
    const inactive = (now.interfaces ?? [])
      .filter(({ up }) => up === false)
      .map(({ name }) => name);
    return [
      cpu,
      usage('Mémoire', now.memory),
      ...(now.swap ? [usage('Échange', now.swap)] : []),
      {
        label: 'Charge',
        value: now.load?.map((value) => LOAD.format(value)).join('  ') ?? ABSENT,
      },
      { label: 'Allumé depuis', value: now.uptime === null ? ABSENT : uptimeText(now.uptime) },
      ...(now.disks?.map((disk) => usage(`Disque ${disk.mount}`, disk.usage)) ?? [
        { label: 'Disques', value: ABSENT },
      ]),
      ...(active?.map(({ name, addresses, received, sent }) => ({
        label: name,
        value: `↓ ${rate(received)}  ↑ ${rate(sent)}`,
        detail: addresses.join(', '),
      })) ?? [{ label: 'Réseau', value: ABSENT }]),
      ...(inactive.length
        ? [
            {
              label: 'Interfaces inactives',
              value: `${inactive.length}`,
              detail: inactive.join(', '),
            },
          ]
        : []),
      { label: 'Système', value: now.system || ABSENT },
    ];
  });

  constructor() {
    effect((cleanup) => {
      this.attempt();
      const { session } = this.pane();
      if (!this.enabled() || !this.connected()) return;
      let timer: ReturnType<typeof setTimeout> | undefined;
      let stopped = false;
      const measure = async () => {
        try {
          const metrics = await this.api.measure(session.handle);
          if (stopped) return;
          this.metrics.set(metrics);
          timer = setTimeout(() => void measure(), metrics.first ? SECOND : EVERY);
        } catch (cause) {
          if (!stopped) this.failure.set(AppFailure.from(cause));
        }
      };
      void measure();
      cleanup(() => {
        stopped = true;
        clearTimeout(timer);
      });
    });
  }

  protected allow(on: boolean): void {
    this.metrics.set(null);
    this.failure.set(null);
    this.monitoring.set(this.pane().connectionId, on);
  }

  protected retry(): void {
    this.failure.set(null);
    this.attempt.update((count) => count + 1);
  }
}
