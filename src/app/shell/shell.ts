import { NgTemplateOutlet } from '@angular/common';
import { Component, TemplateRef, effect, inject, signal, viewChild } from '@angular/core';
import { RouterOutlet } from '@angular/router';
import { LucideMenu, LucidePanelLeft } from '@lucide/angular';
import { Actions } from '../core/actions/actions';
import { AppStore } from '../core/state/app.store';
import { SidebarState } from '../core/state/sidebar-state';
import { Sessions } from '../core/sessions/sessions';
import { DesktopWindow } from '../core/window/desktop-window';
import { HeaderSlot } from '../core/window/header-slot';
import { FilesPane } from '../features/files/files-pane';
import { FilesToolbar } from '../features/files/files-toolbar';
import { ScreenPane } from '../features/screen/screen-pane';
import { ScreenToolbar } from '../features/screen/screen-toolbar';
import { TerminalArea } from '../features/terminal/terminal-area';
import { DragGhost } from './drag-ghost';
import { EditorHost } from './editor-host';
import { CommandPalette } from './command-palette';
import { Logo } from './logo';
import { SessionTabs } from './session-tabs';
import { Sidebar } from './sidebar';
import { SidebarRail } from './sidebar-rail';
import { SidebarResizer } from './sidebar-resizer';
import { WindowControls } from './window-controls';

/** Cadre de la fenêtre. Sur Mac, la barre latérale flotte ; ailleurs, elle prolonge la barre de titre. */
@Component({
  selector: 'app-shell',
  imports: [
    CommandPalette,
    DragGhost,
    EditorHost,
    FilesPane,
    FilesToolbar,
    Logo,
    LucideMenu,
    LucidePanelLeft,
    NgTemplateOutlet,
    RouterOutlet,
    SessionTabs,
    Sidebar,
    SidebarRail,
    SidebarResizer,
    ScreenPane,
    ScreenToolbar,
    TerminalArea,
    WindowControls,
  ],
  host: { class: 'block h-full' },
  templateUrl: './shell.html',
})
export class Shell {
  protected readonly actions = inject(Actions);
  protected readonly sidebar = inject(SidebarState);
  protected readonly store = inject(AppStore);
  protected readonly sessions = inject(Sessions);
  private readonly tabs = viewChild.required<TemplateRef<unknown>>('tabs');
  protected readonly maximized = signal(false);
  protected readonly fullscreen = signal(false);

  constructor() {
    const slot = inject(HeaderSlot);
    effect(() => {
      const shown = this.store.isMac() && this.sessions.tabs().length > 0;
      slot.template.set(shown ? this.tabs() : null);
    });
    void inject(DesktopWindow).watchLayout(({ maximized, fullscreen }) => {
      this.maximized.set(maximized);
      this.fullscreen.set(fullscreen);
    });
  }
}
