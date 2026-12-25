import { Component, computed, input } from '@angular/core';
import { ALL_SECTIONS, SETTINGS_SECTION } from '../../core/actions/sections';
import { EmptyState } from '../../shared/ui/empty-state';
import { Page } from '../../shared/ui/page';

/** Section dont la fonctionnalité n'est pas encore développée. Elle le dit, sans rien simuler. */
@Component({
  selector: 'app-upcoming-page',
  imports: [EmptyState, Page],
  template: `
    <app-page [heading]="section().label">
      <app-empty-state [icon]="section().icon" heading="Pas encore disponible" [text]="text()" />
    </app-page>
  `,
})
export class UpcomingPage {
  readonly sectionId = input.required<string>();
  readonly text = input.required<string>();
  protected readonly section = computed(
    () => ALL_SECTIONS.find((section) => section.id === this.sectionId()) ?? SETTINGS_SECTION,
  );
}
