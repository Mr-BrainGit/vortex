import { Component, computed, inject, input } from '@angular/core';
import { Sessions, type Pane } from '../../core/sessions/sessions';
import { PaneFrame } from '../../shared/session/pane-frame';
import { PasswordOffer } from './password-offer';
import { TerminalScreen } from './terminal-screen';

/** Un panneau de terminal. */
@Component({
  selector: 'app-terminal-pane',
  imports: [PaneFrame, PasswordOffer, TerminalScreen],
  host: {
    class: 'flex min-h-0 flex-col overflow-hidden bg-surface',
    '(focusin)': 'sessions.focus(pane().id)',
    '(pointerdown)': 'sessions.focus(pane().id)',
  },
  template: `
    <app-pane-frame [pane]="pane()" [visible]="visible()" [focused]="focused()">
      <app-terminal-screen
        #screen
        class="flex-1"
        [session]="session()"
        [visible]="visible()"
        [focused]="focused()"
      />
      <!-- À l'opposé du curseur, pour ne pas cacher la question. En bas, les messages de Vortex occupent
           déjà le coin droit. -->
      @if (session().passwordPrompt(); as prompt) {
        <app-password-offer
          class="absolute"
          [class.right-3]="!screen.cursorIsHigh(prompt)"
          [class.top-10]="!screen.cursorIsHigh(prompt)"
          [class.left-3]="screen.cursorIsHigh(prompt)"
          [class.bottom-3]="screen.cursorIsHigh(prompt)"
          [pane]="pane()"
        />
      }
    </app-pane-frame>
  `,
})
export class TerminalPane {
  protected readonly sessions = inject(Sessions);
  readonly pane = input.required<Pane>();
  readonly visible = input.required<boolean>();
  readonly focused = input.required<boolean>();
  protected readonly session = computed(() => this.pane().session);
}
