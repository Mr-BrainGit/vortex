import { Component, input } from '@angular/core';

@Component({
  selector: 'app-logo',
  host: { class: 'flex shrink-0' },
  template: `
    <svg [attr.width]="size()" [attr.height]="size()" viewBox="0 0 26 26" aria-hidden="true">
      <rect width="26" height="26" rx="6" fill="#2B3FA8" />
      <path
        d="M20.5 13A7.5 7.5 0 1 1 13 5.5M17 13a4 4 0 1 1-4-4"
        fill="none"
        stroke="#fff"
        stroke-width="2.2"
        stroke-linecap="round"
      />
      <circle cx="13" cy="13" r="1.4" fill="#fff" />
    </svg>
  `,
})
export class Logo {
  readonly size = input(20);
}
