import { Component, computed, input, model, signal } from '@angular/core';

/** Nouvelle phrase secrète, facultative, saisie deux fois. */
@Component({
  selector: 'app-passphrase-fields',
  template: `
    <div class="form-group">
      <div class="form-row">
        <label for="key-passphrase">Phrase secrète (facultatif)</label>
        <input
          #first
          id="key-passphrase"
          type="password"
          autocomplete="off"
          [value]="value()"
          (input)="value.set(first.value)"
        />
      </div>
      @if (value()) {
        <div class="form-row">
          <label for="key-again">Confirmation</label>
          <input
            #second
            id="key-again"
            type="password"
            autocomplete="off"
            [value]="again()"
            [attr.aria-invalid]="again() !== '' && !valid()"
            (input)="again.set(second.value)"
          />
        </div>
      }
    </div>
    <p class="form-hint">{{ hint() }}</p>
  `,
})
export class PassphraseFields {
  readonly value = model.required<string>();
  readonly hint = input.required<string>();
  protected readonly again = signal('');
  readonly valid = computed(() => !this.value() || this.again() === this.value());
}
