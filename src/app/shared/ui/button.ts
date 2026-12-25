import { Directive, input } from '@angular/core';

const BASE =
  'inline-flex h-(--control-h) shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-control px-3.5 no-underline transition-[filter] duration-100 hover:brightness-[0.96] dark:hover:brightness-110 active:brightness-90 disabled:opacity-50';

@Directive({
  selector: 'button[appButton], a[appButton]',
  host: { '[class]': 'classes()' },
})
export class Button {
  readonly kind = input<'standard' | 'primary'>('standard');

  protected classes(): string {
    return this.kind() === 'primary'
      ? `${BASE} bg-accent text-on-accent`
      : `${BASE} bg-control text-ink not-mac:border not-mac:border-line`;
  }
}
