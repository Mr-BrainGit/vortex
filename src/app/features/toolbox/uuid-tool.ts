import { Component, computed, inject } from '@angular/core';
import type { Choice } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { Segmented } from '../../shared/ui/segmented';
import { CopyButton } from './copy-button';
import { uuid7 } from './encode';
import { ToolMemory } from './tool-memory';

const MAX = 1000;

@Component({
  selector: 'app-uuid-tool',
  imports: [Button, CopyButton, Segmented],
  host: { class: 'flex flex-col gap-3' },
  template: `
    <div class="flex flex-wrap items-center gap-4">
      <app-segmented
        label="Version"
        [choices]="versions"
        [value]="version()"
        (picked)="version.set($event); generate()"
      />
      <label class="flex items-center gap-2">
        Nombre
        <input
          #field
          type="number"
          min="1"
          class="form-field w-20"
          [max]="max"
          [value]="count()"
          (change)="setCount(field.valueAsNumber); field.value = '' + count()"
        />
      </label>
    </div>
    <pre class="output max-h-[52vh]" aria-label="UUID">{{ text() }}</pre>
    <div class="flex gap-2">
      <button appButton kind="primary" type="button" (click)="generate()">Générer</button>
      <app-copy-button [text]="text()" [label]="count() > 1 ? 'Tout copier' : 'Copier'" />
    </div>
    <p class="form-hint">
      {{
        version() === 'v4'
          ? 'Version 4 : entièrement au hasard. C’est le choix habituel.'
          : 'Version 7 : commence par l’heure, donc triable par date. Pratique comme clé de base de données.'
      }}
    </p>
  `,
})
export class UuidTool {
  private readonly memory = inject(ToolMemory);
  protected readonly max = MAX;
  protected readonly versions: readonly Choice<'v4' | 'v7'>[] = [
    { value: 'v4', label: 'Version 4' },
    { value: 'v7', label: 'Version 7' },
  ];
  protected readonly version = this.memory.signal<'v4' | 'v7'>('uuid.version', 'v4');
  protected readonly count = this.memory.signal('uuid.count', 1);
  private readonly list = this.memory.signal<readonly string[]>('uuid.list', []);
  protected readonly text = computed(() => this.list().join('\n'));

  constructor() {
    if (!this.list().length) this.generate();
  }

  protected setCount(count: number): void {
    this.count.set(Math.min(MAX, Math.max(1, Math.round(count) || 1)));
    this.generate();
  }

  protected generate(): void {
    const create = this.version() === 'v4' ? () => crypto.randomUUID() : () => uuid7();
    // Dans une même milliseconde, le hasard décide de l'ordre des versions 7 : elles sont triées.
    const list = Array.from({ length: this.count() }, create);
    this.list.set(this.version() === 'v7' ? list.sort() : list);
  }
}
