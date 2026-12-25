import { Component, computed, inject, input, output, resource, signal } from '@angular/core';
import { AppFailure } from '../../core/errors/app-failure';
import type { FlowControl } from '../../core/ipc/bindings/FlowControl';
import type { SerialOptions } from '../../core/ipc/bindings/SerialOptions';
import { CoreApi } from '../../core/ipc/core-api';
import type { Choice } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { Select } from '../../shared/ui/select';

type Format = Pick<SerialOptions, 'dataBits' | 'parity' | 'stopBits'>;

const PARITY = {
  none: ['N', 'sans parité'],
  even: ['E', 'parité paire'],
  odd: ['O', 'parité impaire'],
};
const code = ({ dataBits, parity, stopBits }: Format) =>
  `${dataBits}${PARITY[parity][0]}${stopBits}`;
const format = (dataBits: number, parity: SerialOptions['parity'], stopBits: number): Format => ({
  dataBits,
  parity,
  stopBits,
});
const FORMATS = [
  format(8, 'none', 1),
  format(7, 'even', 1),
  format(7, 'odd', 1),
  format(8, 'even', 1),
  format(8, 'odd', 1),
  format(8, 'none', 2),
];
const SPEEDS = [1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600];
const OTHER = 'other';

/** Port série et réglages de la ligne. */
@Component({
  selector: 'app-serial-fields',
  imports: [Button, Select],
  template: `
    <div class="form-group">
      <div class="form-row">
        <label for="serial-port">Port</label>
        <span class="flex min-w-0 items-center gap-2">
          <app-select
            fieldId="serial-port"
            [none]="host() || typing() ? '' : 'Choisir…'"
            [choices]="choices()"
            [value]="typing() ? other : host() || null"
            (picked)="pick($event)"
          />
          <button appButton type="button" (click)="ports.reload()">Actualiser</button>
        </span>
      </div>
      @if (typing()) {
        <div class="form-row">
          <label for="serial-name">Nom du port</label>
          <input
            #name
            id="serial-name"
            class="font-mono"
            autocomplete="off"
            spellcheck="false"
            maxlength="200"
            placeholder="/dev/ttyUSB0 ou COM3"
            [value]="host()"
            (input)="hostChanged.emit(name.value)"
          />
        </div>
      }
      <div class="form-row">
        <label for="serial-speed">Vitesse, en bauds</label>
        <input
          #speed
          id="serial-speed"
          type="number"
          list="serial-speeds"
          min="50"
          max="4000000"
          step="1"
          required
          class="font-mono"
          [value]="options().baudRate || ''"
          [attr.aria-invalid]="!options().baudRate"
          (change)="change({ baudRate: speed.validity.valid ? speed.valueAsNumber || 0 : 0 })"
        />
        <datalist id="serial-speeds">
          @for (value of speeds; track value) {
            <option [value]="value"></option>
          }
        </datalist>
      </div>
      <div class="form-row">
        <label for="serial-format">Format</label>
        <app-select
          fieldId="serial-format"
          [choices]="formats()"
          [value]="format()"
          (picked)="setFormat($event)"
        />
      </div>
      <div class="form-row">
        <label for="serial-flow">Contrôle de flux</label>
        <app-select
          fieldId="serial-flow"
          [choices]="flows"
          [value]="options().flowControl"
          (picked)="change({ flowControl: $event ?? 'none' })"
        />
      </div>
    </div>
    <p class="form-hint" role="status">
      @if (failure(); as failure) {
        {{ failure.message }}
      } @else if (ports.hasValue() && !ports.value().length) {
        Aucun port série trouvé. Branchez l’adaptateur, puis actualisez.
      } @else {
        La vitesse et le format sont écrits dans la documentation de l’équipement.
      }
    </p>
  `,
})
export class SerialFields {
  private readonly api = inject(CoreApi);

  readonly host = input.required<string>();
  readonly options = input.required<SerialOptions>();
  readonly hostChanged = output<string>();
  readonly optionsChanged = output<SerialOptions>();

  protected readonly other = OTHER;
  protected readonly speeds = SPEEDS;
  protected readonly flows: readonly Choice<FlowControl>[] = [
    { value: 'none', label: 'Aucun' },
    { value: 'software', label: 'Logiciel (XON/XOFF)' },
    { value: 'hardware', label: 'Matériel (RTS/CTS)' },
  ];
  protected readonly typing = signal(false);
  protected readonly ports = resource({ loader: () => this.api.serialPorts() });
  protected readonly failure = computed(() => {
    const error = this.ports.error();
    return error ? AppFailure.from(error) : null;
  });

  protected readonly choices = computed(() => {
    const found = this.ports.hasValue() ? this.ports.value() : [];
    const host = this.host();
    return [
      ...found.map(({ name, product }) => ({
        value: name,
        label: product ? `${product} (${name})` : name,
      })),
      ...(host && !found.some(({ name }) => name === host)
        ? [{ value: host, label: `${host}, non branché` }]
        : []),
      { value: OTHER, label: 'Autre…' },
    ];
  });

  protected readonly format = computed(() => code(this.options()));
  protected readonly formats = computed(() => {
    const known = FORMATS.some((item) => code(item) === this.format());
    return (known ? FORMATS : [this.options(), ...FORMATS]).map((item) => ({
      value: code(item),
      label: `${code(item)}, ${item.dataBits} bits, ${PARITY[item.parity][1]}`,
    }));
  });

  protected pick(value: string | null): void {
    this.typing.set(value === OTHER);
    if (value !== OTHER) this.hostChanged.emit(value ?? '');
  }

  protected setFormat(value: string | null): void {
    const found = FORMATS.find((item) => code(item) === value);
    if (found) this.change(found);
  }

  protected change(change: Partial<SerialOptions>): void {
    this.optionsChanged.emit({ ...this.options(), ...change });
  }
}
