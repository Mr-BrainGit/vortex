import { Component, computed, inject } from '@angular/core';
import type { Choice } from '../../shared/look';
import { Segmented } from '../../shared/ui/segmented';
import { CopyButton } from './copy-button';
import { fromBase64, toBase64 } from './encode';
import { ToolMemory } from './tool-memory';

@Component({
  selector: 'app-base64-tool',
  imports: [CopyButton, Segmented],
  host: { class: 'flex flex-col gap-3' },
  template: `
    <div class="flex flex-wrap items-center gap-4">
      <app-segmented label="Sens" [choices]="ways" [value]="way()" (picked)="way.set($event)" />
      @if (way() === 'encode') {
        <label class="flex items-center gap-2">
          <input #check type="checkbox" [checked]="url()" (change)="url.set(check.checked)" />
          Pour une adresse web
        </label>
      }
    </div>
    <label class="flex flex-col gap-1 text-xs text-muted">
      {{ way() === 'encode' ? 'Texte' : 'Base64' }}
      <textarea
        #field
        rows="8"
        class="tool-text"
        spellcheck="false"
        autocapitalize="off"
        [value]="input()"
        (input)="input.set(field.value)"
      ></textarea>
    </label>
    <label class="flex flex-col gap-1 text-xs text-muted">
      {{ way() === 'encode' ? 'Base64' : 'Texte' }}
      <textarea rows="8" class="tool-text" readonly [value]="output().text"></textarea>
    </label>
    <div class="flex items-center gap-3">
      <app-copy-button [text]="output().text" />
      <p role="status" class="text-danger">{{ output().error }}</p>
    </div>
    <p class="form-hint">Le Base64 n’est pas un chiffrement : tout le monde peut le relire.</p>
  `,
})
export class Base64Tool {
  private readonly memory = inject(ToolMemory);
  protected readonly ways: readonly Choice<'encode' | 'decode'>[] = [
    { value: 'encode', label: 'Encoder' },
    { value: 'decode', label: 'Décoder' },
  ];
  protected readonly way = this.memory.signal<'encode' | 'decode'>('base64.way', 'encode');
  protected readonly url = this.memory.signal('base64.url', false);
  protected readonly input = this.memory.signal('base64.input', '');
  protected readonly output = computed(() => {
    if (this.way() === 'encode') return { text: toBase64(this.input(), this.url()), error: '' };
    const decoded = fromBase64(this.input());
    return 'text' in decoded ? { ...decoded, error: '' } : { text: '', ...decoded };
  });
}
