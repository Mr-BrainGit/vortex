import { Component, input } from '@angular/core';
import { LucideKeyRound, LucideTriangleAlert } from '@lucide/angular';
import type { KeyInfo } from '../../core/ipc/bindings/KeyInfo';

/** Une clé : son nom, ce qu'elle est, et ce qui mérite l'attention. */
@Component({
  selector: 'app-key-row',
  imports: [LucideKeyRound, LucideTriangleAlert],
  host: { class: 'flex min-w-0 flex-1 items-start gap-2.5 py-2' },
  template: `
    <svg lucideKeyRound [size]="16" class="mt-0.5 shrink-0 text-muted"></svg>
    <div class="min-w-0">
      <p class="truncate">
        <span class="font-semibold">{{ name() }}</span>
        @if (info(); as info) {
          <span class="ml-2 text-xs text-muted">{{ info.algorithm }}, {{ info.bits }} bits</span>
        }
      </p>
      @if (info(); as info) {
        <p class="selectable truncate font-mono text-xs text-muted">{{ info.fingerprint }}</p>
      }
      <p class="text-xs text-muted">{{ notes().join(', ') }}</p>
      @if (info()?.weak) {
        <p class="flex items-center gap-1.5 text-xs text-warn">
          <svg lucideTriangleAlert [size]="13" class="shrink-0"></svg>
          Trop faible aujourd’hui : créez une clé Ed25519 pour la remplacer.
        </p>
      }
      @if (exposed()) {
        <p class="flex items-center gap-1.5 text-xs text-warn">
          <svg lucideTriangleAlert [size]="13" class="shrink-0"></svg>
          D’autres comptes de cet ordinateur peuvent la lire. OpenSSH la refusera.
        </p>
      }
    </div>
  `,
})
export class KeyRow {
  readonly name = input.required<string>();
  readonly info = input.required<KeyInfo | null>();
  readonly notes = input.required<readonly string[]>();
  readonly exposed = input(false);
}
