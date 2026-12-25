import { Component, inject } from '@angular/core';
import { RouterLink, RouterLinkActive } from '@angular/router';
import { LucideDynamicIcon, LucideSearch } from '@lucide/angular';
import { Actions } from '../core/actions/actions';
import {
  LIBRARY_SECTIONS,
  SETTINGS_SECTION,
  TOOL_SECTIONS,
  type Section,
} from '../core/actions/sections';

/** Barre latérale repliée sous Windows et Linux : une bande d'icônes. */
@Component({
  selector: 'app-sidebar-rail',
  imports: [LucideDynamicIcon, LucideSearch, RouterLink, RouterLinkActive],
  host: { class: 'flex h-full w-12 flex-col items-center gap-0.5 overflow-y-auto pt-1 pb-2' },
  template: `
    <button
      type="button"
      class="flex h-9 w-10 shrink-0 items-center justify-center rounded-row hover:bg-hover"
      aria-label="Rechercher"
      [title]="'Rechercher (' + actions.keys('search') + ')'"
      (click)="actions.run('search')"
    >
      <svg lucideSearch [size]="17"></svg>
    </button>
    <nav aria-label="Navigation" class="flex flex-1 flex-col items-center gap-0.5">
      @for (section of sections; track section.id) {
        <a
          [routerLink]="section.path"
          routerLinkActive="active bg-selected"
          [routerLinkActiveOptions]="{ exact: section.path === '/' }"
          ariaCurrentWhenActive="page"
          class="group relative flex h-9 w-10 shrink-0 items-center justify-center rounded-row hover:bg-hover"
          [class.mt-auto]="section.id === 'settings'"
          [attr.aria-label]="section.label"
          [title]="section.label"
        >
          <span
            class="absolute top-2.5 bottom-2.5 left-0 hidden w-[3px] rounded-full bg-accent-ink group-[.active]:block"
          ></span>
          <svg [lucideIcon]="section.icon" [size]="17"></svg>
        </a>
      }
    </nav>
  `,
})
export class SidebarRail {
  protected readonly actions = inject(Actions);
  protected readonly sections: readonly Section[] = [
    ...LIBRARY_SECTIONS,
    ...TOOL_SECTIONS,
    SETTINGS_SECTION,
  ];
}
